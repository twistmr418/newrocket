//! Reader for OpenRocket `.ork` design files.
//!
//! Handles the three containers OpenRocket has used (ZIP with `rocket.ork`
//! inside, gzip, plain XML), resolves every part to an absolute axial
//! position using OpenRocket's positioning rules (after, top, middle,
//! bottom, absolute), and reads stored simulation data.

use crate::design::{
    Component, ConfigEvent, Design, DesignMaterial, EventSpec, FinShape, FlightBranch, FlightEvent,
    Geometry, MotorMount, MountedMotor, Shoulder, ShroudLines, Simulation, Stage,
};
use crate::shapes;
use roxmltree::{Document, Node};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum OrkError {
    #[error("cannot read {0}: {1}")]
    Io(String, std::io::Error),
    #[error("not a valid .ork container: {0}")]
    Container(String),
    #[error("invalid XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("not an OpenRocket document (root element is <{0}>)")]
    NotOpenRocket(String),
    #[error("{0}")]
    Format(String),
}

/// Assemblies whose length comes from their children.
const ASSEMBLIES: &[&str] = &["stage", "podset", "parallelstage"];

/// Elements that are rocket parts (children of `<subcomponents>`).
const PART_KINDS: &[&str] = &[
    "stage",
    "podset",
    "parallelstage",
    "nosecone",
    "bodytube",
    "transition",
    "innertube",
    "tubecoupler",
    "centeringring",
    "bulkhead",
    "engineblock",
    "trapezoidfinset",
    "ellipticalfinset",
    "freeformfinset",
    "tubefinset",
    "launchlug",
    "railbutton",
    "parachute",
    "streamer",
    "shockcord",
    "masscomponent",
];

/// Read a design from a file path.
pub fn read_file(path: &Path) -> Result<Design, OrkError> {
    let bytes = std::fs::read(path).map_err(|e| OrkError::Io(path.display().to_string(), e))?;
    read_bytes(&bytes)
}

/// Read a design from the bytes of a `.ork` file.
pub fn read_bytes(bytes: &[u8]) -> Result<Design, OrkError> {
    let xml = extract_xml(bytes)?;
    let mut design = parse_xml(&xml)?;
    if bytes.starts_with(b"PK") {
        for (name, text) in thrust_curves(bytes) {
            let stem = name
                .rsplit('/')
                .next()
                .unwrap_or(&name)
                .rsplit_once('.')
                .map_or(name.as_str(), |(a, _)| a)
                .to_string();
            let parsed = if name.to_ascii_lowercase().ends_with(".eng") {
                crate::motor::parse_eng(&text)
            } else {
                crate::motor::parse_rse(&text)
            };
            match parsed {
                Ok(mut m) if !m.is_empty() => {
                    design.motor_data.insert(stem, m.remove(0));
                }
                Ok(_) => {}
                Err(e) => design.warnings.push(format!("motor file {name}: {e}")),
            }
        }
    }
    Ok(design)
}

/// Thrust-curve files stored next to the design in a zipped `.ork`.
fn thrust_curves(bytes: &[u8]) -> Vec<(String, String)> {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
        return vec![];
    };
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let Ok(mut f) = zip.by_index(i) else { continue };
        let name = f.name().to_string();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".rse") || lower.ends_with(".eng") {
            let mut s = String::new();
            if f.read_to_string(&mut s).is_ok() {
                out.push((name, s));
            }
        }
    }
    out
}

/// An event setting such as `<deployevent>`/`<deployaltitude>`/`<deploydelay>`
/// with its per-configuration overrides in `<{per}>` elements.
fn config_event(n: Node, prefix: &str, per: &str) -> Option<ConfigEvent> {
    let spec = |m: Node| {
        text(m, &format!("{prefix}event")).map(|e| EventSpec {
            event: e.to_ascii_lowercase(),
            altitude: num(m, &format!("{prefix}altitude")).unwrap_or(0.0),
            delay: num(m, &format!("{prefix}delay")).unwrap_or(0.0),
        })
    };
    let default = spec(n)?;
    let per_config = n
        .children()
        .filter(|c| c.has_tag_name(per))
        .filter_map(|c| Some((c.attribute("configid")?.to_string(), spec(c)?)))
        .collect();
    Some(ConfigEvent {
        default,
        per_config,
    })
}

/// Motors in a `<motormount>`.
fn motor_mount(m: Node, component: usize, cluster: Option<&str>) -> MotorMount {
    let ign = |n: Node| EventSpec {
        event: text(n, "ignitionevent")
            .unwrap_or("automatic")
            .to_ascii_lowercase(),
        altitude: 0.0,
        delay: num(n, "ignitiondelay").unwrap_or(0.0),
    };
    let overrides: BTreeMap<String, EventSpec> = m
        .children()
        .filter(|c| c.has_tag_name("ignitionconfiguration"))
        .filter_map(|c| Some((c.attribute("configid")?.to_string(), ign(c))))
        .collect();
    let motors = m
        .children()
        .filter(|c| c.has_tag_name("motor"))
        .filter_map(|c| {
            let id = c.attribute("configid")?.to_string();
            let delay = text(c, "delay").and_then(|d| d.parse::<f64>().ok());
            Some((
                id.clone(),
                MountedMotor {
                    digest: text(c, "digest").map(str::to_string),
                    manufacturer: text(c, "manufacturer").unwrap_or("").into(),
                    designation: text(c, "designation").unwrap_or("").into(),
                    diameter: num(c, "diameter").unwrap_or(0.0),
                    length: num(c, "length").unwrap_or(0.0),
                    delay,
                    ignition: overrides.get(&id).cloned(),
                },
            ))
        })
        .collect();
    let count = match cluster.unwrap_or("single") {
        "single" => 1,
        "double" => 2,
        c => c
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(1),
    };
    MotorMount {
        component,
        overhang: num(m, "overhang").unwrap_or(0.0),
        count,
        ignition: ign(m),
        motors,
    }
}

