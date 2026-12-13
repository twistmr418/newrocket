//! Materials database: temperature-dependent properties with a source for
//! every value.
//!
//! Files live in `materials/library/*.toml`; the format is documented in
//! `materials/README.md`. All values are SI. A property is never
//! extrapolated: asking for a value outside its stated range is an error,
//! so a safety check cannot silently use room-temperature strength on a hot
//! part.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Default validity range for a property given as a single room-temperature
/// value: −40 °C to +40 °C.
pub const DEFAULT_VALID_RANGE: [f64; 2] = [233.15, 313.15];

/// Known property names and the SI unit each must be written in.
pub const PROPERTY_UNITS: &[(&str, &str)] = &[
    ("density", "kg/m^3"),
    ("specific_heat", "J/(kg*K)"),
    ("conductivity", "W/(m*K)"),
    ("emissivity", "1"),
    ("youngs_modulus", "Pa"),
    ("shear_modulus", "Pa"),
    ("poisson_ratio", "1"),
    ("tensile_strength", "Pa"),
    ("yield_strength", "Pa"),
    ("compressive_strength", "Pa"),
    ("flexural_strength", "Pa"),
    ("flexural_modulus", "Pa"),
    ("shear_strength", "Pa"),
    ("elongation", "1"),
    ("thermal_expansion", "1/K"),
    // Lines and webbing: minimum breaking load of one strand, N.
    ("breaking_load", "N"),
];

/// Known temperature limits (all in K).
pub const LIMIT_NAMES: &[&str] = &[
    "glass_transition",
    "glass_transition_onset",
    "glass_transition_wet",
    "heat_deflection",
    "max_service",
    "melting",
    "char_onset",
];

#[derive(Debug, Error)]
pub enum MaterialError {
    #[error("{file}: {source}")]
    Parse {
        file: String,
        source: toml::de::Error,
    },
    #[error("{file}: {source}")]
    Io {
        file: String,
        source: std::io::Error,
    },
    #[error("{material}: {message}")]
    Invalid { material: String, message: String },
    #[error("{material}.{property}: no data at {temperature:.1} K (valid {min:.1}..{max:.1} K)")]
    OutOfRange {
        material: String,
        property: String,
        temperature: f64,
        min: f64,
        max: f64,
    },
    #[error("{material}: no property '{property}'")]
    Missing { material: String, property: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub title: String,
    pub url: Option<String>,
    pub accessed: Option<String>,
}

/// Statistical basis of a strength value.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Basis {
    #[default]
    Typical,
    Minimum,
    ABasis,
    BBasis,
    Derived,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Property {
    pub unit: String,
    /// Single value, valid over `valid_range`.
    pub value: Option<f64>,
    /// [temperature K, value] points, strictly increasing in temperature.
    pub curve: Option<Vec<[f64; 2]>>,
    /// Range for a single `value`; defaults to −40..+40 °C.
    pub valid_range: Option<[f64; 2]>,
    #[serde(default)]
    pub basis: Basis,
    pub source: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    /// Temperature, K.
    pub value: f64,
    pub source: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub description: Option<String>,
    pub sources: BTreeMap<String, Source>,
    #[serde(default)]
    pub properties: BTreeMap<String, Property>,
    #[serde(default)]
    pub limits: BTreeMap<String, Limit>,
}

impl Material {
    /// Parse and validate one material from TOML text.
    pub fn from_toml(text: &str, file: &str) -> Result<Self, MaterialError> {
        let m: Material = toml::from_str(text).map_err(|e| MaterialError::Parse {
            file: file.into(),
            source: e,
        })?;
        m.validate()?;
        Ok(m)
    }

    fn invalid(&self, message: String) -> MaterialError {
        MaterialError::Invalid {
            material: self.id.clone(),
            message,
        }
    }

