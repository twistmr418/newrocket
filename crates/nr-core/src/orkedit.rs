//! Edit an OpenRocket `.ork` file in place and save it back.
//!
//! Edits change only the XML elements they name, byte for byte, so
//! everything we do not model (appearance, decals, simulation settings,
//! other zip entries) survives a round trip untouched. The design is then
//! read again from the edited XML, so positions, masses and everything
//! derived follow exactly as when the file is opened.

use crate::design::Design;
use crate::ork::{self, OrkError};
use std::io::{Read, Write};

/// How the file was stored, so it is saved the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    Zip,
    Gzip,
    Plain,
}

/// An open `.ork` file.
#[derive(Debug, Clone)]
pub struct OrkFile {
    container: Container,
    /// Every zip entry, in order, as (name, bytes); the design XML is
    /// `entries[xml_entry]` and is replaced on save.
    entries: Vec<(String, Vec<u8>)>,
    xml_entry: usize,
    xml: String,
}

/// Part properties that can be edited, with OpenRocket's element names.
/// All lengths in metres; `fincount` a whole number; `cd` dimensionless.
pub const EDITABLE: &[&str] = &[
    "length",
    "thickness",
    "radius",
    "outerradius",
    "innerradius",
    "aftradius",
    "foreradius",
    "rootchord",
    "tipchord",
    "height",
    "sweeplength",
    "fincount",
    "diameter",
    "cd",
    "mass",
    "packedlength",
    "cordlength",
    "tabheight",
    "tablength",
    "shape",
    "shapeparameter",
    "aftshoulderradius",
    "aftshoulderlength",
    "aftshoulderthickness",
    "foreshoulderradius",
    "foreshoulderlength",
    "foreshoulderthickness",
    "deployevent",
    "deployaltitude",
    "deploydelay",
    "overridemass",
    "overridecg",
    "overridecd",
    "cant",
    "crosssection",
    "filletradius",
    "separationevent",
    "separationdelay",
    "angleoffset",
];

/// When a stage drops away, as OpenRocket names the events.
pub const SEPARATION_EVENTS: &[&str] = &[
    "upperignition",
    "ignition",
    "burnout",
    "ejection",
    "launch",
    "never",
];

/// Fin cross-sections, as OpenRocket names them.
pub const CROSS_SECTIONS: &[&str] = &["square", "rounded", "airfoil"];

/// When a recovery device opens, as OpenRocket names it.
pub const DEPLOY_EVENTS: &[&str] = &[
    "ejection",
    "apogee",
    "altitude",
    "lowerstageseparation",
    "launch",
    "never",
];

/// Overrides that are switched on by their own flag element.
const OVERRIDE_FLAGS: &[(&str, &str)] = &[
    ("overridemass", "overridesubcomponentsmass"),
    ("overridecd", "overridesubcomponentscd"),
];

/// Nose cone and transition shapes, as OpenRocket names them.
pub const SHAPES: &[&str] = &[
    "conical",
    "ogive",
    "ellipsoid",
    "power",
    "parabolic",
    "haack",
];

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Launch site and rail, as OpenRocket stores them per simulation.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LaunchSite {
    /// Site altitude above sea level, m.
    pub altitude: f64,
    /// Air temperature at the site, K (`None`: standard atmosphere).
    pub temperature: Option<f64>,
    /// Air pressure at the site, Pa (`None`: standard atmosphere).
    pub pressure: Option<f64>,
    /// Average wind speed, m/s.
    pub wind_speed: f64,
    /// Compass direction the average wind blows from, degrees (read only:
    /// a site is saved with the file's own direction).
    #[serde(default = "default_wind_direction")]
    pub wind_direction: f64,
    /// Launch rail length, m.
    pub rod_length: f64,
    /// Rail angle from vertical, degrees.
    pub rod_angle: f64,
    /// Wind by height (OpenRocket's multi-level wind): height above the
    /// site (m), speed (m/s) and the compass direction it blows from
    /// (degrees). Empty: the average wind at every height.
    #[serde(default)]
    pub wind_levels: Vec<[f64; 3]>,
    /// Gusts: their standard deviation over the mean wind speed
    /// (OpenRocket's turbulence intensity; 0.1 is its default).
    #[serde(default = "default_turbulence")]
    pub turbulence: f64,
}

fn default_wind_direction() -> f64 {
    90.0
}

/// A file's `<winddirection>`, rad. OpenRocket stores radians; rockets
/// started in RocketCooker before December 2026 were saved with degrees here.
pub(crate) fn wind_from(stored: f64) -> f64 {
    if stored.abs() > std::f64::consts::TAU + 1e-6 {
        stored.to_radians()
    } else {
        stored
    }
}

fn default_turbulence() -> f64 {
    0.1
}

/// Turbulence intensity of a stored simulation: the average wind's standard
/// deviation over its speed (OpenRocket 24+), else `windturbulence`.
pub fn turbulence_of(sim: &crate::design::Simulation) -> f64 {
    let c = |k: &str| sim.conditions.get(k).copied();
    match (c("windstddev"), c("windaverage")) {
        (Some(sd), Some(avg)) if avg > 0.0 => sd / avg,
        _ => c("windturbulence").unwrap_or(0.1),
    }
    .max(0.0)
}