fn extract_xml(bytes: &[u8]) -> Result<String, OrkError> {
    if bytes.starts_with(b"PK") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| OrkError::Container(e.to_string()))?;
        let name = (0..zip.len())
            .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
            .find(|n| n == "rocket.ork")
            .or_else(|| {
                (0..zip.len())
                    .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
                    .find(|n| n.ends_with(".ork") || n.ends_with(".xml"))
            })
            .ok_or_else(|| OrkError::Container("no rocket.ork entry in archive".into()))?;
        let mut s = String::new();
        zip.by_name(&name)
            .map_err(|e| OrkError::Container(e.to_string()))?
            .read_to_string(&mut s)
            .map_err(|e| OrkError::Container(e.to_string()))?;
        Ok(s)
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut s = String::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_string(&mut s)
            .map_err(|e| OrkError::Container(e.to_string()))?;
        Ok(s)
    } else {
        String::from_utf8(bytes.to_vec()).map_err(|e| OrkError::Container(e.to_string()))
    }
}

/// A part's `<appearance>` (paint, shine, decal).
fn appearance(c: Node) -> Option<crate::design::Appearance> {
    let a = child(c, "appearance")?;
    let paint = child(a, "paint").map(|p| {
        let ch = |k: &str, d: u8| {
            p.attribute(k)
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map_or(d, |v| v.clamp(0.0, 255.0) as u8)
        };
        [
            ch("red", 255),
            ch("green", 255),
            ch("blue", 255),
            ch("alpha", 255),
        ]
    })?;
    let xy = |n: Option<Node>, d: [f64; 2]| {
        n.map_or(d, |n| {
            let f = |k: &str, d: f64| n.attribute(k).and_then(|v| v.parse().ok()).unwrap_or(d);
            [f("x", d[0]), f("y", d[1])]
        })
    };
    let decal = child(a, "decal").and_then(|d| {
        Some(crate::design::Decal {
            image: d.attribute("name")?.to_string(),
            rotation: d
                .attribute("rotation")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
            edge: d.attribute("edgemode").unwrap_or("REPEAT").to_string(),
            center: xy(child(d, "center"), [0.0, 0.0]),
            offset: xy(child(d, "offset"), [0.0, 0.0]),
            scale: xy(child(d, "scale"), [1.0, 1.0]),
        })
    });
    Some(crate::design::Appearance {
        paint,
        shine: num(a, "shine").unwrap_or(0.0).clamp(0.0, 1.0),
        decal,
    })
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name).and_then(|c| c.text()).map(str::trim)
}

/// Parse a number; accepts OpenRocket's `auto 0.05` form. Plain `auto` → None.
fn num(n: Node, name: &str) -> Option<f64> {
    let t = text(n, name)?;
    let t = t.strip_prefix("auto").unwrap_or(t).trim();
    t.parse().ok()
}

fn is_auto(n: Node, name: &str) -> bool {
    text(n, name).is_some_and(|t| t.starts_with("auto"))
}

fn material(n: Option<Node>) -> Option<DesignMaterial> {
    let n = n?;
    Some(DesignMaterial {
        name: n.text().unwrap_or_default().trim().to_string(),
        kind: n.attribute("type").unwrap_or("bulk").to_string(),
        density: n
            .attribute("density")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0),
        shear_modulus: n
            .attribute("shearModulus")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0),
        group: n.attribute("group").map(str::to_string),
    })
}

/// Axial positioning method and offset of a part.
fn axial(n: Node) -> (String, f64) {
    if let Some(a) = child(n, "axialoffset") {
        let m = a.attribute("method").unwrap_or("after").to_lowercase();
        return (
            m,
            a.text().and_then(|t| t.trim().parse().ok()).unwrap_or(0.0),
        );
    }
    if let Some(p) = child(n, "position") {
        let m = p.attribute("type").unwrap_or("after").to_lowercase();
        return (
            m,
            p.text().and_then(|t| t.trim().parse().ok()).unwrap_or(0.0),
        );
    }
    ("after".into(), 0.0)
}

fn part_children<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    child(n, "subcomponents")
        .map(|s| {
            s.children()
                .filter(|c| c.is_element() && PART_KINDS.contains(&c.tag_name().name()))
                .collect()
        })
        .unwrap_or_default()
}

/// Own length of a part (assemblies handled separately).
fn own_length(n: Node) -> f64 {
    let kind = n.tag_name().name();
    match kind {
        "trapezoidfinset" | "ellipticalfinset" => num(n, "rootchord").unwrap_or(0.0),
        "freeformfinset" => fin_points(n)
            .map(|p| FinShape::Freeform { points: p }.root_chord())
            .unwrap_or(0.0),
        "parachute" | "streamer" | "shockcord" | "masscomponent" => {
            num(n, "packedlength").unwrap_or(0.0)
        }
        "railbutton" => 0.0,
        _ => num(n, "length").unwrap_or(0.0),
    }
}

/// Length of an assembly: extent of its children stacked by the after rule.
fn assembly_length(n: Node) -> f64 {
    let mut end: f64 = 0.0;
    let mut prev_end = 0.0;
    for c in part_children(n) {
        let len = if ASSEMBLIES.contains(&c.tag_name().name()) {
            assembly_length(c)
        } else {
            own_length(c)
        };
        let (method, offset) = axial(c);
        let start = match method.as_str() {
            "after" => prev_end,
            "top" | "absolute" => offset,
            _ => continue,
        };
        prev_end = start + len;
        end = end.max(prev_end);
    }
    end
}

/// Front radius of the next outside part with a radius of its own, in this
/// stage or the ones behind it: what an `auto` radius follows when nothing
/// ahead sets it.
fn next_body_radius(c: Node) -> Option<f64> {
    let own = |n: Node| match n.tag_name().name() {
        "bodytube" if !is_auto(n, "radius") => num(n, "radius"),
        "transition" if !is_auto(n, "foreradius") => num(n, "foreradius"),
        _ => None,
    };
    let here = c.next_siblings().skip(1).find_map(own);
    here.or_else(|| {
        let stage = c.ancestors().find(|a| a.tag_name().name() == "stage")?;
        stage
            .next_siblings()
            .skip(1)
            .filter_map(|s| {
                s.children()
                    .find(|n| n.tag_name().name() == "subcomponents")
            })
            .find_map(|s| s.children().find_map(own))
    })
    .filter(|r| *r > 0.0)
}