    /// Check units, sources, curve ordering and limit names.
    pub fn validate(&self) -> Result<(), MaterialError> {
        for (name, p) in &self.properties {
            let expected = PROPERTY_UNITS
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, u)| *u)
                .ok_or_else(|| self.invalid(format!("unknown property '{name}'")))?;
            if p.unit != expected {
                return Err(self.invalid(format!("{name}: unit '{}' must be '{expected}'", p.unit)));
            }
            if !self.sources.contains_key(&p.source) {
                return Err(self.invalid(format!("{name}: unknown source '{}'", p.source)));
            }
            match (&p.value, &p.curve) {
                (Some(v), None) => {
                    if !v.is_finite() {
                        return Err(self.invalid(format!("{name}: value is not finite")));
                    }
                }
                (None, Some(c)) => {
                    if c.len() < 2 {
                        return Err(self.invalid(format!("{name}: curve needs at least 2 points")));
                    }
                    if c.windows(2).any(|w| w[1][0] <= w[0][0]) {
                        return Err(
                            self.invalid(format!("{name}: curve temperatures must increase"))
                        );
                    }
                    if p.valid_range.is_some() {
                        return Err(self.invalid(format!(
                            "{name}: valid_range applies only to a single value"
                        )));
                    }
                }
                _ => {
                    return Err(self.invalid(format!("{name}: give exactly one of value or curve")))
                }
            }
        }
        for (name, l) in &self.limits {
            if !LIMIT_NAMES.contains(&name.as_str()) {
                return Err(self.invalid(format!("unknown limit '{name}'")));
            }
            if !self.sources.contains_key(&l.source) {
                return Err(self.invalid(format!("limit {name}: unknown source '{}'", l.source)));
            }
            if !l.value.is_finite() || l.value <= 0.0 {
                return Err(self.invalid(format!("limit {name}: temperature must be in kelvin")));
            }
        }
        Ok(())
    }

    /// Property value at a temperature (K). Linear between curve points; never
    /// extrapolates.
    pub fn property_at(&self, property: &str, temperature: f64) -> Result<f64, MaterialError> {
        let p = self
            .properties
            .get(property)
            .ok_or_else(|| MaterialError::Missing {
                material: self.id.clone(),
                property: property.into(),
            })?;
        let out_of_range = |min: f64, max: f64| MaterialError::OutOfRange {
            material: self.id.clone(),
            property: property.into(),
            temperature,
            min,
            max,
        };
        if let Some(v) = p.value {
            let [lo, hi] = p.valid_range.unwrap_or(DEFAULT_VALID_RANGE);
            return if (lo..=hi).contains(&temperature) {
                Ok(v)
            } else {
                Err(out_of_range(lo, hi))
            };
        }
        let c = p.curve.as_ref().expect("validated");
        let (lo, hi) = (c[0][0], c[c.len() - 1][0]);
        if !(lo..=hi).contains(&temperature) {
            return Err(out_of_range(lo, hi));
        }
        let i = c
            .windows(2)
            .position(|w| temperature <= w[1][0])
            .expect("in range");
        let ([t0, v0], [t1, v1]) = (c[i], c[i + 1]);
        Ok(v0 + (v1 - v0) * (temperature - t0) / (t1 - t0))
    }

    /// A temperature limit in K, if known.
    pub fn limit(&self, name: &str) -> Option<f64> {
        self.limits.get(name).map(|l| l.value)
    }
}

/// All materials loaded from a directory of TOML files, keyed by id.
#[derive(Debug, Default)]
pub struct Library {
    pub materials: BTreeMap<String, Material>,
}

impl Library {
    pub fn load_dir(dir: &Path) -> Result<Self, MaterialError> {
        let mut lib = Library::default();
        let io = |e| MaterialError::Io {
            file: dir.display().to_string(),
            source: e,
        };
        let mut paths: Vec<_> = std::fs::read_dir(dir)
            .map_err(io)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        paths.sort();
        for path in paths {
            let file = path.display().to_string();
            let text = std::fs::read_to_string(&path).map_err(|e| MaterialError::Io {
                file: file.clone(),
                source: e,
            })?;
            let m = Material::from_toml(&text, &file)?;
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if stem != m.id {
                return Err(MaterialError::Invalid {
                    material: m.id,
                    message: format!("file name must be '<id>.toml', got {file}"),
                });
            }
            lib.materials.insert(m.id.clone(), m);
        }
        Ok(lib)
    }