impl LaunchSite {
    /// The launch site of a stored simulation (OpenRocket's defaults where
    /// the file says nothing).
    pub fn of(sim: Option<&crate::design::Simulation>) -> LaunchSite {
        let c = |k: &str| sim.and_then(|s| s.conditions.get(k).copied());
        let extended = sim
            .and_then(|s| s.condition_text.get("atmosphere"))
            .map(String::as_str)
            == Some("extendedisa");
        LaunchSite {
            altitude: c("launchaltitude").unwrap_or(0.0),
            temperature: if extended { c("basetemperature") } else { None },
            pressure: if extended { c("basepressure") } else { None },
            wind_speed: c("windaverage").unwrap_or(2.0),
            wind_direction: c("winddirection").map_or_else(default_wind_direction, |d| {
                (wind_from(d).to_degrees().rem_euclid(360.0) * 1e6).round() / 1e6
            }),
            rod_length: c("launchrodlength").unwrap_or(1.0),
            rod_angle: c("launchrodangle").unwrap_or(0.0),
            turbulence: sim.map_or(0.1, turbulence_of),
            wind_levels: sim
                .filter(|s| {
                    s.condition_text
                        .get("windmodeltype")
                        .is_some_and(|m| m.eq_ignore_ascii_case("multilevel"))
                })
                .map(|s| {
                    let site = c("launchaltitude").unwrap_or(0.0);
                    s.wind_levels
                        .iter()
                        .map(|l| {
                            let h = if s.wind_msl { l[0] - site } else { l[0] };
                            [
                                h,
                                l[1],
                                (l[2].to_degrees().rem_euclid(360.0) * 1e6).round() / 1e6,
                            ]
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

impl OrkFile {
    /// Open the bytes of a `.ork` file (zip, gzip or plain XML).
    pub fn open(bytes: &[u8]) -> Result<OrkFile, OrkError> {
        if bytes.starts_with(b"PK") {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
                .map_err(|e| OrkError::Container(e.to_string()))?;
            let mut entries = Vec::new();
            for i in 0..zip.len() {
                let mut f = zip
                    .by_index(i)
                    .map_err(|e| OrkError::Container(e.to_string()))?;
                let mut data = Vec::new();
                f.read_to_end(&mut data)
                    .map_err(|e| OrkError::Container(e.to_string()))?;
                entries.push((f.name().to_string(), data));
            }
            let xml_entry = entries
                .iter()
                .position(|(n, _)| n == "rocket.ork")
                .or_else(|| {
                    entries
                        .iter()
                        .position(|(n, _)| n.ends_with(".ork") || n.ends_with(".xml"))
                })
                .ok_or_else(|| OrkError::Container("no rocket.ork entry in archive".into()))?;
            let xml = String::from_utf8(entries[xml_entry].1.clone())
                .map_err(|e| OrkError::Container(e.to_string()))?;
            Ok(OrkFile {
                container: Container::Zip,
                entries,
                xml_entry,
                xml,
            })
        } else if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut xml = String::new();
            flate2::read::GzDecoder::new(bytes)
                .read_to_string(&mut xml)
                .map_err(|e| OrkError::Container(e.to_string()))?;
            Ok(OrkFile {
                container: Container::Gzip,
                entries: Vec::new(),
                xml_entry: 0,
                xml,
            })
        } else {
            let xml = String::from_utf8(bytes.to_vec())
                .map_err(|e| OrkError::Container(e.to_string()))?;
            Ok(OrkFile {
                container: Container::Plain,
                entries: Vec::new(),
                xml_entry: 0,
                xml,
            })
        }
    }

    pub fn open_path(path: &std::path::Path) -> Result<OrkFile, OrkError> {
        let bytes = std::fs::read(path).map_err(|e| OrkError::Io(path.display().to_string(), e))?;
        OrkFile::open(&bytes)
    }

    /// The design XML as it stands.
    pub fn xml(&self) -> &str {
        &self.xml
    }

    /// The design as it stands (with any thrust curves stored in the file).
    pub fn design(&self) -> Result<Design, OrkError> {
        ork::read_bytes(&self.to_bytes())
    }

    /// The file as it stands, stored the way it was opened.
    /// Replace the whole design XML, after checking it still reads as a design.
    pub(crate) fn replace_xml(&mut self, xml: String) -> Result<(), String> {
        ork::parse_xml(&xml).map_err(|e| e.to_string())?;
        self.xml = xml;
        Ok(())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        match self.container {
            Container::Plain => self.xml.as_bytes().to_vec(),
            Container::Gzip => {
                let mut e =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(self.xml.as_bytes()).expect("write to memory");
                e.finish().expect("write to memory")
            }
            Container::Zip => {
                let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated);
                for (i, (name, data)) in self.entries.iter().enumerate() {
                    w.start_file(name.as_str(), opts).expect("write to memory");
                    let data = if i == self.xml_entry {
                        self.xml.as_bytes()
                    } else {
                        data.as_slice()
                    };
                    w.write_all(data).expect("write to memory");
                }
                w.finish().expect("write to memory").into_inner()
            }
        }
    }

    /// A file stored beside the design in the archive (a decal image).
    pub fn entry(&self, name: &str) -> Option<&[u8]> {
        let name = name.trim_start_matches('/');
        self.entries
            .iter()
            .enumerate()
            .find(|(i, (n, _))| *i != self.xml_entry && n.trim_start_matches('/') == name)
            .map(|(_, (_, d))| d.as_slice())
    }

    /// Stores a file beside the design (a decal image), replacing one of
    /// the same name. A plain or gzip `.ork` becomes a zip archive, as
    /// OpenRocket writes one with decals.
    pub fn add_entry(&mut self, name: &str, data: Vec<u8>) {
        if !matches!(self.container, Container::Zip) {
            self.container = Container::Zip;
            self.entries = vec![("rocket.ork".into(), Vec::new())];
            self.xml_entry = 0;
        }
        match self
            .entries
            .iter()
            .position(|(n, _)| n.trim_start_matches('/') == name)
        {
            Some(i) if i != self.xml_entry => self.entries[i].1 = data,
            _ => self.entries.push((name.to_string(), data)),
        }
    }

    /// Sets a part's paint, shine and decal (OpenRocket's `<appearance>`).
    pub fn set_appearance(
        &mut self,
        part_id: &str,
        a: &crate::design::Appearance,
    ) -> Result<(), String> {
        let [r, g, b, al] = a.paint;
        let mut inner = format!(
            "<paint red=\"{r}\" green=\"{g}\" blue=\"{b}\" alpha=\"{al}\"/><shine>{}</shine><opacityaffectstexture>false</opacityaffectstexture>",
            a.shine.clamp(0.0, 1.0)
        );
        if let Some(d) = &a.decal {
            let edge = match d.edge.as_str() {
                "REPEAT" | "MIRROR" | "CLAMP" | "STICKER" => d.edge.as_str(),
                _ => return Err(format!("'{}' is not a decal edge mode", d.edge)),
            };
            let finite = [
                d.rotation,
                d.center[0],
                d.center[1],
                d.offset[0],
                d.offset[1],
                d.scale[0],
                d.scale[1],
            ]
            .iter()
            .all(|v| v.is_finite());
            if !finite || d.scale[0] == 0.0 || d.scale[1] == 0.0 {
                return Err(
                    "the decal's placement needs finite numbers and a scale that is not 0".into(),
                );
            }
            inner += &format!(
                "<decal name=\"{}\" rotation=\"{}\" edgemode=\"{edge}\"><center x=\"{}\" y=\"{}\"/><offset x=\"{}\" y=\"{}\"/><scale x=\"{}\" y=\"{}\"/></decal>",
                escape(&d.image),
                d.rotation,
                d.center[0],
                d.center[1],
                d.offset[0],
                d.offset[1],
                d.scale[0],
                d.scale[1]
            );
        }
        self.put(part_id, "appearance", "", &inner)
    }

    /// Removes a part's paint and decal, so it shows its material again.
    pub fn unset_appearance(&mut self, part_id: &str) -> Result<(), String> {
        let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
        let range = self.part(&doc, part_id)?;
        let node = doc
            .descendants()
            .find(|n| n.range() == range)
            .expect("found above");
        let r = node
            .children()
            .find(|c| c.has_tag_name("appearance"))
            .map(|c| c.range());
        drop(doc);
        if let Some(r) = r {
            self.xml.replace_range(r, "");
        }
        Ok(())
    }

    /// Byte range of the element of the part with OpenRocket id `part_id`.
    fn part(
        &self,
        doc: &roxmltree::Document,
        part_id: &str,
    ) -> Result<std::ops::Range<usize>, String> {
        doc.descendants()
            .find(|n| {
                n.is_element()
                    && n.parent().is_some_and(|p| p.has_tag_name("subcomponents"))
                    && n.children()
                        .any(|c| c.has_tag_name("id") && c.text().map(str::trim) == Some(part_id))
            })
            .map(|n| n.range())
            .ok_or_else(|| format!("no part with id {part_id} in the file"))
    }

    /// Replace (or add) the child element `name` of the part's element with
    /// `inner` (already escaped) and `attrs` (already escaped, may be empty).
    pub(crate) fn put(
        &mut self,
        part_id: &str,
        name: &str,
        attrs: &str,
        inner: &str,
    ) -> Result<(), String> {
        let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
        let range = self.part(&doc, part_id)?;
        let node = doc
            .descendants()
            .find(|n| n.range() == range)
            .expect("found above");
        let new = format!("<{name}{attrs}>{inner}</{name}>");
        let (start, end) = match node.children().find(|c| c.has_tag_name(name)) {
            Some(c) => (c.range().start, c.range().end),
            None => {
                // After the <name> element (or the <id>), where OpenRocket
                // writes properties; the order does not matter to it.
                let after = node
                    .children()
                    .find(|c| c.has_tag_name("name"))
                    .or_else(|| node.children().find(|c| c.has_tag_name("id")))
                    .ok_or("part without a name or id")?;
                (after.range().end, after.range().end)
            }
        };
        drop(doc);
        self.xml.replace_range(start..end, &new);
        Ok(())
    }

    /// A copy without the stored flights, for reading part after part: the
    /// flight data can be most of a megabyte, and every read parses the file.
    pub fn without_flights(&self) -> OrkFile {
        let mut out = self.clone();
        let range = roxmltree::Document::parse(&self.xml).ok().and_then(|doc| {
            doc.root_element()
                .children()
                .find(|c| c.has_tag_name("simulations"))
                .map(|n| n.range())
        });
        if let Some(r) = range {
            out.xml.replace_range(r, "");
        }
        out
    }

    /// The editable properties (see [`EDITABLE`]) a part has, as written in
    /// the file (lengths in metres; radii may read `auto` or `auto 0.025`).
    pub fn properties(&self, part_id: &str) -> Result<Vec<(String, String)>, String> {
        let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
        let range = self.part(&doc, part_id)?;
        let node = doc
            .descendants()
            .find(|n| n.range() == range)
            .expect("found above");
        Ok(node
            .children()
            .filter(|c| c.is_element() && EDITABLE.contains(&c.tag_name().name()))
            .map(|c| {
                (
                    c.tag_name().name().to_string(),
                    c.text().unwrap_or("").trim().to_string(),
                )
            })
            .collect())
    }

    /// Set an editable property (see [`EDITABLE`]) of a part. Radii also take
    /// `auto` (match the neighbouring part, as OpenRocket does).
    pub fn set(&mut self, part_id: &str, property: &str, value: &str) -> Result<(), String> {
        if !EDITABLE.contains(&property) {
            return Err(format!("'{property}' cannot be edited"));
        }
        let v = value.trim();
        let ok = if property.ends_with("radius") && v == "auto" {
            true
        } else if property == "shape" {
            SHAPES.contains(&v)
        } else if property == "crosssection" {
            CROSS_SECTIONS.contains(&v)
        } else if property == "cant" {
            // Degrees, either way.
            v.parse::<f64>()
                .is_ok_and(|x| x.is_finite() && x.abs() <= 15.0)
        } else if property == "angleoffset" {
            v.parse::<f64>()
                .is_ok_and(|x| x.is_finite() && x.abs() <= 360.0)
        } else if property == "deployevent" {
            DEPLOY_EVENTS.contains(&v)
        } else if property == "separationevent" {
            SEPARATION_EVENTS.contains(&v)
        } else if property == "overridecd" {
            v.parse::<f64>()
                .is_ok_and(|x| x.is_finite() && x > 0.0 && x < 10.0)
        } else if property == "shapeparameter" {
            v.parse::<f64>().is_ok_and(|x| (0.0..=1.0).contains(&x))
        } else if property == "fincount" {
            // OpenRocket takes at most eight tube fins.
            let tubes = self.element(part_id)?.1 == "tubefinset";
            let most = if tubes { 8 } else { 64 };
            v.parse::<u32>().is_ok_and(|n| (1..=most).contains(&n))
        } else {
            v.parse::<f64>().is_ok_and(|x| x.is_finite() && x >= 0.0)
                && !(matches!(property, "length" | "radius") && v.parse::<f64>() == Ok(0.0))
        };
        if !ok {
            return Err(format!("{property}: '{value}' is not a valid value"));
        }
        if property == "angleoffset" {
            // Fins keep their angle twice, and OpenRocket reads the last one.
            self.put(part_id, property, " method=\"fixed\"", &escape(v))?;
            self.put(part_id, "rotation", "", &escape(v))?;
            return Ok(());
        }
        self.put(part_id, property, "", &escape(v))?;
        if property.starts_with("deploy") {
            self.set_in_configurations(part_id, "deploymentconfiguration", property, v)?;
        }
        if property.starts_with("separation") {
            self.set_in_configurations(part_id, "separationconfiguration", property, v)?;
        }
        Ok(())
    }

    /// Sets `property` inside each per-configuration override element of a
    /// part that has it, so an edit applies to every flight configuration.
    fn set_in_configurations(
        &mut self,
        part_id: &str,
        per: &str,
        property: &str,
        value: &str,
    ) -> Result<(), String> {
        loop {
            let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
            let range = self.part(&doc, part_id)?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found above");
            let stale = node
                .children()
                .filter(|c| c.has_tag_name(per))
                .filter_map(|c| c.children().find(|e| e.has_tag_name(property)))
                .find(|e| e.text().map(str::trim) != Some(value))
                .map(|e| e.range());
            drop(doc);
            let Some(r) = stale else { return Ok(()) };
            self.xml
                .replace_range(r, &format!("<{property}>{}</{property}>", escape(value)));
        }
    }

    /// Remove an editable property from a part, so OpenRocket's own value
    /// applies again (an override that is cleared, say).
    pub fn unset(&mut self, part_id: &str, property: &str) -> Result<(), String> {
        if !EDITABLE.contains(&property) {
            return Err(format!("'{property}' cannot be edited"));
        }
        let flag = OVERRIDE_FLAGS.iter().find(|f| f.0 == property).map(|f| f.1);
        for name in std::iter::once(property).chain(flag) {
            let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
            let range = self.part(&doc, part_id)?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found above");
            let Some(r) = node
                .children()
                .find(|c| c.has_tag_name(name))
                .map(|c| c.range())
            else {
                continue;
            };
            drop(doc);
            self.xml.replace_range(r, "");
        }
        Ok(())
    }

    /// Whether an override also stands for the parts inside (mass or drag).
    pub fn set_override_children(
        &mut self,
        part_id: &str,
        property: &str,
        on: bool,
    ) -> Result<(), String> {
        let flag = OVERRIDE_FLAGS
            .iter()
            .find(|f| f.0 == property)
            .ok_or("only mass and drag overrides cover the parts inside")?
            .1;
        self.put(part_id, flag, "", if on { "true" } else { "false" })
    }

    /// Rename a part.
    pub fn rename(&mut self, part_id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a part needs a name".into());
        }
        self.put(part_id, "name", "", &escape(name))
    }

    /// Give a part a material by name and density (kg/m³ for bulk, kg/m²
    /// for surface, kg/m for line materials), keeping its material type.
    /// Sets a part's material. `density` (kg/m³) applies to bulk
    /// materials only: with `None`, or for surface and line materials
    /// (parachute cloth, cords) whose density is per area or length, the
    /// file's own density is kept and only the name changes.
    pub fn set_material(
        &mut self,
        part_id: &str,
        name: &str,
        density: Option<f64>,
    ) -> Result<(), String> {
        self.set_material_of(part_id, "material", name, density)
    }

    /// Like [`OrkFile::set_material`] for another material element of the
    /// part, such as a parachute's `linematerial` (its shroud lines).
    pub fn set_material_of(
        &mut self,
        part_id: &str,
        element: &str,
        name: &str,
        density: Option<f64>,
    ) -> Result<(), String> {
        if let Some(d) = density {
            if !(d.is_finite() && d > 0.0) {
                return Err(format!("material density {d} is not valid"));
            }
        }
        let (kind, existing) = {
            let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
            let range = self.part(&doc, part_id)?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found above");
            let mat = node.children().find(|c| c.has_tag_name(element));
            (
                mat.and_then(|m| m.attribute("type"))
                    .unwrap_or("bulk")
                    .to_string(),
                mat.and_then(|m| m.attribute("density")).map(str::to_string),
            )
        };
        let density = match (kind.as_str(), density) {
            ("bulk", Some(d)) => d.to_string(),
            _ => existing.ok_or(format!("part {part_id} has no material density to keep"))?,
        };
        self.put(
            part_id,
            element,
            &format!(
                " type=\"{}\" density=\"{}\"",
                escape(&kind),
                escape(&density)
            ),
            &escape(name),
        )
    }

    /// Launch conditions of every simulation in the file (OpenRocket's
    /// launch site, atmosphere, wind and rail settings). Stored flights are
    /// dropped (marked outdated, as OpenRocket does) so they are flown
    /// again with the new conditions. A file without simulations gets one.
    pub fn set_launch_site(&mut self, site: &LaunchSite) -> Result<(), String> {
        let num = |v: f64| format!("{v}");
        let fields: Vec<(&str, String)> = vec![
            ("launchaltitude", num(site.altitude)),
            ("windaverage", num(site.wind_speed)),
            ("launchrodlength", num(site.rod_length)),
            ("launchrodangle", num(site.rod_angle)),
            ("windturbulence", num(site.turbulence)),
        ];
        if !(site.turbulence.is_finite() && (0.0..=1.0).contains(&site.turbulence)) {
            return Err("turbulence must be between 0 and 100 %".into());
        }
        let atmo = match (site.temperature, site.pressure) {
            (Some(t), Some(p)) => format!(
                "<atmosphere model=\"extendedisa\"><basetemperature>{t}</basetemperature><basepressure>{p}</basepressure><baserelativehumidity>0.0</baserelativehumidity></atmosphere>"
            ),
            _ => "<atmosphere model=\"isa\"/>".to_string(),
        };
        for l in &site.wind_levels {
            if !(l.iter().all(|v| v.is_finite()) && l[0] >= 0.0 && l[1] >= 0.0) {
                return Err("wind levels need a height and speed of 0 or more".into());
            }
        }
        let mut levels = site.wind_levels.clone();
        levels.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let multi = !levels.is_empty();
        let wind_el = format!(
            "<wind model=\"multilevel\" altituderef=\"agl\">{}</wind>",
            levels
                .iter()
                .map(|l| format!(
                    "<windlevel altitude=\"{}\" speed=\"{}\" direction=\"{}\" standarddeviation=\"{}\"/>",
                    l[0],
                    l[1],
                    l[2].to_radians(),
                    site.turbulence * l[1]
                ))
                .collect::<String>()
        );
        let model = if multi { "MultiLevel" } else { "Average" };
        let doc = roxmltree::Document::parse(&self.xml).map_err(|e| e.to_string())?;
        let sims: Vec<roxmltree::Node> = doc
            .descendants()
            .filter(|n| {
                n.has_tag_name("simulation")
                    && n.parent().is_some_and(|p| p.has_tag_name("simulations"))
            })
            .collect();
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        if sims.is_empty() {
            let root = doc.root_element();
            let config = doc
                .descendants()
                .find(|n| {
                    n.has_tag_name("motorconfiguration") && n.attribute("default") == Some("true")
                })
                .or_else(|| {
                    doc.descendants()
                        .find(|n| n.has_tag_name("motorconfiguration"))
                })
                .and_then(|n| n.attribute("configid"))
                .map(|c| format!("<configid>{}</configid>", escape(c)))
                .unwrap_or_default();
            let mut inner = String::new();
            for (k, v) in &fields {
                inner.push_str(&format!("<{k}>{v}</{k}>"));
            }
            if multi {
                inner.push_str(&wind_el);
                inner.push_str(&format!("<windmodeltype>{model}</windmodeltype>"));
            }
            let block = format!(
                "<simulations><simulation status=\"outdated\"><name>Simulation 1</name><simulator>RK4Simulator</simulator><calculator>BarrowmanCalculator</calculator><conditions>{config}{inner}<launchroddirection>90.0</launchroddirection><winddirection>1.5707963267948966</winddirection><launchintowind>true</launchintowind><launchlatitude>28.61</launchlatitude><launchlongitude>-80.6</launchlongitude><geodeticmethod>spherical</geodeticmethod>{atmo}<gravity model=\"wgs\"/><timestep>0.05</timestep><maxtime>1200.0</maxtime></conditions></simulation></simulations>\n"
            );
            let close = root.range().end - format!("</{}>", root.tag_name().name()).len();
            edits.push((close..close, block));
        }
        for sim in &sims {
            let Some(cond) = sim.children().find(|c| c.has_tag_name("conditions")) else {
                continue;
            };
            let mut add = String::new();
            for (k, v) in &fields {
                match cond.children().find(|c| c.has_tag_name(*k)) {
                    Some(c) => edits.push((c.range(), format!("<{k}>{v}</{k}>"))),
                    None => add.push_str(&format!("<{k}>{v}</{k}>")),
                }
            }
            match cond.children().find(|c| c.has_tag_name("atmosphere")) {
                Some(c) => edits.push((c.range(), atmo.clone())),
                None => add.push_str(&atmo),
            }
            // OpenRocket 24+ reads the average wind from its own element.
            if let Some(c) = cond
                .children()
                .find(|c| c.has_tag_name("wind") && c.attribute("model") == Some("average"))
            {
                let dir = c
                    .children()
                    .find(|d| d.has_tag_name("direction"))
                    .and_then(|d| d.text())
                    .unwrap_or("1.5707963267948966")
                    .trim()
                    .to_string();
                edits.push((
                    c.range(),
                    format!(
                        "<wind model=\"average\"><speed>{}</speed><direction>{}</direction><standarddeviation>{}</standarddeviation></wind>",
                        site.wind_speed,
                        escape(&dir),
                        site.turbulence * site.wind_speed
                    ),
                ));
            }
            // Wind by height: OpenRocket's multi-level wind element and the
            // model switch; the average wind stays for OpenRocket's other view.
            let ml = cond
                .children()
                .find(|c| c.has_tag_name("wind") && c.attribute("model") == Some("multilevel"));
            match (ml, multi) {
                (Some(c), _) if multi => edits.push((c.range(), wind_el.clone())),
                (None, true) => add.push_str(&wind_el),
                _ => {}
            }
            match cond.children().find(|c| c.has_tag_name("windmodeltype")) {
                Some(c) => {
                    edits.push((c.range(), format!("<windmodeltype>{model}</windmodeltype>")))
                }
                None if multi => add.push_str(&format!("<windmodeltype>{model}</windmodeltype>")),
                None => {}
            }
            if !add.is_empty() {
                let at = cond.range().end - "</conditions>".len();
                edits.push((at..at, add));
            }
            if let Some(fd) = sim.children().find(|c| c.has_tag_name("flightdata")) {
                edits.push((fd.range(), String::new()));
            }
            // status="outdated" on the <simulation> tag.
            let open_end = self.xml[sim.range().start..]
                .find('>')
                .map(|k| sim.range().start + k)
                .ok_or("broken simulation element")?;
            let tag = &self.xml[sim.range().start..open_end];
            match tag.find("status=\"") {
                Some(k) => {
                    let a = sim.range().start + k + "status=\"".len();
                    let b = a + self.xml[a..].find('"').ok_or("broken attribute")?;
                    edits.push((a..b, "outdated".into()));
                }
                None => {
                    let a = sim.range().start + "<simulation".len();
                    edits.push((a..a, " status=\"outdated\"".into()));
                }
            }
        }
        drop(sims);
        drop(doc);
        edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        let mut xml = self.xml.clone();
        for (r, v) in edits {
            xml.replace_range(r, &v);
        }
        self.replace_xml(xml)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_read_the_same_without_the_flights() {
        let p = example()
            .parent()
            .unwrap()
            .join("Two stage high power rocket.ork");
        let f = OrkFile::open_path(&p).unwrap();
        let slim = f.without_flights();
        assert!(slim.xml.len() * 5 < f.xml.len());
        for c in &f.design().unwrap().components {
            assert_eq!(slim.properties(&c.id).ok(), f.properties(&c.id).ok());
            assert_eq!(
                format!("{:?}", slim.position(&c.id)),
                format!("{:?}", f.position(&c.id))
            );
        }
    }

    #[test]
    fn stage_separation_is_editable_in_every_configuration() {
        let p = example()
            .parent()
            .unwrap()
            .join("Two stage high power rocket.ork");
        let mut f = OrkFile::open_path(&p).unwrap();
        let d = f.design().unwrap();
        let booster = d.stages[1].id.clone();
        f.set(&booster, "separationevent", "burnout").unwrap();
        f.set(&booster, "separationdelay", "1.5").unwrap();
        assert!(f.set(&booster, "separationevent", "apogee").is_err());
        let d = f.design().unwrap();
        let sep = d.stages[1].separation.as_ref().unwrap();
        assert_eq!(sep.default.event, "burnout");
        assert_eq!(sep.default.delay, 1.5);
        for e in sep.per_config.values() {
            assert_eq!((e.event.as_str(), e.delay), ("burnout", 1.5));
        }
    }

    #[test]
    fn deployment_and_overrides_are_editable() {
        let mut f = OrkFile::open(crate::orkbuild::starter("T").as_bytes()).unwrap();
        let d = crate::ork::parse_xml(&f.xml).unwrap();
        let chute = d
            .components
            .iter()
            .find(|c| c.kind == "parachute")
            .unwrap()
            .id
            .clone();
        let tube = d
            .components
            .iter()
            .find(|c| c.kind == "bodytube")
            .unwrap()
            .id
            .clone();
        f.set(&chute, "deployevent", "altitude").unwrap();
        f.set(&chute, "deployaltitude", "150").unwrap();
        assert!(f.set(&chute, "deployevent", "whenever").is_err());
        f.set(&tube, "overridemass", "0.25").unwrap();
        f.set_override_children(&tube, "overridemass", true)
            .unwrap();
        f.set(&tube, "overridecd", "0.4").unwrap();
        let fins = d
            .components
            .iter()
            .find(|c| c.kind.ends_with("finset"))
            .unwrap()
            .id
            .clone();
        f.set(&fins, "cant", "-2").unwrap();
        f.set(&fins, "crosssection", "airfoil").unwrap();
        assert!(f.set(&fins, "cant", "40").is_err());
        let d = crate::ork::parse_xml(&f.xml).unwrap();
        let c = d.components.iter().find(|c| c.id == chute).unwrap();
        let e = &c.deployment.as_ref().unwrap().default;
        assert_eq!((e.event.as_str(), e.altitude), ("altitude", 150.0));
        let t = d.components.iter().find(|c| c.id == tube).unwrap();
        assert!((t.mass - 0.25).abs() < 1e-12 && t.overrides_children);
        assert_eq!(t.cd_override, Some(0.4));
        let fin = d.components.iter().find(|c| c.id == fins).unwrap();
        assert!(
            matches!(&fin.geometry, crate::design::Geometry::FinSet { cant, cross_section, .. }
            if (cant + 2f64.to_radians()).abs() < 1e-12 && cross_section == "airfoil")
        );
        // Cleared: back to the computed mass, with its flag gone too.
        f.unset(&tube, "overridemass").unwrap();
        f.unset(&tube, "overridecd").unwrap();
        assert!(!f.xml.contains("overridesubcomponentsmass"));
        let d = crate::ork::parse_xml(&f.xml).unwrap();
        let t = d.components.iter().find(|c| c.id == tube).unwrap();
        assert!((t.mass - 0.25).abs() > 1e-6 && t.cd_override.is_none());
    }

    #[test]
    fn nose_shape_and_shoulder_are_editable() {
        let mut f = OrkFile::open(crate::orkbuild::starter("T").as_bytes()).unwrap();
        let d = crate::ork::parse_xml(&f.xml).unwrap();
        let nose = d
            .components
            .iter()
            .find(|c| c.kind == "nosecone")
            .unwrap()
            .id
            .clone();
        f.set(&nose, "shape", "haack").unwrap();
        f.set(&nose, "shapeparameter", "0").unwrap();
        f.set(&nose, "aftshoulderlength", "0.05").unwrap();
        assert!(f.set(&nose, "shape", "banana").is_err());
        assert!(f.set(&nose, "shapeparameter", "2").is_err());
        let d = crate::ork::parse_xml(&f.xml).unwrap();
        let c = d.components.iter().find(|c| c.id == nose).unwrap();
        assert!(
            matches!(&c.geometry, crate::design::Geometry::NoseCone { shape, .. } if shape == "haack")
        );
        assert!((c.shoulders[0].length - 0.05).abs() < 1e-12);
    }

    #[test]
    fn launch_site_round_trips_and_drops_stale_flights() {
        let site = LaunchSite {
            altitude: 1400.0,
            temperature: Some(308.15),
            pressure: Some(86_000.0),
            wind_speed: 4.0,
            wind_direction: 90.0,
            rod_length: 2.4,
            rod_angle: 3.0,
            wind_levels: vec![[0.0, 2.0, 270.0], [300.0, 9.0, 250.0]],
            turbulence: 0.15,
        };
        // A new rocket has no simulation: one is added.
        let mut f = OrkFile::open(crate::orkbuild::starter("T").as_bytes()).unwrap();
        f.set_launch_site(&site).unwrap();
        let d = f.design().unwrap();
        assert_eq!(d.simulations.len(), 1);
        assert_eq!(LaunchSite::of(d.simulations.first()), site);
        let flown = crate::sim::SimOptions::from_simulation(&d.simulations[0]);
        assert!((flown.wind_direction - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((wind_from(90.0) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let o = crate::sim::SimOptions::from_simulation(&d.simulations[0]);
        assert_eq!(
            o.atmosphere
                .launch_temperature(1400.0)
                .map(|t| (t * 100.0).round()),
            Some(30815.0)
        );
        // A file with stored flights: conditions replaced, flights dropped.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../validation/openrocket/examples/A simple model rocket.ork"
        );
        let mut f = OrkFile::open_path(std::path::Path::new(path)).unwrap();
        let n = f.design().unwrap().simulations.len();
        f.set_launch_site(&LaunchSite {
            temperature: None,
            pressure: None,
            wind_levels: Vec::new(),
            ..site.clone()
        })
        .unwrap();
        let d = f.design().unwrap();
        assert_eq!(d.simulations.len(), n);
        for s in &d.simulations {
            assert!(s.branches.iter().all(|b| b.is_empty()), "{}", s.name);
            let got = LaunchSite::of(Some(s));
            assert_eq!(
                (got.altitude, got.rod_length, got.temperature),
                (1400.0, 2.4, None)
            );
        }
        assert!(!f.xml().contains("<flightdata"));
        assert!(f.xml().matches("status=\"outdated\"").count() >= n);
    }
    use std::path::PathBuf;

    fn example() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../validation/openrocket/examples/Dual parachute deployment.ork")
    }

    #[test]
    fn unedited_file_reads_the_same() {
        let f = OrkFile::open_path(&example()).unwrap();
        let a = ork::read_file(&example()).unwrap();
        let b = f.design().unwrap();
        assert_eq!(a.components.len(), b.components.len());
        for (x, y) in a.components.iter().zip(&b.components) {
            assert_eq!(x.name, y.name);
            assert_eq!(x.x, y.x);
            assert_eq!(x.mass, y.mass);
        }
        assert_eq!(a.simulations.len(), b.simulations.len());
        // Other zip entries are carried over.
        let again = OrkFile::open(&f.to_bytes()).unwrap();
        assert_eq!(again.entries.len(), f.entries.len());
        assert_eq!(again.xml, f.xml);
    }

    #[test]
    fn edits_change_only_what_they_name() {
        let mut f = OrkFile::open_path(&example()).unwrap();
        let before = f.design().unwrap();
        let tube = before
            .components
            .iter()
            .position(|c| c.kind == "bodytube")
            .unwrap();
        let id = before.components[tube].id.clone();
        let old_len = before.components[tube].length;
        let xml_before = f.xml.clone();
        f.set(&id, "length", &(old_len + 0.1).to_string()).unwrap();
        let after = f.design().unwrap();
        assert!((after.components[tube].length - old_len - 0.1).abs() < 1e-12);
        // It gets heavier and the rocket longer: parts behind it move back.
        assert!(after.components[tube].mass > before.components[tube].mass);
        assert!((after.length() - before.length() - 0.1).abs() < 1e-9);
        // The XML differs only inside that element.
        let diff_start = xml_before
            .bytes()
            .zip(f.xml.bytes())
            .position(|(a, b)| a != b)
            .unwrap();
        let open = xml_before[..diff_start].rfind('<').unwrap();
        assert!(xml_before[open..].starts_with("<length>"));
        let rest = &xml_before[diff_start..];
        assert!(f.xml.ends_with(&rest[rest.find("</length>").unwrap()..]));
        // Bad values are refused and leave the file alone.
        let xml = f.xml.clone();
        assert!(f.set(&id, "length", "-1").is_err());
        assert!(f.set(&id, "density", "1").is_err());
        assert!(f.set("nope", "length", "1").is_err());
        assert_eq!(f.xml, xml);
    }

    #[test]
    fn material_without_density_keeps_the_file_density() {
        let mut f = OrkFile::open_path(&example()).unwrap();
        let d = f.design().unwrap();
        let chute = d.components.iter().find(|c| c.kind == "parachute").unwrap();
        let nose = &d.components[0];
        let (chute_d, nose_d) = (
            chute.material.as_ref().unwrap().density,
            nose.material.as_ref().unwrap().density,
        );
        // Cloth is per area: a bulk density must not overwrite it.
        f.set_material(&chute.id, "Nylon [generic-nylon]", Some(1140.0))
            .unwrap();
        f.set_material(&nose.id, "Glass/epoxy [generic-glass-epoxy]", None)
            .unwrap();
        let d2 = ork::read_bytes(&f.to_bytes()).unwrap();
        let c2 = d2.components.iter().find(|c| c.id == chute.id).unwrap();
        assert_eq!(c2.material.as_ref().unwrap().density, chute_d);
        assert_eq!(c2.material.as_ref().unwrap().name, "Nylon [generic-nylon]");
        assert_eq!(d2.components[0].material.as_ref().unwrap().density, nose_d);
    }

    #[test]
    fn fin_and_material_edits_round_trip() {
        let mut f = OrkFile::open_path(&example()).unwrap();
        let d = f.design().unwrap();
        let fins = d
            .components
            .iter()
            .position(|c| c.kind == "trapezoidfinset")
            .unwrap();
        let id = d.components[fins].id.clone();
        f.set(&id, "fincount", "4").unwrap();
        f.set(&id, "height", "0.1").unwrap();
        f.set_material(&id, "Aluminium 6061-T6", Some(2700.0))
            .unwrap();
        f.rename(&id, "Fins <new>").unwrap();
        let props = f.properties(&id).unwrap();
        assert!(
            props.contains(&("fincount".to_string(), "4".to_string())),
            "{props:?}"
        );
        assert!(props.iter().any(|(k, _)| k == "rootchord"));
        let saved = f.to_bytes();
        let d2 = ork::read_bytes(&saved).unwrap();
        let c = &d2.components[fins];
        assert_eq!(c.name, "Fins <new>");
        assert_eq!(c.material.as_ref().unwrap().name, "Aluminium 6061-T6");
        assert_eq!(c.material.as_ref().unwrap().density, 2700.0);
        match &c.geometry {
            crate::design::Geometry::FinSet { count, shape, .. } => {
                assert_eq!(*count, 4);
                assert!((shape.height() - 0.1).abs() < 1e-12);
            }
            g => panic!("{g:?}"),
        }
        // Heavier fins: denser material, bigger and one more.
        assert!(c.mass > 2.0 * d.components[fins].mass);
    }
}