fn fin_points(n: Node) -> Option<Vec<[f64; 2]>> {
    let pts: Vec<[f64; 2]> = child(n, "finpoints")?
        .children()
        .filter(|p| p.has_tag_name("point"))
        .filter_map(|p| {
            Some([
                p.attribute("x")?.parse().ok()?,
                p.attribute("y")?.parse().ok()?,
            ])
        })
        .collect();
    (pts.len() >= 3).then_some(pts)
}

/// Number of copies: OpenRocket's instance count or motor-cluster layout.
fn instances(n: Node) -> f64 {
    if let Some(cfg) = text(n, "clusterconfiguration") {
        let count = cfg.split('-').next().and_then(|v| v.parse::<f64>().ok());
        return match (cfg, count) {
            ("single", _) => 1.0,
            ("double", _) => 2.0,
            (c, Some(k)) if c.ends_with("star") => k + 1.0,
            (_, Some(k)) => k,
            _ => 1.0,
        };
    }
    num(n, "instancecount").unwrap_or(1.0).max(1.0)
}

/// Shell or tube mass and its centroid, for parts with a material.
/// The shoulders of a nose cone or transition.
fn shoulders(n: Node, kind: &str, g: &Geometry, length: f64) -> Vec<Shoulder> {
    let one = |prefix: &str, ahead: bool| -> Option<Shoulder> {
        let radius = num(n, &format!("{prefix}shoulderradius")).unwrap_or(0.0);
        let len = num(n, &format!("{prefix}shoulderlength")).unwrap_or(0.0);
        if radius <= 0.0 || len <= 0.0 {
            return None;
        }
        Some(Shoulder {
            front: if ahead { -len } else { length },
            length: len,
            radius,
            thickness: num(n, &format!("{prefix}shoulderthickness")).unwrap_or(0.0),
            capped: text(n, &format!("{prefix}shouldercapped")) == Some("true"),
            ahead,
        })
    };
    match (kind, g) {
        ("nosecone", Geometry::NoseCone { flipped, .. }) => {
            one("aft", *flipped).into_iter().collect()
        }
        ("transition", _) => one("fore", true)
            .into_iter()
            .chain(one("aft", false))
            .collect(),
        _ => Vec::new(),
    }
}

fn estimate_mass(
    n: Node,
    kind: &str,
    g: &Geometry,
    mat: Option<&DesignMaterial>,
    length: f64,
) -> (f64, f64) {
    use std::f64::consts::PI;
    let rho = mat.map_or(0.0, |m| m.density);
    let tube = |ro: f64, t: f64, l: f64| PI * (ro * ro - (ro - t).max(0.0).powi(2)) * l;
    let shoulder = |prefix: &str| -> (f64, f64) {
        let (r, l) = (
            num(n, &format!("{prefix}shoulderradius")).unwrap_or(0.0),
            num(n, &format!("{prefix}shoulderlength")).unwrap_or(0.0),
        );
        let t = num(n, &format!("{prefix}shoulderthickness")).unwrap_or(0.0);
        let mut v = if t > 0.0 { tube(r, t, l) } else { 0.0 };
        if text(n, &format!("{prefix}shouldercapped")) == Some("true") {
            // The cap fills the shoulder's bore (OpenRocket's ringVolume).
            v += PI * (r - t).max(0.0).powi(2) * t;
        }
        (v, l)
    };
    match (kind, g) {
        (
            "nosecone",
            Geometry::NoseCone {
                shape,
                shape_parameter,
                aft_radius,
                thickness,
                flipped,
            },
        ) => {
            let (v, c) = shapes::shell_volume(
                |x| shapes::radius(shape, x, *aft_radius, length, *shape_parameter),
                length,
                *thickness,
                400,
            );
            let (vs, ls) = shoulder("aft");
            let m = rho * (v + vs);
            // A flipped nose points aft, with its shoulder ahead of it.
            let (c, xs) = if *flipped {
                (length - c, -0.5 * ls)
            } else {
                (c, length + 0.5 * ls)
            };
            (
                m,
                if m > 0.0 {
                    rho * (v * c + vs * xs) / m
                } else {
                    0.5 * length
                },
            )
        }
        (
            "transition",
            Geometry::Transition {
                shape,
                fore_radius,
                aft_radius,
                thickness,
            },
        ) => {
            let p = num(n, "shapeparameter").unwrap_or(1.0);
            let (v, c) = shapes::shell_volume(
                |x| shapes::transition_radius(shape, x, *fore_radius, *aft_radius, length, p),
                length,
                *thickness,
                400,
            );
            let (vf, lf) = shoulder("fore");
            let (va, la) = shoulder("aft");
            let m = rho * (v + vf + va);
            let mom = rho * (v * c - vf * 0.5 * lf + va * (length + 0.5 * la));
            (m, if m > 0.0 { mom / m } else { 0.5 * length })
        }
        (
            _,
            Geometry::Tube {
                outer_radius,
                thickness,
            },
        ) => (
            rho * tube(*outer_radius, *thickness, length) * instances(n),
            0.5 * length,
        ),
        (
            _,
            Geometry::Ring {
                outer_radius,
                inner_radius,
            },
        ) => (
            rho * PI * (outer_radius.powi(2) - inner_radius.powi(2)) * length * instances(n),
            0.5 * length,
        ),
        (
            _,
            Geometry::FinSet {
                count,
                shape,
                thickness,
                fillet_radius,
                fillet_material,
                ..
            },
        ) => {
            let tab = num(n, "tabheight").unwrap_or(0.0) * num(n, "tablength").unwrap_or(0.0);
            // Rounded and airfoil sections hold less than a flat plate
            // (OpenRocket's relative volumes 0.99 and 0.85; tabs stay flat).
            let relative = match text(n, "crosssection") {
                Some("rounded") => 0.99,
                Some("airfoil") => 0.85,
                _ => 1.0,
            };
            let fin = (shape.area() * relative + tab) * thickness * rho;
            let fillet = fillet_material.as_ref().map_or(0.0, |fm| {
                2.0 * fillet_radius.powi(2) * (1.0 - PI / 4.0) * shape.root_chord() * fm.density
            });
            (*count as f64 * (fin + fillet), shape.centroid_x())
        }
        (
            _,
            Geometry::TubeFinSet {
                count,
                outer_radius,
                thickness,
                ..
            },
        ) => (
            *count as f64 * rho * tube(*outer_radius, *thickness, length),
            0.5 * length,
        ),
        ("railbutton", _) => {
            // Base and flange discs at the outer diameter, joined by a waist at the inner one.
            let ro = 0.5 * num(n, "outerdiameter").unwrap_or(0.0);
            let ri = 0.5 * num(n, "innerdiameter").unwrap_or(0.0);
            let h = num(n, "height").unwrap_or(0.0);
            let (hb, hf) = (
                num(n, "baseheight").unwrap_or(0.0),
                num(n, "flangeheight").unwrap_or(0.0),
            );
            let waist = (h - hb - hf).max(0.0);
            let v = PI * (ro * ro * (hb + hf) + ri * ri * waist);
            (rho * v * instances(n), 0.5 * length)
        }
        ("masscomponent", _) => (num(n, "mass").unwrap_or(0.0), 0.5 * length),
        ("parachute", _) => {
            let d = num(n, "diameter").unwrap_or(0.0);
            let lines = num(n, "linecount").unwrap_or(0.0)
                * num(n, "linelength").unwrap_or(0.0)
                * material(child(n, "linematerial")).map_or(0.0, |m| m.density);
            (PI * d * d / 4.0 * rho + lines, 0.5 * length)
        }
        ("streamer", _) => (
            num(n, "striplength").unwrap_or(0.0) * num(n, "stripwidth").unwrap_or(0.0) * rho,
            0.5 * length,
        ),
        ("shockcord", _) => (num(n, "cordlength").unwrap_or(0.0) * rho, 0.5 * length),
        _ => (0.0, 0.5 * length),
    }
}

