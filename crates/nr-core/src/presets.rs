//! Parts catalogue: manufacturers' body tubes, couplers, nose cones,
//! transitions, rings, launch lugs, parachutes and streamers, from
//! OpenRocket's component presets (`.orc` files, GPL v3; see
//! `data/presets/README.md`). Values are converted to SI.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// One catalogue part.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Preset {
    /// OpenRocket design-file element it becomes (`bodytube`, `nosecone`, ...).
    pub kind: String,
    pub manufacturer: String,
    pub part_number: String,
    pub description: String,
    /// Material name, its density (kg/m³, kg/m² or kg/m by type) and type
    /// (`bulk`, `surface`, `line`).
    pub material: Option<(String, Option<f64>, String)>,
    /// Sizes and masses in SI by lower-case `.orc` tag name
    /// (`outsidediameter`, `length`, `mass`, `linecount`, ...).
    pub values: BTreeMap<String, f64>,
    /// Nose and transition profile, lower case (`ogive`, `conical`, ...).
    pub shape: Option<String>,
    /// A solid nose cone or transition.
    pub filled: bool,
}

const FILES: &[(&str, &str)] = &[
    ("Estes", include_str!("../data/presets/Estes-legacy.orc")),
    (
        "Front Range",
        include_str!("../data/presets/Front_Range_Rocket_Recovery.orc"),
    ),
    (
        "Fruity Chutes",
        include_str!("../data/presets/Fruity_Chutes_Enhanced.orc"),
    ),
    (
        "LOC",
        include_str!("../data/presets/LocPrecision-legacy.orc"),
    ),
    ("Quest", include_str!("../data/presets/Quest-legacy.orc")),
    ("Rocketman", include_str!("../data/presets/Rocketman.orc")),
    (
        "Spherachutes",
        include_str!("../data/presets/Spherachutes_Parachutes.orc"),
    ),
    (
        "b2",
        include_str!("../data/presets/b2_Rocketry_Parachutes.orc"),
    ),
    (
        "Blue Tube",
        include_str!("../data/presets/bluetube-legacy.orc"),
    ),
    ("BMS", include_str!("../data/presets/bms-legacy.orc")),
    (
        "FlisKits",
        include_str!("../data/presets/fliskits-legacy.orc"),
    ),
    (
        "Giant Leap",
        include_str!("../data/presets/giantleaprocketry-legacy.orc"),
    ),
    (
        "Public Missiles",
        include_str!("../data/presets/publicmissiles-legacy.orc"),
    ),
    ("Semroc", include_str!("../data/presets/semroc-legacy.orc")),
];

/// Every catalogue part, parsed once.
pub fn catalogue() -> &'static [Preset] {
    static ALL: OnceLock<Vec<Preset>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .flat_map(|(_, text)| parse(text).unwrap_or_default())
            .collect()
    })
}

fn kind_of(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "BodyTube" => "bodytube",
        "TubeCoupler" => "tubecoupler",
        "NoseCone" => "nosecone",
        "Transition" => "transition",
        "CenteringRing" => "centeringring",
        "BulkHead" => "bulkhead",
        "EngineBlock" => "engineblock",
        "LaunchLug" => "launchlug",
        "Parachute" => "parachute",
        "Streamer" => "streamer",
        _ => return None,
    })
}

/// `[material:[material:Polystyrene PS]]` → `Polystyrene PS`.
fn material_name(s: &str) -> String {
    let mut t = s.trim();
    while let Some(r) = t.strip_prefix("[material:") {
        t = r.strip_suffix(']').unwrap_or(r);
    }
    t.trim().to_string()
}

fn to_si(value: f64, unit: Option<&str>) -> f64 {
    match unit {
        Some("in") => value * 0.0254,
        Some("g") => value * 1e-3,
        Some("oz") => value * 0.028_349_523_125,
        Some("lb") => value * 0.453_592_37,
        Some("mm") => value * 1e-3,
        Some("cm") => value * 1e-2,
        _ => value,
    }
}