    pub fn get(&self, id: &str) -> Option<&Material> {
        self.materials.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
id = "test"
name = "Test"
category = "metal"
[sources.s]
title = "made up"
[properties.youngs_modulus]
unit = "Pa"
curve = [[293.15, 70e9], [473.15, 60e9]]
source = "s"
[properties.density]
unit = "kg/m^3"
value = 2700.0
source = "s"
"#;

    #[test]
    fn interpolates_and_refuses_to_extrapolate() {
        let m = Material::from_toml(SAMPLE, "t").unwrap();
        assert!((m.property_at("youngs_modulus", 383.15).unwrap() - 65e9).abs() < 1.0);
        assert!(m.property_at("youngs_modulus", 500.0).is_err());
        assert!(m.property_at("density", 293.15).is_ok());
        assert!(m.property_at("density", 400.0).is_err());
    }

    #[test]
    fn rejects_wrong_unit() {
        let bad = SAMPLE.replace("unit = \"Pa\"", "unit = \"psi\"");
        assert!(Material::from_toml(&bad, "t").is_err());
    }
}

/// Name rules mapping design-file material names to library ids.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Aliases {
    #[serde(default)]
    pub alias: Vec<Alias>,
    /// Per-part assignments (part name, library id) that win over the rules,
    /// set by the user for one run.
    #[serde(skip)]
    pub parts: Vec<(String, String)>,
    /// Library ids, for names that carry one in brackets (see
    /// [`Aliases::know_library`]).
    #[serde(skip)]
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alias {
    pub pattern: String,
    pub material: String,
}

impl Aliases {
    pub fn load(path: &Path) -> Result<Self, MaterialError> {
        let file = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|e| MaterialError::Io {
            file: file.clone(),
            source: e,
        })?;
        toml::from_str(&text).map_err(|e| MaterialError::Parse { file, source: e })
    }

    /// Let material names that end in a library id in brackets, such as
    /// "Aluminium 6061-T6 [al-6061-t6]" (how the app writes library
    /// materials into a design), resolve to that id.
    pub fn know_library(&mut self, lib: &Library) {
        self.ids = lib.materials.keys().cloned().collect();
    }

    /// Library id for a material name: a known library id in brackets at the
    /// end of the name, else the first rule whose pattern occurs in the
    /// lower-cased name as a whole word (not inside a longer word, so "pla"
    /// does not match "plastic").
    pub fn resolve(&self, name: &str) -> Option<&str> {
        let trimmed = name.trim();
        if let Some(tag) = trimmed
            .strip_suffix(']')
            .and_then(|s| s.rsplit_once('['))
            .map(|(_, id)| id.trim())
        {
            if let Some(id) = self.ids.iter().find(|i| i.as_str() == tag) {
                return Some(id);
            }
        }
        let lower = name.to_lowercase();
        self.alias
            .iter()
            .find(|a| contains_word(&lower, &a.pattern.to_lowercase()))
            .map(|a| a.material.as_str())
    }
}

impl Aliases {
    /// Library id for a part: a per-part assignment by name first, then the
    /// rules on its material name.
    pub fn resolve_part(&self, part_name: &str, material_name: Option<&str>) -> Option<&str> {
        self.parts
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(part_name.trim()))
            .map(|(_, id)| id.as_str())
            .or_else(|| material_name.and_then(|n| self.resolve(n)))
    }
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    haystack.match_indices(needle).any(|(i, _)| {
        let before = haystack[..i].chars().next_back();
        let after = haystack[i + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod alias_tests {
    use super::*;

    #[test]
    fn bracketed_library_id_wins_over_rules() {
        let mut a = Aliases {
            alias: vec![Alias {
                pattern: "aluminium".into(),
                material: "something-else".into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            a.resolve("Aluminium 6061-T6 [al-6061-t6]"),
            Some("something-else")
        );
        a.ids = vec!["al-6061-t6".into()];
        assert_eq!(
            a.resolve("Aluminium 6061-T6 [al-6061-t6]"),
            Some("al-6061-t6")
        );
        assert_eq!(a.resolve("Aluminium [unknown-id]"), Some("something-else"));
    }

    #[test]
    fn whole_word_matching() {
        let a = Aliases {
            alias: vec![
                Alias {
                    pattern: "pla".into(),
                    material: "generic-pla".into(),
                },
                Alias {
                    pattern: "paper".into(),
                    material: "generic-paper".into(),
                },
            ],
            parts: vec![("Fins".into(), "g10-fr4".into())],
            ids: Vec::new(),
        };
        assert_eq!(a.resolve_part("fins", Some("Plywood")), Some("g10-fr4"));
        assert_eq!(a.resolve_part("Tube", Some("Paper")), Some("generic-paper"));
        assert_eq!(a.resolve("PLA - 100% infill"), Some("generic-pla"));
        assert_eq!(a.resolve("Plastic"), None);
        assert_eq!(a.resolve("Paper, kraft glassine"), Some("generic-paper"));
    }
}