struct Builder {
    design: Design,
    /// Rings whose inner radius is `auto`: matched to motor tubes afterwards.
    /// The flag says whether the ring's mass is estimated (not overridden)
    /// and so must be rescaled once the bore is known.
    auto_inner: Vec<(usize, bool)>,
    /// Pod sets and boosters: (index, radius method, offset) for placing
    /// them once their children are known.
    radial: Vec<(usize, String, f64)>,
}

impl Builder {
    /// Add the children of `node` positioned inside a parent spanning
    /// [parent_x, parent_x + parent_len].
    fn add_children(
        &mut self,
        node: Node,
        parent: Option<usize>,
        stage: usize,
        parent_x: f64,
        parent_len: f64,
    ) {
        let mut prev: Option<(f64, f64)> = None; // (relative x, length) of previous sibling
        for c in part_children(node) {
            let kind = c.tag_name().name().to_string();
            let is_assembly = ASSEMBLIES.contains(&kind.as_str());
            let len = if is_assembly {
                assembly_length(c)
            } else {
                own_length(c)
            };
            let (method, offset) = axial(c);
            let rel = match method.as_str() {
                "top" => offset,
                "middle" => offset + (parent_len - len) / 2.0,
                "bottom" => offset + parent_len - len,
                "absolute" => offset - parent_x,
                _ => prev.map_or(0.0, |(x, l)| x + l), // "after", also the default
            };
            prev = Some((rel, len));
            let x = parent_x + rel;
            let id = text(c, "id").unwrap_or_default().to_string();
            let name = text(c, "name").unwrap_or(&kind).to_string();

            if kind == "stage" {
                self.design.stages.push(Stage {
                    id,
                    name,
                    x,
                    length: len,
                    separation: config_event(c, "separation", "separationconfiguration"),
                    mass_override: num(c, "overridemass"),
                    cg_override: num(c, "overridecg"),
                    override_children: text(c, "overridesubcomponentsmass") == Some("true"),
                    parallel_to: None,
                });
                let s = self.design.stages.len() - 1;
                self.add_children(c, None, s, x, len);
                continue;
            }
            // Side boosters are a stage of their own, strapped to this one.
            let stage = if kind == "parallelstage" {
                self.design.stages.push(Stage {
                    id: id.clone(),
                    name: name.clone(),
                    x,
                    length: len,
                    separation: config_event(c, "separation", "separationconfiguration"),
                    mass_override: None,
                    cg_override: None,
                    override_children: false,
                    parallel_to: Some(stage),
                });
                self.design.stages.len() - 1
            } else {
                stage
            };
            let geometry = self.geometry(c, &kind, parent, stage);
            let mat = material(child(c, "material"));
            let (mut mass, mut cg) = estimate_mass(c, &kind, &geometry, mat.as_ref(), len);
            if let Some(m) = num(c, "overridemass") {
                mass = m;
            }
            if let Some(g) = num(c, "overridecg") {
                cg = g;
            }
            let shoulders = shoulders(c, &kind, &geometry, len);
            let overrides_children = num(c, "overridemass").is_some()
                && text(c, "overridesubcomponentsmass") == Some("true");
            self.design.components.push(Component {
                id,
                name,
                kind: kind.clone(),
                parent,
                stage,
                x,
                length: len,
                material: mat,
                geometry,
                mass,
                cg,
                overrides_children,
                instances: num(c, "instancecount").unwrap_or(1.0).max(1.0) as u32,
                instance_separation: num(c, "instanceseparation").unwrap_or(0.0),
                finish: text(c, "finish").map(str::to_string),
                cd_override: num(c, "overridecd"),
                cd_override_children: text(c, "overridesubcomponentscd") == Some("true"),
                deployment: config_event(c, "deploy", "deploymentconfiguration"),
                shoulders,
                radial: None,
                appearance: appearance(c),
            });
            let idx = self.design.components.len() - 1;
            if matches!(kind.as_str(), "podset" | "parallelstage") {
                let ro = child(c, "radiusoffset");
                let method = ro
                    .and_then(|r| r.attribute("method"))
                    .unwrap_or("surface")
                    .to_string();
                let value = ro
                    .and_then(|r| r.text())
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(0.0);
                let angle = num(c, "angleoffset").unwrap_or(0.0);
                self.design.components[idx].radial = Some([value, angle]);
                self.radial.push((idx, method, value));
            }
            if let Some(m) = child(c, "motormount") {
                let mount = motor_mount(m, idx, text(c, "clusterconfiguration"));
                self.design.motor_mounts.push(mount);
            }
            self.add_children(c, Some(idx), stage, x, len);
        }
    }