/// Parses one `.orc` file.
pub fn parse(text: &str) -> Result<Vec<Preset>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let mut densities: BTreeMap<String, (f64, String)> = BTreeMap::new();
    for m in root.descendants().filter(|n| {
        n.has_tag_name("Material") && n.parent().is_some_and(|p| p.has_tag_name("Materials"))
    }) {
        let get = |t: &str| {
            m.children()
                .find(|c| c.has_tag_name(t))
                .and_then(|c| c.text())
                .map(str::trim)
        };
        if let (Some(name), Some(d)) = (
            get("Name"),
            get("Density").and_then(|d| d.parse::<f64>().ok()),
        ) {
            let kind = get("Type").unwrap_or("BULK").to_ascii_lowercase();
            densities.insert(material_name(name), (d, kind));
        }
    }
    let Some(components) = root.children().find(|c| c.has_tag_name("Components")) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for c in components.children().filter(|c| c.is_element()) {
        let Some(kind) = kind_of(c.tag_name().name()) else {
            continue;
        };
        let text = |t: &str| {
            c.children()
                .find(|x| x.has_tag_name(t))
                .and_then(|x| x.text())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let mut values = BTreeMap::new();
        for e in c.children().filter(|e| e.is_element()) {
            let tag = e.tag_name().name();
            if matches!(
                tag,
                "Material"
                    | "LineMaterial"
                    | "Shape"
                    | "Filled"
                    | "Finish"
                    | "Manufacturer"
                    | "PartNumber"
                    | "Description"
            ) {
                continue;
            }
            if let Some(v) = e.text().and_then(|t| t.trim().parse::<f64>().ok()) {
                if v.is_finite() {
                    values.insert(tag.to_ascii_lowercase(), to_si(v, e.attribute("Unit")));
                }
            }
        }
        let material = c
            .children()
            .find(|x| x.has_tag_name("Material"))
            .and_then(|m| {
                let name = material_name(m.text()?);
                if name.is_empty() {
                    return None;
                }
                let ty = m.attribute("Type").unwrap_or("BULK").to_ascii_lowercase();
                let density = densities.get(&name).map(|d| d.0);
                Some((name, density, ty))
            });
        out.push(Preset {
            kind: kind.to_string(),
            manufacturer: text("Manufacturer").unwrap_or_default(),
            part_number: text("PartNumber").unwrap_or_default(),
            description: text("Description").unwrap_or_default(),
            material,
            values,
            shape: text("Shape").map(|s| s.to_ascii_lowercase()),
            filled: text("Filled").is_some_and(|f| f.eq_ignore_ascii_case("true")),
        });
    }
    Ok(out)
}

impl Preset {
    pub fn get(&self, key: &str) -> Option<f64> {
        self.values.get(key).copied()
    }

    /// The diameter that matters for fitting: outside for airframe parts,
    /// the outside of rings and couplers (to fit inside a tube), the
    /// canopy for parachutes.
    pub fn diameter(&self) -> Option<f64> {
        match self.kind.as_str() {
            "transition" => self.get("aftoutsidediameter"),
            "parachute" => self.get("diameter"),
            "streamer" => self.get("width"),
            _ => self.get("outsidediameter"),
        }
    }

    /// Kinds of design part this preset can be applied to.
    pub fn fits_kind(&self, part_kind: &str) -> bool {
        self.kind == part_kind || (self.kind == "bodytube" && part_kind == "innertube")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_reads_every_file_in_si() {
        for (name, text) in FILES {
            let p = parse(text).unwrap();
            assert!(!p.is_empty(), "{name} has no parts");
        }
        let all = catalogue();
        assert!(all.len() > 1500, "{} parts", all.len());
        // Estes BNC-20AM: 0.736 in balsa nose, given in metres in the file.
        let n = all.iter().find(|p| p.part_number == "BNC-20AM").unwrap();
        assert_eq!(n.kind, "nosecone");
        assert_eq!(n.shape.as_deref(), Some("parabolic"));
        assert!(n.filled);
        assert!((n.get("outsidediameter").unwrap() - 0.0186944).abs() < 1e-9);
        assert_eq!(n.material.as_ref().unwrap().0, "Balsa");
        // Fruity Chutes CFC-012-N: 12 in canopy, given in inches.
        let c = all.iter().find(|p| p.part_number == "CFC-012-N").unwrap();
        assert!((c.get("diameter").unwrap() - 0.3048).abs() < 1e-9);
        assert_eq!(c.get("linecount"), Some(8.0));
        // Material references are unwrapped and get their density.
        let t = all
            .iter()
            .find(|p| p.part_number == "AR-3.00-2.14")
            .unwrap();
        let m = t.material.as_ref().unwrap();
        assert_eq!(m.0, "Polystyrene PS");
        assert!(m.1.is_some());
    }
}