    /// Distance of each pod set's or booster set's axis from its parent's,
    /// as OpenRocket's RadiusMethod: `relative` is the gap between the
    /// parent tube's surface and the pod's widest part, `surface` touches
    /// them, `free` is measured from the parent's axis.
    fn resolve_radial(&mut self) {
        let outer = |g: &Geometry| match g {
            Geometry::Tube { outer_radius, .. } => Some(*outer_radius),
            Geometry::NoseCone { aft_radius, .. } => Some(*aft_radius),
            Geometry::Transition {
                fore_radius,
                aft_radius,
                ..
            } => Some(fore_radius.max(*aft_radius)),
            _ => None,
        };
        for (idx, method, value) in std::mem::take(&mut self.radial) {
            let comps = &self.design.components;
            let parent_r = comps[idx]
                .parent
                .and_then(|p| match &comps[p].geometry {
                    Geometry::Tube { outer_radius, .. } if comps[p].kind == "bodytube" => {
                        Some(*outer_radius)
                    }
                    _ => None,
                })
                .unwrap_or(0.0);
            let bound = comps
                .iter()
                .filter(|c| {
                    c.parent == Some(idx)
                        && matches!(c.kind.as_str(), "bodytube" | "nosecone" | "transition")
                })
                .filter_map(|c| outer(&c.geometry))
                .fold(0.0, f64::max);
            let r = match method.as_str() {
                "coaxial" => 0.0,
                "free" => value,
                "relative" => value + parent_r + bound,
                _ => parent_r + bound,
            };
            let a = self.design.components[idx].radial.map_or(0.0, |x| x[1]);
            self.design.components[idx].radial = Some([r, a]);
        }
    }

    /// Inner radius of a parent tube, for rings with `auto` outer radius.
    fn parent_inner_radius(&self, parent: Option<usize>) -> Option<f64> {
        match &self.design.components.get(parent?)?.geometry {
            Geometry::Tube {
                outer_radius,
                thickness,
            } => Some(outer_radius - thickness),
            Geometry::NoseCone {
                aft_radius,
                thickness,
                ..
            } => Some(aft_radius - thickness),
            Geometry::Transition {
                fore_radius,
                aft_radius,
                thickness,
                ..
            } => Some(fore_radius.min(*aft_radius) - thickness),
            _ => None,
        }
    }

    /// Aft radius of the last external part in this stage (for `auto` body radii).
    fn previous_body_radius(&self, stage: usize) -> Option<f64> {
        self.design
            .components
            .iter()
            .rev()
            .filter(|c| c.stage == stage || stage > 0)
            .find_map(|c| match &c.geometry {
                Geometry::NoseCone { aft_radius, .. } => Some(*aft_radius),
                Geometry::Transition { aft_radius, .. } => Some(*aft_radius),
                Geometry::Tube { outer_radius, .. } if c.kind == "bodytube" => Some(*outer_radius),
                _ => None,
            })
    }

    /// OpenRocket sizes an `auto` ring bore to the largest inner tube under
    /// the same parent that overlaps it axially.
    fn resolve_auto_inner(&mut self) {
        for &(i, rescale) in &self.auto_inner {
            let ring = &self.design.components[i];
            let (x0, x1, parent) = (ring.x, ring.x + ring.length, ring.parent);
            let bore = self
                .design
                .components
                .iter()
                .filter(|c| {
                    c.kind == "innertube" && c.parent == parent && c.x < x1 && c.x + c.length > x0
                })
                .filter_map(|c| match c.geometry {
                    Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                    _ => None,
                })
                .fold(None, |m: Option<f64>, r| Some(m.map_or(r, |m| m.max(r))));
            let name = ring.name.clone();
            match (bore, &mut self.design.components[i].geometry) {
                (
                    Some(r),
                    Geometry::Ring {
                        inner_radius,
                        outer_radius,
                    },
                ) => {
                    *inner_radius = r;
                    let fraction = if *outer_radius > 0.0 {
                        (1.0 - (r / *outer_radius).powi(2)).max(0.0)
                    } else {
                        0.0
                    };
                    if rescale {
                        self.design.components[i].mass *= fraction;
                    }
                }
                _ => self.design.warnings.push(format!(
                    "'{name}': auto inner radius has no matching inner tube; treated as solid"
                )),
            }
        }
    }

    fn geometry(&mut self, c: Node, kind: &str, parent: Option<usize>, stage: usize) -> Geometry {
        let name = text(c, "name").unwrap_or(kind).to_string();
        let filled = text(c, "thickness") == Some("filled");
        let thickness = num(c, "thickness").unwrap_or(0.0);
        let auto_radius = |tag: &str, fallback: Option<f64>, warnings: &mut Vec<String>| -> f64 {
            // An `auto` size follows the neighbouring part; the number saved
            // with it can be stale (OpenRocket 23.09 saves its default).
            if is_auto(c, tag) {
                if let Some(r) = fallback.filter(|r| *r > 0.0) {
                    return r;
                }
            }
            match num(c, tag) {
                Some(v) => v,
                None => {
                    if !is_auto(c, tag) && text(c, tag).is_some() {
                        warnings.push(format!("'{name}': unreadable <{tag}>"));
                    }
                    fallback.unwrap_or_else(|| {
                        warnings.push(format!(
                            "'{name}': <{tag}> is auto and could not be resolved; using 0"
                        ));
                        0.0
                    })
                }
            }
        };
        let prev_r = self.previous_body_radius(stage);
        let parent_inner = self.parent_inner_radius(parent);
        let parent_outer = parent.and_then(|p| match &self.design.components[p].geometry {
            Geometry::Tube { outer_radius, .. } => Some(*outer_radius),
            _ => None,
        });
        let w = &mut self.design.warnings;
        match kind {
            // A `filled` nose or transition is solid: its wall is as thick as its radius.
            "nosecone" => {
                let aft_radius = auto_radius("aftradius", next_body_radius(c).or(prev_r), w);
                Geometry::NoseCone {
                    shape: text(c, "shape").unwrap_or("ogive").into(),
                    shape_parameter: num(c, "shapeparameter").unwrap_or(1.0),
                    aft_radius,
                    thickness: if filled { aft_radius } else { thickness },
                    flipped: text(c, "isflipped") == Some("true"),
                }
            }
            "transition" => {
                let fore_radius = auto_radius("foreradius", prev_r, w);
                let aft_radius = auto_radius("aftradius", next_body_radius(c).or(prev_r), w);
                Geometry::Transition {
                    shape: text(c, "shape").unwrap_or("conical").into(),
                    fore_radius,
                    aft_radius,
                    thickness: if filled {
                        fore_radius.max(aft_radius)
                    } else {
                        thickness
                    },
                }
            }
            "bodytube" => Geometry::Tube {
                outer_radius: auto_radius("radius", prev_r.or_else(|| next_body_radius(c)), w),
                thickness,
            },
            "launchlug" => Geometry::Tube {
                outer_radius: auto_radius("radius", None, w),
                thickness,
            },
            "innertube" | "tubecoupler" => Geometry::Tube {
                outer_radius: auto_radius("outerradius", parent_inner, w),
                thickness,
            },
            "centeringring" | "bulkhead" | "engineblock" => {
                let outer = auto_radius("outerradius", parent_inner, w);
                let inner = if kind == "bulkhead" {
                    0.0
                } else if kind == "engineblock" {
                    (outer - thickness).max(0.0)
                } else {
                    num(c, "innerradius").unwrap_or(0.0)
                };
                if kind != "bulkhead"
                    && is_auto(c, "innerradius")
                    && num(c, "innerradius").is_none()
                {
                    self.auto_inner.push((
                        self.design.components.len(),
                        num(c, "overridemass").is_none(),
                    ));
                }
                Geometry::Ring {
                    outer_radius: outer,
                    inner_radius: inner,
                }
            }
            "trapezoidfinset" | "ellipticalfinset" | "freeformfinset" => {
                let shape = match kind {
                    "trapezoidfinset" => FinShape::Trapezoid {
                        root_chord: num(c, "rootchord").unwrap_or(0.0),
                        tip_chord: num(c, "tipchord").unwrap_or(0.0),
                        sweep: num(c, "sweeplength").unwrap_or(0.0),
                        height: num(c, "height").unwrap_or(0.0),
                    },
                    "ellipticalfinset" => FinShape::Elliptical {
                        root_chord: num(c, "rootchord").unwrap_or(0.0),
                        height: num(c, "height").unwrap_or(0.0),
                    },
                    _ => FinShape::Freeform {
                        points: fin_points(c).unwrap_or_default(),
                    },
                };
                Geometry::FinSet {
                    count: num(c, "fincount")
                        .or_else(|| num(c, "instancecount"))
                        .unwrap_or(1.0) as u32,
                    shape,
                    thickness,
                    cant: num(c, "cant").unwrap_or(0.0).to_radians(),
                    cross_section: text(c, "crosssection").unwrap_or("square").into(),
                    roll: num(c, "angleoffset")
                        .or_else(|| num(c, "rotation"))
                        .unwrap_or(0.0)
                        .to_radians(),
                    fillet_radius: num(c, "filletradius").unwrap_or(0.0),
                    fillet_material: material(child(c, "filletmaterial")),
                    tab: fin_tab(c),
                }
            }
            "tubefinset" => {
                let count = num(c, "fincount")
                    .or_else(|| num(c, "instancecount"))
                    .unwrap_or(1.0)
                    .max(1.0) as u32;
                let touching = parent_outer
                    .or(prev_r)
                    .map(|r| crate::design::touching_tube_radius(r, count));
                Geometry::TubeFinSet {
                    count,
                    outer_radius: auto_radius("radius", touching, w),
                    thickness,
                    roll: num(c, "angleoffset")
                        .or_else(|| num(c, "rotation"))
                        .unwrap_or(0.0)
                        .to_radians(),
                }
            }
            // OpenRocket's default parachute Cd when it is left on auto.
            "parachute" => Geometry::Recovery {
                cd: num(c, "cd").or(Some(0.8)),
                area: std::f64::consts::PI * num(c, "diameter").unwrap_or(0.0).powi(2) / 4.0,
                lines: Some(ShroudLines {
                    count: num(c, "linecount").unwrap_or(0.0).max(0.0) as u32,
                    length: num(c, "linelength").unwrap_or(0.0),
                    material: material(child(c, "linematerial")),
                }),
            },
            "streamer" => {
                let length = num(c, "striplength").unwrap_or(0.0);
                // OpenRocket's automatic streamer CD from the strip's surface
                // density (kg/m²) and length, capped at 0.4.
                let auto = material(child(c, "material")).and_then(|m| {
                    (length > 0.0).then(|| {
                        (0.034 * ((m.density + 0.025) / 0.105) * (length + 1.0) / length).min(0.4)
                    })
                });
                Geometry::Recovery {
                    cd: num(c, "cd").or(auto),
                    area: length * num(c, "stripwidth").unwrap_or(0.0),
                    lines: None,
                }
            }
            "shockcord" => Geometry::ShockCord {
                length: num(c, "cordlength").unwrap_or(0.0),
            },
            "railbutton" => {
                let h = num(c, "height").unwrap_or(0.0);
                Geometry::RailButton {
                    outer_diameter: num(c, "outerdiameter").unwrap_or(0.0),
                    inner_diameter: num(c, "innerdiameter").unwrap_or(0.0),
                    height: h,
                    inner_height: (h
                        - num(c, "baseheight").unwrap_or(0.0)
                        - num(c, "flangeheight").unwrap_or(0.0))
                    .max(0.0),
                }
            }
            _ => Geometry::Other,
        }
    }
}

/// `<landingdispersion runs seed><uncertainty parameter distribution spread/>`.
fn parse_dispersion(n: Node) -> Option<crate::montecarlo::Settings> {
    use crate::montecarlo::{Distribution, Parameter, Settings};
    let runs = n.attribute("runs")?.trim().parse().ok()?;
    let seed: i64 = n.attribute("seed")?.trim().parse().ok()?;
    let uncertainties = n
        .children()
        .filter(|e| e.has_tag_name("uncertainty"))
        .filter_map(|e| {
            let p = Parameter::from_xml_name(e.attribute("parameter")?)?;
            let d = Distribution::from_xml_name(e.attribute("distribution")?)?;
            let s: f64 = e.attribute("spread")?.trim().parse().ok()?;
            let ok =
                s.is_finite() && s >= 0.0 && (d != Distribution::LogNormal || p.is_multiplier());
            ok.then_some((p, d, s))
        })
        .collect();
    Some(Settings {
        runs,
        seed: seed as u64,
        uncertainties,
    })
}

/// A fin set's tab, as (height, length, front from the root leading edge).
fn fin_tab(c: Node) -> Option<[f64; 3]> {
    let h = num(c, "tabheight").unwrap_or(0.0);
    let l = num(c, "tablength").unwrap_or(0.0);
    if h <= 0.0 || l <= 0.0 {
        return None;
    }
    let root = num(c, "rootchord").unwrap_or_else(|| num(c, "length").unwrap_or(l));
    // The last <tabposition> wins (newer files write two, old then new style).
    let pos = c.children().rfind(|e| e.has_tag_name("tabposition"));
    let off = pos
        .and_then(|e| e.text())
        .and_then(|t| t.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    let front = match pos.and_then(|e| e.attribute("relativeto")) {
        Some("front") | Some("top") => off,
        Some("end") | Some("bottom") => root - l + off,
        _ => (root - l) / 2.0 + off,
    };
    Some([h, l, front])
}

fn parse_simulation(n: Node) -> Simulation {
    let mut sim = Simulation {
        name: text(n, "name").unwrap_or("Simulation").to_string(),
        motor_config: child(n, "conditions")
            .and_then(|c| text(c, "configid"))
            .map(str::to_string),
        ..Default::default()
    };
    if let Some(c) = child(n, "conditions") {
        for e in c.children().filter(|e| e.is_element()) {
            let key = e.tag_name().name().to_string();
            if key == "wind" && e.attribute("model") == Some("multilevel") {
                sim.wind_msl = e
                    .attribute("altituderef")
                    .is_some_and(|r| r.eq_ignore_ascii_case("msl"));
                let at =
                    |l: Node, k: &str| l.attribute(k).and_then(|v| v.trim().parse::<f64>().ok());
                sim.wind_levels = e
                    .children()
                    .filter(|l| l.has_tag_name("windlevel"))
                    .filter_map(|l| {
                        Some([at(l, "altitude")?, at(l, "speed")?, at(l, "direction")?])
                    })
                    .collect();
                sim.wind_levels.sort_by(|a, b| a[0].total_cmp(&b[0]));
                sim.condition_text.insert(key, "multilevel".into());
                continue;
            }
            if key == "wind" && e.attribute("model") == Some("average") {
                // OpenRocket 24+: <wind model="average"><speed>…<direction>…
                for f in e.children().filter(|f| f.is_element()) {
                    if let Some(v) = f.text().and_then(|t| t.trim().parse::<f64>().ok()) {
                        let k = match f.tag_name().name() {
                            "speed" => "windaverage",
                            "direction" => "winddirection",
                            "standarddeviation" => "windstddev",
                            other => other,
                        };
                        sim.conditions.entry(k.to_string()).or_insert(v);
                    }
                }
                sim.condition_text.insert(key, "average".into());
                continue;
            }
            if let Some(m) = e.attribute("model") {
                // e.g. <atmosphere model="extendedisa"><basetemperature>…
                sim.condition_text.insert(key, m.to_string());
                for f in e.children().filter(|f| f.is_element()) {
                    if let Some(v) = f.text().and_then(|t| t.trim().parse::<f64>().ok()) {
                        sim.conditions.insert(f.tag_name().name().to_string(), v);
                    }
                }
                continue;
            }
            match e.text().map(str::trim) {
                Some(t) => match t.parse::<f64>() {
                    Ok(v) => {
                        sim.conditions.insert(key, v);
                    }
                    Err(_) => {
                        sim.condition_text.insert(key, t.to_string());
                    }
                },
                None => {
                    if let Some(m) = e.attribute("model") {
                        sim.condition_text.insert(key, m.to_string());
                    }
                }
            }
        }
    }
    sim.extensions = n
        .children()
        .filter(|e| e.has_tag_name("extension"))
        .filter_map(|e| {
            Some(crate::design::Extension {
                id: e.attribute("extensionid")?.to_string(),
                entries: e
                    .children()
                    .filter(|c| c.has_tag_name("entry"))
                    .filter_map(|c| {
                        Some((
                            c.attribute("key")?.to_string(),
                            c.text().unwrap_or("").to_string(),
                        ))
                    })
                    .collect(),
            })
        })
        .collect();
    sim.dispersion = child(n, "landingdispersion").and_then(parse_dispersion);
    let Some(fd) = child(n, "flightdata") else {
        return sim;
    };
    for a in fd.attributes() {
        if let Ok(v) = a.value().parse::<f64>() {
            sim.summary.insert(a.name().to_string(), v);
        }
    }
    for b in fd.children().filter(|c| c.has_tag_name("databranch")) {
        let types: Vec<String> = b
            .attribute("types")
            .unwrap_or_default()
            .split(',')
            // OpenRocket 23.09 and older store English display names
            // ("Total velocity"); newer files store keys ("velocity_total").
            .map(|s| {
                let s = s.trim();
                if s.chars().any(|c| c.is_uppercase() || c == ' ') {
                    crate::flightcsv::key_for(s)
                } else {
                    s.to_string()
                }
            })
            .collect();
        let mut branch = FlightBranch {
            name: b.attribute("name").unwrap_or_default().to_string(),
            ..Default::default()
        };
        for t in &types {
            branch.columns.insert(t.clone(), Vec::new());
        }
        for c in b.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "event" => branch.events.push(FlightEvent {
                    time: c
                        .attribute("time")
                        .and_then(|t| t.parse().ok())
                        .unwrap_or(f64::NAN),
                    kind: c.attribute("type").unwrap_or_default().to_string(),
                    source: c.attribute("source").map(str::to_string),
                }),
                "datapoint" => {
                    let vals: Vec<f64> = c
                        .text()
                        .unwrap_or_default()
                        .split(',')
                        .map(|v| v.trim().parse().unwrap_or(f64::NAN))
                        .collect();
                    for (t, v) in types
                        .iter()
                        .zip(vals.iter().chain(std::iter::repeat(&f64::NAN)))
                    {
                        branch.columns.get_mut(t).expect("inserted above").push(*v);
                    }
                }
                _ => {}
            }
        }
        branch.fill_cna();
        sim.branches.push(branch);
    }
    sim
}

/// Parse the XML text of an OpenRocket document.
pub fn parse_xml(xml: &str) -> Result<Design, OrkError> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    if !root.has_tag_name("openrocket") {
        return Err(OrkError::NotOpenRocket(root.tag_name().name().to_string()));
    }
    let rocket =
        child(root, "rocket").ok_or_else(|| OrkError::Format("missing <rocket>".into()))?;
    let mut b = Builder {
        design: Design {
            name: text(rocket, "name").unwrap_or("Rocket").to_string(),
            designer: text(rocket, "designer").map(str::to_string),
            ..Default::default()
        },
        auto_inner: Vec::new(),
        radial: Vec::new(),
    };
    for mc in rocket
        .children()
        .filter(|c| c.has_tag_name("motorconfiguration"))
    {
        if let Some(id) = mc.attribute("configid") {
            b.design.configs.push(id.to_string());
            if mc.attribute("default") == Some("true") {
                b.design.default_config = Some(id.to_string());
            }
        }
    }
    b.add_children(rocket, None, 0, 0.0, assembly_length(rocket));
    b.resolve_auto_inner();
    b.resolve_radial();
    if b.design.stages.is_empty() {
        return Err(OrkError::Format("design has no stages".into()));
    }
    if let Some(sims) = child(root, "simulations") {
        b.design.simulations = sims
            .children()
            .filter(|c| c.has_tag_name("simulation"))
            .map(parse_simulation)
            .collect();
    }
    Ok(b.design)
}

#[cfg(test)]
mod tests {

    #[test]
    fn landing_dispersion_settings() {
        use crate::montecarlo::{Distribution, Parameter};
        let xml = r#"<landingdispersion runs="250" seed="42">
            <uncertainty parameter="wind_speed" distribution="normal" spread="1.5"/>
            <uncertainty parameter="thrust" distribution="log_normal" spread="0.04"/>
            <uncertainty parameter="cg_axial" distribution="log_normal" spread="0.01"/>
            <uncertainty parameter="bogus" distribution="normal" spread="1"/>
        </landingdispersion>"#;
        let doc = roxmltree::Document::parse(xml).unwrap();
        let s = parse_dispersion(doc.root_element()).unwrap();
        assert_eq!((s.runs, s.seed), (250, 42));
        assert_eq!(
            s.uncertainties,
            vec![
                (Parameter::WindSpeed, Distribution::Normal, 1.5),
                (Parameter::Thrust, Distribution::LogNormal, 0.04),
            ]
        );
    }
    use super::*;

    const MINIMAL: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<openrocket version="1.11" creator="test"><rocket><name>Mini</name><subcomponents>
 <stage><name>S</name><id>s</id><subcomponents>
  <nosecone><name>Nose</name><id>n</id><material type="bulk" density="1000" shearModulus="0" group="Plastics">PLA</material>
   <length>0.2</length><thickness>0.002</thickness><shape>ogive</shape><aftradius>0.03</aftradius></nosecone>
  <bodytube><name>Body</name><id>b</id><length>0.5</length><thickness>0.001</thickness><radius>auto</radius><subcomponents>
   <trapezoidfinset><name>Fins</name><id>f</id><fincount>3</fincount><axialoffset method="bottom">0.0</axialoffset>
    <material type="bulk" density="1800" shearModulus="3e9">G10</material><thickness>0.003</thickness>
    <rootchord>0.1</rootchord><tipchord>0.05</tipchord><sweeplength>0.04</sweeplength><height>0.08</height></trapezoidfinset>
   <centeringring><name>Ring</name><id>r</id><axialoffset method="middle">0.0</axialoffset><length>0.005</length><outerradius>auto</outerradius><innerradius>0.01</innerradius></centeringring>
  </subcomponents></bodytube>
 </subcomponents></stage></subcomponents></rocket></openrocket>"#;

    #[test]
    fn positions_and_auto_radii() {
        let d = parse_xml(MINIMAL).unwrap();
        let by = |n: &str| d.components.iter().find(|c| c.name == n).unwrap();
        assert_eq!(by("Body").x, 0.2);
        assert!((by("Fins").x - 0.6).abs() < 1e-12); // bottom-aligned: 0.2 + 0.5 - 0.1
        assert!((by("Ring").x - (0.2 + 0.2475)).abs() < 1e-12); // centred
        assert_eq!(
            by("Body").geometry,
            Geometry::Tube {
                outer_radius: 0.03,
                thickness: 0.001
            }
        );
        match by("Ring").geometry {
            Geometry::Ring {
                outer_radius,
                inner_radius,
            } => {
                assert!((outer_radius - 0.029).abs() < 1e-12);
                assert_eq!(inner_radius, 0.01);
            }
            ref g => panic!("unexpected {g:?}"),
        }
        assert!((d.length() - 0.7).abs() < 1e-12);
    }
}
