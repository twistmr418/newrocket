//! RockSim `.rkt` designs: read into OpenRocket's file format (so every
//! editor and check works on them unchanged) and write a design back out
//! as `.rkt`.
//!
//! The reading follows OpenRocket's own RockSim importer
//! (`info.openrocket.core.file.rocksim.importt`, GPLv3): RockSim lengths
//! are millimetres, masses grams, angles radians; parts are placed from
//! the front of their parent (`LocationMode` 0), from the nose tip (1) or
//! from the back of their parent (2). Nose cones, body tubes and
//! transitions follow each other along the airframe, as in OpenRocket.

use crate::design::{Design, Geometry};
use roxmltree::Node;
use std::collections::HashMap;
use std::fmt::Write as _;

const MM: f64 = 1000.0;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn text<'a>(n: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    n.children()
        .find(|c| c.has_tag_name(tag))
        .and_then(|c| c.text())
        .map(str::trim)
}

fn num(n: Node, tag: &str) -> Option<f64> {
    text(n, tag)
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

/// A part's RockSim `<Color>` (`rgb(r,g,b)` or a colour name) as an
/// OpenRocket `<appearance>`, or nothing.
fn paint(n: Node) -> String {
    let Some(c) = text(n, "Color") else {
        return String::new();
    };
    let c = c.to_ascii_lowercase();
    let rgb: Option<[u8; 3]> =
        if let Some(inner) = c.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
            let v: Vec<u8> = inner
                .split(',')
                .filter_map(|x| x.trim().parse::<f64>().ok())
                .map(|x| x.clamp(0.0, 255.0) as u8)
                .collect();
            (v.len() == 3).then(|| [v[0], v[1], v[2]])
        } else {
            match c.as_str() {
                "black" => Some([0, 0, 0]),
                "white" => Some([255, 255, 255]),
                "red" => Some([255, 0, 0]),
                "green" => Some([0, 128, 0]),
                "blue" => Some([0, 0, 255]),
                "yellow" => Some([255, 255, 0]),
                "orange" => Some([255, 165, 0]),
                "purple" => Some([128, 0, 128]),
                "gray" | "grey" => Some([128, 128, 128]),
                "silver" => Some([192, 192, 192]),
                "brown" => Some([139, 69, 19]),
                _ => None,
            }
        };
    rgb.map_or(String::new(), |[r, g, b]| {
        format!("<appearance><paint red=\"{r}\" green=\"{g}\" blue=\"{b}\" alpha=\"255\"/><shine>0.3</shine></appearance>")
    })
}

fn get(n: Node, tag: &str, default: f64) -> f64 {
    num(n, tag).unwrap_or(default)
}

fn int(n: Node, tag: &str, default: i64) -> i64 {
    num(n, tag).map_or(default, |v| v as i64)
}

/// RockSim nose and transition shape code → OpenRocket shape and the
/// shape parameter it implies.
fn shape(code: i64) -> (&'static str, Option<f64>) {
    match code {
        0 => ("conical", None),
        1 => ("ogive", None),
        2 => ("power", Some(0.5)),
        3 => ("ellipsoid", None),
        4 => ("power", None),
        5 => ("parabolic", None),
        6 => ("haack", None),
        7 => ("ogive", Some(1.0)),
        _ => ("conical", None),
    }
}

fn finish(n: Node) -> &'static str {
    match int(n, "FinishCode", 2) {
        0 => "polished",
        1 => "smooth",
        3 => "unfinished",
        _ => "normal",
    }
}

struct Ctx {
    out: String,
    /// RockSim serial number → our component id.
    serial: HashMap<String, String>,
    /// Motor mounts: component id → (motor diameter, m).
    mounts: HashMap<String, f64>,
    warnings: Vec<String>,
}

impl Ctx {
    fn id(&mut self, n: Node) -> String {
        let id = crate::orkbuild::new_id();
        if let Some(s) = text(n, "SerialNo") {
            self.serial.insert(s.to_string(), id.clone());
        }
        id
    }

    fn head(&mut self, n: Node, id: &str, default_name: &str) {
        let name = text(n, "Name")
            .filter(|s| !s.is_empty())
            .unwrap_or(default_name);
        let _ = write!(
            self.out,
            "<name>{}</name><id>{id}</id>{}",
            escape(name),
            paint(n)
        );
        if text(n, "UseKnownCG") == Some("1") {
            let _ = write!(
                self.out,
                "<overridemass>{}</overridemass><overridesubcomponentsmass>false</overridesubcomponentsmass><overridecg>{}</overridecg><overridesubcomponentscg>false</overridesubcomponentscg>",
                get(n, "KnownMass", 0.0).max(0.0) / MM,
                get(n, "KnownCG", 0.0).max(0.0) / MM
            );
        }
    }

    /// `<material>` from RockSim's material name, density and type.
    fn material(&mut self, n: Node, tag: &str, kind: &str, density: f64) {
        let name = text(n, "Material")
            .filter(|s| !s.is_empty())
            .unwrap_or("Custom");
        let _ = write!(
            self.out,
            "<{tag} type=\"{kind}\" density=\"{density}\">{}</{tag}>",
            escape(name)
        );
    }

    fn bulk(&mut self, n: Node) {
        // RockSim densities by type: bulk kg/m³, surface ×10 (g/cm²
        // tenths), line as is; parts other than recovery are bulk.
        let raw = get(n, "Density", 0.0).max(0.0);
        let d = match int(n, "DensityType", 0) {
            1 => raw * 10.0,
            _ => raw,
        };
        self.material(n, "material", "bulk", d);
    }

    fn position(&mut self, n: Node) {
        let x = get(n, "Xb", 0.0) / MM;
        let (method, v) = match int(n, "LocationMode", 0) {
            1 => ("absolute", x),
            2 => ("bottom", -x),
            _ => ("top", x),
        };
        let _ = write!(
            self.out,
            "<axialoffset method=\"{method}\">{v}</axialoffset><position type=\"{method}\">{v}</position>"
        );
    }
}

/// Read a RockSim document as OpenRocket XML, with any warnings.
pub fn to_ork_xml(rkt: &str) -> Result<(String, Vec<String>), String> {
    let doc = roxmltree::Document::parse(rkt).map_err(|e| format!("not a RockSim file: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("RockSimDocument") {
        return Err("not a RockSim file (no RockSimDocument)".into());
    }
    let design = root
        .descendants()
        .find(|n| n.has_tag_name("RocketDesign"))
        .ok_or("the RockSim file has no rocket design")?;
    let mut c = Ctx {
        out: String::new(),
        serial: HashMap::new(),
        mounts: HashMap::new(),
        warnings: Vec::new(),
    };
    if let Some(v) = num(root, "FileVersion").or_else(|| {
        root.children()
            .find(|n| n.has_tag_name("FileVersion"))
            .and_then(|n| n.text()?.trim().parse().ok())
    }) {
        if v > 4.0 {
            c.warnings.push(format!(
                "RockSim file version {v} is newer than version 4; some data may not be read"
            ));
        }
    }
    let name = text(design, "Name").unwrap_or("RockSim design").to_string();
    let count = int(design, "StageCount", 1).clamp(1, 3);
    let stage_tags: &[&str] = match count {
        1 => &["Stage3Parts"],
        2 => &["Stage3Parts", "Stage2Parts"],
        _ => &["Stage3Parts", "Stage2Parts", "Stage1Parts"],
    };
    // Stage mass overrides (RockSim's "use known mass" for whole stages).
    let known = int(design, "UseKnownMass", 0) != 0;
    let masses = [
        get(design, "Stage3Mass", 0.0) / MM,
        get(design, "Stage2Mass", 0.0) / MM,
        get(design, "Stage1Mass", 0.0) / MM,
    ];
    let mut stages = String::new();
    for (i, tag) in stage_tags.iter().enumerate() {
        let Some(parts) = design.children().find(|n| n.has_tag_name(*tag)) else {
            continue;
        };
        let sid = crate::orkbuild::new_id();
        let sname = match (count, i) {
            (1, _) | (_, 0) => "Sustainer".to_string(),
            (_, 1) if count == 2 => "Booster".into(),
            (_, 1) => "Booster 1".into(),
            _ => "Booster 2".into(),
        };
        c.out.clear();
        let _ = write!(c.out, "<stage><name>{sname}</name><id>{sid}</id>");
        if known && masses[i] > 0.0 {
            let _ = write!(
                c.out,
                "<overridemass>{}</overridemass><overridesubcomponentsmass>true</overridesubcomponentsmass>",
                masses[i]
            );
        }
        c.out.push_str("<subcomponents>");
        for p in parts.children().filter(Node::is_element) {
            airframe(&mut c, p);
        }
        c.out.push_str("</subcomponents></stage>");
        stages.push_str(&c.out);
    }
    // Flight configurations from RockSim's simulations.
    let (configs, motors, events, sims) = simulations(&mut c, root);
    for (mount, list) in &motors {
        // Motors go inside the mount's <motormount> (written empty).
        let marker = format!("<!--mount:{mount}-->");
        stages = stages.replace(&marker, list);
    }
    // Clear markers of mounts with no motor.
    while let Some(a) = stages.find("<!--mount:") {
        let b = a + stages[a..].find("-->").unwrap_or(0) + 3;
        stages.replace_range(a..b, "");
    }
    for (device, list) in &events {
        let marker = format!("<!--deploy:{device}-->");
        stages = stages.replace(&marker, list);
    }
    while let Some(a) = stages.find("<!--deploy:") {
        let b = a + stages[a..].find("-->").unwrap_or(0) + 3;
        stages.replace_range(a..b, "");
    }
    let configs = if configs.is_empty() {
        format!(
            "<motorconfiguration configid=\"{}\" default=\"true\"><stage number=\"0\" active=\"true\"/></motorconfiguration>",
            crate::orkbuild::new_id()
        )
    } else {
        configs
    };
    let xml = format!(
        "<?xml version='1.0' encoding='utf-8'?>\n<openrocket version=\"1.9\" creator=\"RocketCooker (from RockSim)\"><rocket><name>{}</name><id>{}</id><axialoffset method=\"absolute\">0.0</axialoffset><position type=\"absolute\">0.0</position>{configs}<referencetype>maximum</referencetype><subcomponents>{stages}</subcomponents></rocket>{}</openrocket>\n",
        escape(&name),
        crate::orkbuild::new_id(),
        if sims.is_empty() {
            String::new()
        } else {
            format!("<simulations>{sims}</simulations>")
        }
    );
    Ok((xml, c.warnings))
}

/// A part of the airframe (nose cone, body tube, transition, or a
/// subassembly of them) in a stage or pod.
fn airframe(c: &mut Ctx, n: Node) {
    match n.tag_name().name() {
        "NoseCone" => nose_or_transition(c, n, true),
        "Transition" => nose_or_transition(c, n, false),
        "BodyTube" => body_tube(c, n),
        "SubAssembly" => {
            for p in n
                .children()
                .filter(|x| x.has_tag_name("AttachedParts"))
                .flat_map(|a| a.children())
                .filter(Node::is_element)
            {
                airframe(c, p);
            }
        }
        _ => {}
    }
}

fn attached(c: &mut Ctx, n: Node, parent: Parent) {
    let Some(a) = n.children().find(|x| x.has_tag_name("AttachedParts")) else {
        return;
    };
    let mut inner = String::new();
    std::mem::swap(&mut inner, &mut c.out);
    for p in a.children().filter(Node::is_element) {
        part(c, p, parent);
    }
    std::mem::swap(&mut inner, &mut c.out);
    if !inner.is_empty() {
        let _ = write!(c.out, "<subcomponents>{inner}</subcomponents>");
    }
}

fn nose_or_transition(c: &mut Ctx, n: Node, nose: bool) {
    let id = c.id(n);
    let tag = if nose { "nosecone" } else { "transition" };
    let _ = write!(c.out, "<{tag}>");
    c.head(n, &id, if nose { "Nose cone" } else { "Transition" });
    let _ = write!(c.out, "<finish>{}</finish>", finish(n));
    c.bulk(n);
    let filled = int(n, "ConstructionType", 1) == 0;
    let wall = get(n, "WallThickness", 0.0).max(0.0) / MM;
    let (sh, implied) = shape(int(n, "ShapeCode", 0));
    let len = get(n, "Len", 0.0).max(0.0) / MM;
    let _ = write!(
        c.out,
        "<length>{len}</length><thickness>{}</thickness><shape>{sh}</shape>",
        if filled {
            "filled".to_string()
        } else {
            wall.to_string()
        }
    );
    let param = implied.or_else(|| {
        matches!(sh, "power" | "haack" | "parabolic")
            .then(|| num(n, "ShapeParameter"))
            .flatten()
    });
    if let Some(p) = param {
        let _ = write!(c.out, "<shapeparameter>{p}</shapeparameter>");
    }
    if int(n, "ShapeCode", 0) == 7 {
        c.warnings.push(format!(
            "'{}' is a secant ogive in RockSim; read as a tangent ogive",
            text(n, "Name").unwrap_or("Nose cone")
        ));
    }
    let shoulder = |c: &mut Ctx, end: &str, r: f64, l: f64| {
        let t = if filled { r } else { wall };
        let _ = write!(
            c.out,
            "<{end}shoulderradius>{r}</{end}shoulderradius><{end}shoulderlength>{l}</{end}shoulderlength><{end}shoulderthickness>{t}</{end}shoulderthickness><{end}shouldercapped>{}</{end}shouldercapped>",
            l > 0.0
        );
    };
    let aft;
    if nose {
        aft = get(n, "BaseDia", 0.0).max(0.0) / (2.0 * MM);
        let _ = write!(c.out, "<aftradius>{aft}</aftradius>");
        // With a base extension, the shoulder moves to the extension.
        let ext = get(n, "BaseExtensionLen", 0.0) > 0.0;
        shoulder(
            c,
            "aft",
            get(n, "ShoulderOD", 0.0).max(0.0) / (2.0 * MM),
            if ext {
                0.0
            } else {
                get(n, "ShoulderLen", 0.0).max(0.0) / MM
            },
        );
        c.out.push_str("<isflipped>false</isflipped>");
    } else {
        aft = get(n, "RearDia", 0.0).max(0.0) / (2.0 * MM);
        let _ = write!(
            c.out,
            "<foreradius>{}</foreradius><aftradius>{aft}</aftradius>",
            get(n, "FrontDia", 0.0).max(0.0) / (2.0 * MM)
        );
        shoulder(
            c,
            "fore",
            get(n, "FrontShoulderDia", 0.0).max(0.0) / (2.0 * MM),
            get(n, "FrontShoulderLen", 0.0).max(0.0) / MM,
        );
        shoulder(
            c,
            "aft",
            get(n, "RearShoulderDia", 0.0).max(0.0) / (2.0 * MM),
            get(n, "RearShoulderLen", 0.0).max(0.0) / MM,
        );
    }
    let inner = if filled { 0.0 } else { (aft - wall).max(0.0) };
    attached(
        c,
        n,
        Parent {
            kind: if nose { "nosecone" } else { "transition" },
            outer: aft,
            inner,
        },
    );
    let _ = write!(c.out, "</{tag}>");
    // A nose cone's base extension is a short tube of its base diameter.
    let ext = get(n, "BaseExtensionLen", 0.0).max(0.0) / MM;
    if nose && ext > 0.0 {
        let eid = crate::orkbuild::new_id();
        let name = format!("{} base extension", text(n, "Name").unwrap_or("Nose cone"));
        let _ = write!(
            c.out,
            "<transition><name>{}</name><id>{eid}</id>",
            escape(&name)
        );
        if text(n, "UseKnownCG") == Some("1") {
            // The nose's known mass already counts it.
            c.out.push_str("<overridemass>0.0</overridemass><overridesubcomponentsmass>false</overridesubcomponentsmass>");
        }
        let _ = write!(c.out, "<finish>{}</finish>", finish(n));
        c.bulk(n);
        let _ = write!(
            c.out,
            "<length>{ext}</length><thickness>{}</thickness><shape>conical</shape><foreradius>{aft}</foreradius><aftradius>{aft}</aftradius>",
            if filled { "filled".to_string() } else { wall.to_string() }
        );
        let sr = get(n, "ShoulderOD", 0.0).max(0.0) / (2.0 * MM);
        shoulder(c, "aft", sr, get(n, "ShoulderLen", 0.0).max(0.0) / MM);
        c.out.push_str("</transition>");
    }
}

fn body_tube(c: &mut Ctx, n: Node) {
    let id = c.id(n);
    c.out.push_str("<bodytube>");
    c.head(n, &id, "Body tube");
    let _ = write!(c.out, "<finish>{}</finish>", finish(n));
    c.bulk(n);
    let r = get(n, "OD", 0.0) / (2.0 * MM);
    let ri = get(n, "ID", 0.0) / (2.0 * MM);
    let _ = write!(
        c.out,
        "<length>{}</length><thickness>{}</thickness><radius>{r}</radius>",
        get(n, "Len", 0.0) / MM,
        (r - ri).max(0.0)
    );
    mount(c, n, &id, ri);
    attached(
        c,
        n,
        Parent {
            kind: "bodytube",
            outer: r,
            inner: ri,
        },
    );
    c.out.push_str("</bodytube>");
}

fn mount(c: &mut Ctx, n: Node, id: &str, inner: f64) {
    if text(n, "IsMotorMount") == Some("1") {
        let dia = num(n, "MotorDia").map_or(2.0 * inner, |d| d / MM);
        c.mounts.insert(id.to_string(), dia);
        let _ = write!(
            c.out,
            "<motormount><ignitionevent>automatic</ignitionevent><ignitiondelay>0.0</ignitiondelay><overhang>{}</overhang><!--mount:{id}--></motormount>",
            get(n, "EngineOverhang", 0.0) / MM
        );
    }
}

/// The part attached parts go in, and what it accepts (OpenRocket's
/// `isCompatible`): body tubes take everything but airframe parts, inner
/// tubes and couplers only internal parts, nose cones and transitions
/// internal parts and freeform fins, pods only airframe parts.
#[derive(Clone, Copy)]
struct Parent {
    kind: &'static str,
    outer: f64,
    inner: f64,
}

fn accepts(parent: &str, part: &str) -> bool {
    let internal = matches!(
        part,
        "BodyTube" | "Ring" | "MassObject" | "Parachute" | "Streamer" | "RingTail"
    );
    match parent {
        "pod" => matches!(part, "BodyTube" | "NoseCone" | "Transition"),
        "bodytube" => {
            internal
                || matches!(
                    part,
                    "FinSet" | "CustomFinSet" | "LaunchLug" | "TubeFinSet" | "ExternalPod"
                )
        }
        "nosecone" | "transition" => internal || matches!(part, "FinSet" | "CustomFinSet"),
        _ => internal,
    }
}

/// An attached part: rings, fins, inner tubes, recovery, mass objects.
fn part(c: &mut Ctx, n: Node, parent: Parent) {
    let tag = n.tag_name().name();
    if tag == "SubAssembly" {
        for p in n
            .children()
            .filter(|x| x.has_tag_name("AttachedParts"))
            .flat_map(|a| a.children())
            .filter(Node::is_element)
        {
            if parent.kind != "pod"
                && matches!(p.tag_name().name(), "BodyTube" | "NoseCone" | "Transition")
            {
                c.warnings.push(format!(
                    "'{}' in a subassembly of a {} can't go there; left out",
                    text(p, "Name").unwrap_or("part"),
                    parent.kind
                ));
                continue;
            }
            part(c, p, parent);
        }
        return;
    }
    // Airframe parts in a subassembly join the airframe; only a pod takes
    // them as attached parts (an inner tube is a plain BodyTube there).
    if !accepts(parent.kind, tag) {
        c.warnings.push(format!(
            "'{}' ({tag}) can't go in a {}; left out",
            text(n, "Name").unwrap_or(tag),
            parent.kind
        ));
        return;
    }
    let parent_inner = parent.inner;
    match tag {
        "BodyTube" if parent.kind == "pod" => body_tube(c, n),
        "NoseCone" => nose_or_transition(c, n, true),
        "Transition" => nose_or_transition(c, n, false),
        "BodyTube" => {
            let id = c.id(n);
            c.out.push_str("<innertube>");
            c.head(n, &id, "Inner tube");
            c.position(n);
            c.bulk(n);
            let r = get(n, "OD", 0.0) / (2.0 * MM);
            let ri = get(n, "ID", 0.0) / (2.0 * MM);
            let _ = write!(
                c.out,
                "<length>{}</length><radialposition>{}</radialposition><radialdirection>{}</radialdirection><outerradius>{r}</outerradius><thickness>{}</thickness><clusterconfiguration>single</clusterconfiguration><clusterscale>1.0</clusterscale><clusterrotation>0.0</clusterrotation>",
                get(n, "Len", 0.0) / MM,
                get(n, "RadialLoc", 0.0) / MM,
                get(n, "RadialAngle", 0.0).to_degrees(),
                (r - ri).max(0.0)
            );
            mount(c, n, &id, ri);
            attached(
                c,
                n,
                Parent {
                    kind: "innertube",
                    outer: r,
                    inner: ri,
                },
            );
            c.out.push_str("</innertube>");
        }
        "Ring" => {
            let id = c.id(n);
            let (tag, default) = match int(n, "UsageCode", 0) {
                1 => ("bulkhead", "Bulkhead"),
                2 => ("engineblock", "Engine block"),
                4 => ("tubecoupler", "Tube coupler"),
                _ => ("centeringring", "Centering ring"),
            };
            let _ = write!(c.out, "<{tag}>");
            c.head(n, &id, default);
            if matches!(tag, "bulkhead" | "centeringring") {
                c.out.push_str(
                    "<instancecount>1</instancecount><instanceseparation>0.0</instanceseparation>",
                );
            }
            c.position(n);
            c.bulk(n);
            let r = get(n, "OD", 0.0) / (2.0 * MM);
            let ri = get(n, "ID", 0.0) / (2.0 * MM);
            let _ = write!(
                c.out,
                "<length>{}</length><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><outerradius>{r}</outerradius>",
                get(n, "Len", 0.0) / MM
            );
            match tag {
                "centeringring" => {
                    let _ = write!(c.out, "<innerradius>{ri}</innerradius>");
                }
                "bulkhead" => {}
                _ => {
                    let _ = write!(c.out, "<thickness>{}</thickness>", (r - ri).max(0.0));
                }
            }
            let _ = write!(c.out, "</{tag}>");
        }
        "FinSet" | "CustomFinSet" => fins(c, n, parent),
        "TubeFinSet" => {
            let id = c.id(n);
            c.out.push_str("<tubefinset>");
            c.head(n, &id, "Tube fins");
            let count = int(n, "TubeCount", 3).max(1);
            let _ = write!(
                c.out,
                "<instancecount>{count}</instancecount><fincount>{count}</fincount><radiusoffset method=\"coaxial\">0.0</radiusoffset><angleoffset method=\"fixed\">{}</angleoffset><rotation>{}</rotation>",
                get(n, "RadialAngle", 0.0).to_degrees(),
                get(n, "RadialAngle", 0.0).to_degrees()
            );
            c.position(n);
            let _ = write!(c.out, "<finish>{}</finish>", finish(n));
            c.bulk(n);
            let r = get(n, "OD", 0.0) / (2.0 * MM);
            let ri = get(n, "ID", 0.0) / (2.0 * MM);
            let _ = write!(
                c.out,
                "<radius>{r}</radius><length>{}</length><thickness>{}</thickness></tubefinset>",
                get(n, "Len", 0.0) / MM,
                (r - ri).max(0.0)
            );
        }
        "LaunchLug" => {
            let id = c.id(n);
            c.out.push_str("<launchlug>");
            c.head(n, &id, "Launch lug");
            let _ = write!(
                c.out,
                "<instancecount>1</instancecount><instanceseparation>0.0</instanceseparation><angleoffset method=\"relative\">{}</angleoffset>",
                get(n, "RadialAngle", 0.0).to_degrees()
            );
            c.position(n);
            let _ = write!(c.out, "<finish>{}</finish>", finish(n));
            c.bulk(n);
            let r = get(n, "OD", 0.0) / (2.0 * MM);
            let ri = get(n, "ID", 0.0) / (2.0 * MM);
            let _ = write!(
                c.out,
                "<radius>{r}</radius><length>{}</length><thickness>{}</thickness></launchlug>",
                get(n, "Len", 0.0) / MM,
                (r - ri).max(0.0)
            );
        }
        "Parachute" | "Streamer" => recovery(c, n, parent),
        "MassObject" => {
            let id = c.id(n);
            let len = get(n, "Len", 0.0).max(0.0) / MM;
            let cord = int(n, "TypeCode", 0) == 1;
            if cord {
                c.out.push_str("<shockcord>");
                c.head(n, &id, "Shock cord");
                c.position(n);
                let raw = get(n, "Density", 0.0).max(0.0);
                let _ = write!(
                    c.out,
                    "<packedlength>{}</packedlength><packedradius>{parent_inner}</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><cordlength>{len}</cordlength>",
                    len / 100.0
                );
                c.material(n, "material", "line", raw);
                c.out.push_str("</shockcord>");
            } else {
                c.out.push_str("<masscomponent>");
                c.head(n, &id, "Mass");
                c.position(n);
                let _ = write!(
                    c.out,
                    "<packedlength>{len}</packedlength><packedradius>0.0125</packedradius><radialposition>{}</radialposition><radialdirection>{}</radialdirection><mass>{}</mass><masscomponenttype>masscomponent</masscomponenttype></masscomponent>",
                    get(n, "RadialLoc", 0.0) / MM,
                    get(n, "RadialAngle", 0.0).to_degrees(),
                    get(n, "KnownMass", 0.0).max(0.0) / MM
                );
            }
        }
        "ExternalPod" => {
            let id = c.id(n);
            let tag = if int(n, "Detachable", 0) == 1 || int(n, "Removed", 0) == 1 {
                "parallelstage"
            } else {
                "podset"
            };
            let _ = write!(c.out, "<{tag}>");
            c.head(n, &id, "Pod");
            let _ = write!(
                c.out,
                "<instancecount>1</instancecount><radiusoffset method=\"free\">{}</radiusoffset><angleoffset method=\"relative\">{}</angleoffset>",
                get(n, "RadialLoc", 0.0) / MM,
                get(n, "RadialAngle", 0.0).to_degrees()
            );
            c.position(n);
            if tag == "parallelstage" {
                c.out.push_str("<separationevent>ejection</separationevent><separationdelay>0.0</separationdelay>");
            }
            attached(
                c,
                n,
                Parent {
                    kind: "pod",
                    outer: 0.0,
                    inner: 0.0,
                },
            );
            let _ = write!(c.out, "</{tag}>");
        }
        "RingTail" => {
            // Read as its mass, as OpenRocket does.
            let id = c.id(n);
            c.out.push_str("<masscomponent>");
            c.head(n, &id, "Ring tail");
            if text(n, "UseKnownCG") != Some("1") {
                let _ = write!(
                    c.out,
                    "<overridecg>{}</overridecg><overridesubcomponentscg>false</overridesubcomponentscg>",
                    get(n, "CalcCG", 0.0) / MM
                );
            }
            c.position(n);
            let _ = write!(
                c.out,
                "<packedlength>{}</packedlength><packedradius>0.0125</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><mass>{}</mass><masscomponenttype>masscomponent</masscomponenttype></masscomponent>",
                get(n, "Len", 0.0).max(0.0) / MM,
                get(n, "CalcMass", 0.0).max(0.0) / MM
            );
            c.warnings.push(format!(
                "ring tail '{}' was read as a mass component; its drag and lift are not modelled",
                text(n, "Name").unwrap_or("Ring tail")
            ));
        }
        other => c.warnings.push(format!("RockSim part {other} is not read")),
    }
}

fn fins(c: &mut Ctx, n: Node, parent: Parent) {
    let on_body = parent.kind == "bodytube";
    let mut code = int(n, "ShapeCode", 0);
    if !on_body && code == 1 {
        c.warnings.push(format!(
            "'{}': elliptical fins can't go on a nose cone or transition; left out",
            text(n, "Name").unwrap_or("Fins")
        ));
        return;
    }
    let id = c.id(n);
    // On a nose cone or transition only freeform fins fit: a trapezoid
    // becomes the same outline.
    let trapezoid_points = (!on_body && code == 0).then(|| {
        let (root, tip, sweep, span) = (
            get(n, "RootChord", 0.0) / MM,
            get(n, "TipChord", 0.0) / MM,
            get(n, "SweepDistance", 0.0) / MM,
            get(n, "SemiSpan", 0.0) / MM,
        );
        vec![(0.0, 0.0), (sweep, span), (sweep + tip, span), (root, 0.0)]
    });
    if trapezoid_points.is_some() {
        code = 2;
    }
    let tag = match code {
        1 => "ellipticalfinset",
        2 => "freeformfinset",
        _ => "trapezoidfinset",
    };
    let _ = write!(c.out, "<{tag}>");
    let name = text(n, "Name").filter(|s| !s.is_empty()).unwrap_or("Fins");
    let _ = write!(
        c.out,
        "<name>{}</name><id>{id}</id>{}",
        escape(name),
        paint(n)
    );
    let cross = match int(n, "TipShapeCode", 0) {
        1 => "rounded",
        2 => "airfoil",
        _ => "square",
    };
    // Known mass, or RockSim's own mass for airfoiled fins (OpenRocket's
    // airfoil volume differs from RockSim's).
    let (m, cg) = if text(n, "UseKnownCG") == Some("1") {
        (Some(get(n, "KnownMass", 0.0)), get(n, "KnownCG", 0.0))
    } else if cross == "airfoil" {
        (Some(get(n, "CalcMass", 0.0)), get(n, "CalcCG", 0.0))
    } else {
        (None, 0.0)
    };
    if let Some(m) = m {
        let _ = write!(
            c.out,
            "<overridemass>{}</overridemass><overridesubcomponentsmass>false</overridesubcomponentsmass><overridecg>{}</overridecg><overridesubcomponentscg>false</overridesubcomponentscg>",
            m.max(0.0) / MM,
            cg.max(0.0) / MM
        );
    }
    let count = int(n, "FinCount", 3).max(1);
    let rot = get(n, "RadialAngle", 0.0).to_degrees();
    let _ = write!(
        c.out,
        "<instancecount>{count}</instancecount><fincount>{count}</fincount><radiusoffset method=\"surface\">0.0</radiusoffset><angleoffset method=\"relative\">{rot}</angleoffset><rotation>{rot}</rotation>"
    );
    c.position(n);
    let _ = write!(c.out, "<finish>{}</finish>", finish(n));
    c.bulk(n);
    let _ = write!(
        c.out,
        "<thickness>{}</thickness><crosssection>{cross}</crosssection><cant>{}</cant>",
        get(n, "Thickness", 0.0) / MM,
        get(n, "CantAngle", 0.0).to_degrees()
    );
    let (tl, td) = (get(n, "TabLength", 0.0) / MM, get(n, "TabDepth", 0.0) / MM);
    if tl > 0.0 && td > 0.0 {
        let _ = write!(
            c.out,
            "<tabheight>{td}</tabheight><tablength>{tl}</tablength><tabposition relativeto=\"front\">{}</tabposition>",
            get(n, "TabOffset", 0.0) / MM
        );
    }
    let span = get(n, "SemiSpan", 0.0) / MM;
    let root = get(n, "RootChord", 0.0) / MM;
    match code {
        1 => {
            let _ = write!(
                c.out,
                "<rootchord>{root}</rootchord><height>{span}</height>"
            );
        }
        2 if trapezoid_points.is_some() => {
            c.out.push_str("<finpoints>");
            for (x, y) in trapezoid_points.unwrap_or_default() {
                let _ = write!(c.out, "<point x=\"{x}\" y=\"{y}\"/>");
            }
            c.out.push_str("</finpoints>");
        }
        2 => {
            let mut pts: Vec<(f64, f64)> = Vec::new();
            for p in text(n, "PointList").unwrap_or("").split('|') {
                let v: Vec<f64> = p.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if v.len() < 2 {
                    continue;
                }
                let q = (v[0] / MM, v[1] / MM);
                if pts.last() == Some(&(0.0, 0.0)) && q == (0.0, 0.0) {
                    continue;
                }
                pts.push(q);
            }
            if pts.last() == Some(&(0.0, 0.0)) {
                pts.reverse();
            }
            c.out.push_str("<finpoints>");
            for (x, y) in pts {
                let _ = write!(c.out, "<point x=\"{x}\" y=\"{y}\"/>");
            }
            c.out.push_str("</finpoints>");
        }
        _ => {
            let _ = write!(
                c.out,
                "<rootchord>{root}</rootchord><tipchord>{}</tipchord><sweeplength>{}</sweeplength><height>{span}</height>",
                get(n, "TipChord", 0.0) / MM,
                get(n, "SweepDistance", 0.0) / MM
            );
        }
    }
    let _ = write!(c.out, "</{tag}>");
}

fn recovery(c: &mut Ctx, n: Node, parent: Parent) {
    let chute = n.has_tag_name("Parachute");
    let id = c.id(n);
    let tag = if chute { "parachute" } else { "streamer" };
    let _ = write!(c.out, "<{tag}>");
    c.head(n, &id, if chute { "Parachute" } else { "Streamer" });
    c.position(n);
    let thickness = get(n, "Thickness", 0.0) / MM;
    let raw = get(n, "Density", 0.0).max(0.0);
    let (packed_r, packed_l);
    let area;
    if chute {
        let d = get(n, "Dia", 0.0).max(0.0) / MM;
        // Packed to fit: 90 % of a body tube's outer radius or an inner
        // tube's inner one, as OpenRocket does.
        let p = match parent.kind {
            "bodytube" => parent.outer * 0.9,
            "innertube" => parent.inner * 0.9,
            _ => d * 0.025,
        };
        packed_r = p;
        packed_l = p;
        area = std::f64::consts::PI * d * d / 4.0;
    } else {
        let (w, l) = (
            get(n, "Width", 0.0).max(0.0) / MM,
            get(n, "Len", 0.0).max(0.0) / MM,
        );
        packed_r = 0.0125;
        packed_l = 0.025;
        area = w * l;
    }
    // Surface density, kg/m²: RockSim gives it per area (surface, line)
    // or per volume (bulk, times the thickness); with none, from its own
    // computed mass.
    let surface = if raw > 0.0 {
        match int(n, "DensityType", 0) {
            1 | 2 => raw * 10.0,
            _ => raw * thickness,
        }
    } else if area > 0.0 {
        let m = get(n, "CalcMass", 0.0).max(0.0) / MM / area;
        if int(n, "DensityType", 0) == 0 {
            m * thickness
        } else {
            m
        }
    } else {
        0.0
    };
    let _ = write!(
        c.out,
        "<packedlength>{packed_l}</packedlength><packedradius>{packed_r}</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><cd>{}</cd>",
        num(n, "DragCoefficient").unwrap_or(if chute { 0.8 } else { 0.6 })
    );
    c.material(n, "material", "surface", surface);
    let _ = write!(
        c.out,
        "<deployevent>ejection</deployevent><deployaltitude>200.0</deployaltitude><deploydelay>0.0</deploydelay><!--deploy:{id}-->"
    );
    if chute {
        let d = get(n, "Dia", 0.0).max(0.0) / MM;
        let sides = int(n, "SideCount", 6);
        let count = int(n, "ChuteCount", 1).max(1) as f64;
        let spill = get(n, "SpillHoleDia", 0.0).max(0.0) / MM;
        // OpenRocket models a round canopy: one of the same area.
        let canopy = if sides < 3 {
            std::f64::consts::PI * d * d / 4.0
        } else {
            0.5 * sides as f64
                * (d / 2.0).powi(2)
                * (2.0 * std::f64::consts::PI / sides as f64).sin()
        };
        let a = count * (canopy - std::f64::consts::PI * spill * spill / 4.0);
        let eq = if a > 0.0 {
            2.0 * (a / std::f64::consts::PI).sqrt()
        } else {
            d
        };
        let _ = write!(
            c.out,
            "<diameter>{eq}</diameter><linecount>{}</linecount><linelength>{}</linelength>",
            int(n, "ShroudLineCount", 6).max(0),
            get(n, "ShroudLineLen", 0.0).max(0.0) / MM
        );
        let line = get(n, "ShroudLineMassPerMM", 0.0).max(0.0);
        let lname = text(n, "ShroudLineMaterial")
            .filter(|s| !s.is_empty())
            .unwrap_or("Line");
        let _ = write!(
            c.out,
            "<linematerial type=\"line\" density=\"{line}\">{}</linematerial>",
            escape(lname)
        );
    } else {
        let _ = write!(
            c.out,
            "<striplength>{}</striplength><stripwidth>{}</stripwidth>",
            get(n, "Len", 0.0).max(0.0) / MM,
            get(n, "Width", 0.0).max(0.0) / MM
        );
    }
    let _ = write!(c.out, "</{tag}>");
}

type Sims = (
    String,
    HashMap<String, String>,
    HashMap<String, String>,
    String,
);

/// Motor configurations, motors per mount, deployment per device and
/// simulations, from RockSim's simulation list.
fn simulations(c: &mut Ctx, root: Node) -> Sims {
    let mut configs = String::new();
    let mut motors: HashMap<String, String> = HashMap::new();
    let mut events: HashMap<String, String> = HashMap::new();
    let mut sims = String::new();
    let mut first = true;
    for s in root
        .descendants()
        .filter(|n| n.has_tag_name("SimulationResults"))
    {
        let cid = crate::orkbuild::new_id();
        let mut n_motors = 0;
        for set in s.descendants().filter(|n| n.has_tag_name("EngineSet")) {
            let by_serial = text(set, "MountSerialNo")
                .and_then(|k| c.serial.get(k))
                .cloned();
            // RockSim keeps stale serial numbers after a part is replaced; with
            // one motor mount there is no doubt where the motor goes.
            let mount = match by_serial.filter(|m| c.mounts.contains_key(m)) {
                Some(m) => m,
                None if c.mounts.len() == 1 => {
                    let m = c.mounts.keys().next().unwrap().clone();
                    if !c.warnings.iter().any(|w| w.contains("stale motor mount")) {
                        c.warnings.push("A simulation names a stale motor mount; its motor was put in the only motor mount.".into());
                    }
                    m
                }
                None => continue,
            };
            let Some(dia) = c.mounts.get(&mount).copied() else {
                continue;
            };
            let code = text(set, "EngineCode").unwrap_or("").trim();
            if code.is_empty() {
                continue;
            }
            let mfg = text(set, "EngineMfg").unwrap_or("");
            let delay = get(set, "EjectionDelay", 0.0);
            let delay = if delay == -2.0 {
                String::new()
            } else {
                format!("<delay>{}</delay>", delay.max(0.0))
            };
            // Split "F50T-6" into designation and delay as OpenRocket does.
            let designation = code.split('-').next().unwrap_or(code);
            let _ = write!(
                motors.entry(mount).or_default(),
                "<motor configid=\"{cid}\"><type>single</type><manufacturer>{}</manufacturer><designation>{}</designation><diameter>{dia}</diameter><length>0.0</length>{delay}<ignitiondelay>{}</ignitiondelay></motor>",
                escape(mfg),
                escape(designation),
                get(set, "IgnitionDelay", 0.0).max(0.0)
            );
            n_motors += 1;
        }
        if n_motors == 0 {
            continue;
        }
        let name = text(s, "SimulationName")
            .filter(|t| !t.is_empty())
            .or_else(|| text(s, "Comments"))
            .unwrap_or("RockSim simulation")
            .to_string();
        let _ = write!(
            configs,
            "<motorconfiguration configid=\"{cid}\"{}><name>{}</name><stage number=\"0\" active=\"true\"/></motorconfiguration>",
            if first { " default=\"true\"" } else { "" },
            escape(&name)
        );
        first = false;
        for e in s
            .descendants()
            .filter(|n| n.has_tag_name("SimulationEvent"))
        {
            let Some(dev) = text(e, "PartSerialNo")
                .and_then(|k| c.serial.get(k))
                .cloned()
            else {
                continue;
            };
            let t = get(e, "DeplyTime", 0.0);
            let (ev, alt, delay) = match int(e, "Type", 0) {
                1 => ("ejection", 0.0, t),
                2 => ("launch", 0.0, t),
                3 => ("apogee", 0.0, t),
                4 => ("apogee", 0.0, 0.0),
                5 => ("altitude", get(e, "DeployAltitude", 0.0), 0.0),
                _ => ("never", 0.0, 0.0),
            };
            let _ = write!(
                events.entry(dev).or_default(),
                "<deploymentconfiguration configid=\"{cid}\"><deployevent>{ev}</deployevent><deployaltitude>{alt}</deployaltitude><deploydelay>{delay}</deploydelay></deploymentconfiguration>"
            );
        }
        let rod = num(s, "LaunchGuideLen").map_or(1.0, |v| v / MM);
        let mut angle = get(s, "LaunchAngle", 0.0);
        let mut azimuth = get(s, "LaunchGuideAzimuth", 0.0);
        if angle < 0.0 {
            angle = -angle;
            azimuth += 180.0;
        }
        let low = get(s, "LaunchWindLowSpeed", 0.0);
        let high = get(s, "LaunchWindHighSpeed", low).max(low);
        let _ = write!(
            sims,
            "<simulation status=\"outdated\"><name>{}</name><simulator>RK4Simulator</simulator><calculator>BarrowmanCalculator</calculator><conditions><configid>{cid}</configid><launchrodlength>{rod}</launchrodlength><launchintowind>false</launchintowind><launchrodangle>{angle}</launchrodangle><launchroddirection>{azimuth}</launchroddirection><windaverage>{}</windaverage><windturbulence>{}</windturbulence><launchaltitude>{}</launchaltitude><launchlatitude>{}</launchlatitude><launchlongitude>{}</launchlongitude><atmosphere model=\"isa\"/><timestep>0.05</timestep></conditions></simulation>",
            escape(&name),
            (low + high) / 2.0,
            if high + low > 0.0 {
                (high - low) / (2.0 * 2f64.sqrt()) / ((low + high) / 2.0)
            } else {
                0.1
            },
            get(s, "LaunchAltitude", 0.0),
            get(s, "LaunchLatitude", 28.6),
            get(s, "LaunchLongitude", -80.6)
        );
    }
    (configs, motors, events, sims)
}

/// Read a RockSim `.rkt` file as a design.
pub fn read(rkt: &str) -> Result<Design, String> {
    let (xml, warnings) = to_ork_xml(rkt)?;
    let mut d = crate::ork::parse_xml(&xml).map_err(|e| e.to_string())?;
    d.warnings.extend(warnings);
    Ok(d)
}

// ---------------------------------------------------------------- export

fn tag(out: &mut String, t: &str, v: impl std::fmt::Display) {
    let _ = write!(out, "<{t}>{v}</{t}>");
}

fn mm(v: f64) -> String {
    format!("{:.4}", v * MM)
}

struct Export<'a> {
    design: &'a Design,
    by_id: HashMap<&'a str, usize>,
    serial: usize,
    /// Component index → RockSim serial number.
    serials: HashMap<usize, usize>,
}

/// Write an OpenRocket design (its XML, with the design read from it for
/// resolved sizes) as a RockSim document, file version 4: the airframe,
/// attached parts, materials, known masses and the motors of the default
/// configuration. Attached parts are placed from the nose tip.
pub fn from_ork(xml: &str, design: &Design) -> Result<String, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let rocket = doc
        .descendants()
        .find(|n| n.has_tag_name("rocket"))
        .ok_or("no rocket in the design")?;
    let mut e = Export {
        design,
        by_id: design
            .components
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect(),
        serial: 0,
        serials: HashMap::new(),
    };
    let mut out = String::from(
        "<RockSimDocument><FileVersion>4</FileVersion><DesignInformation><RocketDesign>",
    );
    tag(&mut out, "Name", escape(&design.name));
    let stages: Vec<Node> = rocket
        .children()
        .filter(|n| n.has_tag_name("subcomponents"))
        .flat_map(|s| s.children())
        .filter(|n| n.has_tag_name("stage"))
        .take(3)
        .collect();
    tag(&mut out, "StageCount", stages.len().max(1));
    // RockSim numbers stages from the bottom: the sustainer is stage 3.
    for (si, st) in stages.iter().enumerate() {
        let t = ["Stage3Parts", "Stage2Parts", "Stage1Parts"][si];
        let _ = write!(out, "<{t}>");
        for c in kids(*st) {
            e.part(&mut out, c, true);
        }
        let _ = write!(out, "</{t}>");
    }
    out.push_str("</RocketDesign></DesignInformation>");
    let config = design.default_config.clone();
    let mut engines = String::new();
    for m in &design.motor_mounts {
        let Some(mot) = config.as_ref().and_then(|c| m.motors.get(c)) else {
            continue;
        };
        let Some(s) = e.serials.get(&m.component) else {
            continue;
        };
        let _ = write!(
            engines,
            "<EngineSet><EngineCount>{}</EngineCount><EngineCode>{}</EngineCode><EngineMfg>{}</EngineMfg><IgnitionDelay>0</IgnitionDelay><EjectionDelay>{}</EjectionDelay><MountSerialNo>{s}</MountSerialNo></EngineSet>",
            m.count,
            escape(&format!(
                "{}{}",
                mot.designation,
                mot.delay.map_or(String::new(), |d| format!("-{d:.0}"))
            )),
            escape(&mot.manufacturer),
            mot.delay.unwrap_or(-2.0)
        );
    }
    if !engines.is_empty() {
        let name = design
            .simulations
            .iter()
            .find(|s| s.motor_config == config)
            .map_or("Simulation".to_string(), |s| s.name.clone());
        let _ = write!(
            out,
            "<SimulationResultsList><SimulationResults><SimulationName>{}</SimulationName><Stage3Engines>{engines}</Stage3Engines></SimulationResults></SimulationResultsList>",
            escape(&name)
        );
    }
    out.push_str("</RockSimDocument>\n");
    Ok(out)
}

fn kids<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children()
        .filter(|x| x.has_tag_name("subcomponents"))
        .flat_map(|s| s.children())
        .filter(Node::is_element)
        .collect()
}

impl Export<'_> {
    fn common(&mut self, out: &mut String, n: Node, ci: usize, placed: bool) {
        let c = &self.design.components[ci];
        let s = self.serial;
        self.serial += 1;
        self.serials.insert(ci, s);
        tag(out, "Name", escape(&c.name));
        if let Some(a) = &c.appearance {
            let [r, g, b, _] = a.paint;
            tag(out, "Color", format!("rgb({r},{g},{b})"));
        }
        if let Some(m) = &c.material {
            let (dt, v) = match m.kind.as_str() {
                "surface" => (1, m.density / 10.0),
                "line" => (2, m.density),
                _ => (0, m.density),
            };
            tag(out, "Material", escape(&m.name));
            tag(out, "Density", v);
            tag(out, "DensityType", dt);
        }
        let ov = |t: &str| text(n, t).and_then(|v| v.parse::<f64>().ok());
        match (ov("overridemass"), ov("overridecg")) {
            (Some(m), cg) => {
                tag(out, "KnownMass", m * MM);
                tag(out, "KnownCG", cg.unwrap_or(c.cg) * MM);
                tag(out, "UseKnownCG", 1);
            }
            _ => tag(out, "UseKnownCG", 0),
        }
        if let Some(f) = &c.finish {
            let code = match f.as_str() {
                "polished" | "optimum" | "finishpolished" | "mirror" => 0,
                "smooth" => 1,
                "unfinished" | "rough" | "roughunfinished" => 3,
                _ => 2,
            };
            tag(out, "FinishCode", code);
        }
        if placed {
            tag(out, "Xb", mm(c.x));
            tag(out, "LocationMode", 1);
        }
        tag(out, "SerialNo", s);
    }

    fn children(&mut self, out: &mut String, n: Node) {
        let mut inner = String::new();
        for k in kids(n) {
            self.part(&mut inner, k, false);
        }
        if !inner.is_empty() {
            let _ = write!(out, "<AttachedParts>{inner}</AttachedParts>");
        }
    }

    fn part(&mut self, out: &mut String, n: Node, airframe: bool) {
        let id = text(n, "id").unwrap_or("");
        let Some(&ci) = self.by_id.get(id) else {
            return;
        };
        let d = self.design;
        let c = &d.components[ci];
        let filled = text(n, "thickness") == Some("filled");
        let mount = d.motor_mounts.iter().find(|m| m.component == ci);
        let shape_code = |shape: &str, p: f64| match shape {
            "conical" => 0,
            "ogive" => 1,
            "ellipsoid" => 3,
            "power" if (p - 0.5).abs() < 1e-9 => 2,
            "power" => 4,
            "parabolic" => 5,
            "haack" => 6,
            _ => 0,
        };
        let shoulder = |ahead: bool| c.shoulders.iter().find(|s| s.ahead == ahead);
        match (n.tag_name().name(), &c.geometry) {
            (
                "nosecone",
                Geometry::NoseCone {
                    shape,
                    shape_parameter,
                    aft_radius,
                    thickness,
                    ..
                },
            ) => {
                out.push_str("<NoseCone>");
                self.common(out, n, ci, false);
                tag(out, "Len", mm(c.length));
                tag(out, "ShapeCode", shape_code(shape, *shape_parameter));
                tag(out, "ShapeParameter", shape_parameter);
                tag(out, "ConstructionType", if filled { 0 } else { 1 });
                tag(out, "WallThickness", mm(*thickness));
                tag(out, "BaseDia", mm(2.0 * aft_radius));
                if let Some(s) = shoulder(false) {
                    tag(out, "ShoulderOD", mm(2.0 * s.radius));
                    tag(out, "ShoulderLen", mm(s.length));
                }
                self.children(out, n);
                out.push_str("</NoseCone>");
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
                out.push_str("<Transition>");
                self.common(out, n, ci, false);
                tag(out, "Len", mm(c.length));
                let p = text(n, "shapeparameter")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.0);
                tag(out, "ShapeCode", shape_code(shape, p));
                tag(out, "ShapeParameter", p);
                tag(out, "ConstructionType", if filled { 0 } else { 1 });
                tag(out, "WallThickness", mm(*thickness));
                tag(out, "FrontDia", mm(2.0 * fore_radius));
                tag(out, "RearDia", mm(2.0 * aft_radius));
                if let Some(s) = shoulder(true) {
                    tag(out, "FrontShoulderDia", mm(2.0 * s.radius));
                    tag(out, "FrontShoulderLen", mm(s.length));
                }
                if let Some(s) = shoulder(false) {
                    tag(out, "RearShoulderDia", mm(2.0 * s.radius));
                    tag(out, "RearShoulderLen", mm(s.length));
                }
                self.children(out, n);
                out.push_str("</Transition>");
            }
            (
                "bodytube" | "innertube",
                Geometry::Tube {
                    outer_radius,
                    thickness,
                },
            ) => {
                out.push_str("<BodyTube>");
                self.common(out, n, ci, !airframe);
                tag(out, "Len", mm(c.length));
                let id_ = (outer_radius - thickness).max(0.0);
                tag(out, "OD", mm(2.0 * outer_radius));
                tag(out, "ID", mm(2.0 * id_));
                tag(out, "IsMotorMount", u8::from(mount.is_some()));
                tag(out, "MotorDia", mm(2.0 * id_));
                tag(out, "EngineOverhang", mm(mount.map_or(0.0, |m| m.overhang)));
                tag(out, "IsInsideTube", u8::from(!airframe));
                self.children(out, n);
                out.push_str("</BodyTube>");
            }
            (
                "launchlug",
                Geometry::Tube {
                    outer_radius,
                    thickness,
                },
            ) => {
                out.push_str("<LaunchLug>");
                self.common(out, n, ci, true);
                tag(out, "Len", mm(c.length));
                tag(out, "OD", mm(2.0 * outer_radius));
                tag(out, "ID", mm(2.0 * (outer_radius - thickness).max(0.0)));
                out.push_str("</LaunchLug>");
            }
            (
                k @ ("tubecoupler" | "engineblock"),
                Geometry::Tube {
                    outer_radius,
                    thickness,
                },
            ) => {
                out.push_str("<Ring>");
                self.common(out, n, ci, true);
                tag(out, "Len", mm(c.length));
                tag(out, "OD", mm(2.0 * outer_radius));
                tag(out, "ID", mm(2.0 * (outer_radius - thickness).max(0.0)));
                tag(out, "UsageCode", if k == "tubecoupler" { 4 } else { 2 });
                out.push_str("</Ring>");
            }
            (
                k @ ("centeringring" | "bulkhead" | "engineblock" | "tubecoupler"),
                Geometry::Ring {
                    outer_radius,
                    inner_radius,
                },
            ) => {
                out.push_str("<Ring>");
                self.common(out, n, ci, true);
                tag(out, "Len", mm(c.length));
                tag(out, "OD", mm(2.0 * outer_radius));
                tag(out, "ID", mm(2.0 * inner_radius));
                let usage = match k {
                    "bulkhead" => 1,
                    "engineblock" => 2,
                    "tubecoupler" => 4,
                    _ => 0,
                };
                tag(out, "UsageCode", usage);
                out.push_str("</Ring>");
            }
            (
                _,
                Geometry::FinSet {
                    count,
                    shape,
                    thickness,
                    cant,
                    roll,
                    cross_section,
                    tab,
                    ..
                },
            ) => {
                let free = matches!(shape, crate::design::FinShape::Freeform { .. });
                out.push_str(if free { "<CustomFinSet>" } else { "<FinSet>" });
                self.common(out, n, ci, true);
                tag(out, "FinCount", count);
                tag(out, "Thickness", mm(*thickness));
                tag(out, "CantAngle", cant);
                tag(out, "RadialAngle", roll);
                tag(
                    out,
                    "TipShapeCode",
                    match cross_section.as_str() {
                        "rounded" => 1,
                        "airfoil" => 2,
                        _ => 0,
                    },
                );
                if let Some([h, l, front]) = tab {
                    tag(out, "TabDepth", mm(*h));
                    tag(out, "TabLength", mm(*l));
                    tag(out, "TabOffset", mm(*front));
                }
                match shape {
                    crate::design::FinShape::Trapezoid {
                        root_chord,
                        tip_chord,
                        sweep,
                        height,
                    } => {
                        tag(out, "ShapeCode", 0);
                        tag(out, "RootChord", mm(*root_chord));
                        tag(out, "TipChord", mm(*tip_chord));
                        tag(out, "SemiSpan", mm(*height));
                        tag(out, "SweepDistance", mm(*sweep));
                    }
                    crate::design::FinShape::Elliptical { root_chord, height } => {
                        tag(out, "ShapeCode", 1);
                        tag(out, "RootChord", mm(*root_chord));
                        tag(out, "SemiSpan", mm(*height));
                    }
                    crate::design::FinShape::Freeform { points } => {
                        tag(out, "ShapeCode", 2);
                        let pts: Vec<String> = points
                            .iter()
                            .map(|p| format!("{},{}", mm(p[0]), mm(p[1])))
                            .collect();
                        tag(out, "PointList", pts.join("|"));
                        tag(out, "RootChord", mm(shape.root_chord()));
                        tag(out, "SemiSpan", mm(shape.height()));
                    }
                }
                out.push_str(if free { "</CustomFinSet>" } else { "</FinSet>" });
            }
            (
                _,
                Geometry::TubeFinSet {
                    count,
                    outer_radius,
                    thickness,
                    ..
                },
            ) => {
                out.push_str("<TubeFinSet>");
                self.common(out, n, ci, true);
                tag(out, "TubeCount", count);
                tag(out, "Len", mm(c.length));
                tag(out, "OD", mm(2.0 * outer_radius));
                tag(out, "ID", mm(2.0 * (outer_radius - thickness).max(0.0)));
                out.push_str("</TubeFinSet>");
            }
            ("parachute", Geometry::Recovery { cd, area, lines }) => {
                out.push_str("<Parachute>");
                self.common(out, n, ci, true);
                tag(out, "Dia", mm(2.0 * (area / std::f64::consts::PI).sqrt()));
                tag(out, "SideCount", 0);
                if let Some(cd) = cd {
                    tag(out, "DragCoefficient", cd);
                }
                if let Some(l) = lines {
                    tag(out, "ShroudLineCount", l.count);
                    tag(out, "ShroudLineLen", mm(l.length));
                    if let Some(m) = &l.material {
                        tag(out, "ShroudLineMaterial", escape(&m.name));
                        tag(out, "ShroudLineMassPerMM", m.density);
                    }
                }
                out.push_str("</Parachute>");
            }
            ("streamer", Geometry::Recovery { cd, .. }) => {
                out.push_str("<Streamer>");
                self.common(out, n, ci, true);
                let f = |t: &str| {
                    text(n, t)
                        .and_then(|v| v.parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                tag(out, "Len", mm(f("striplength")));
                tag(out, "Width", mm(f("stripwidth")));
                if let Some(cd) = cd {
                    tag(out, "DragCoefficient", cd);
                }
                out.push_str("</Streamer>");
            }
            ("podset" | "parallelstage", _) => {
                out.push_str("<ExternalPod>");
                self.common(out, n, ci, true);
                if let Some([r, a]) = c.radial {
                    tag(out, "RadialLoc", mm(r));
                    tag(out, "RadialAngle", a.to_radians());
                }
                tag(out, "Detachable", u8::from(n.has_tag_name("parallelstage")));
                let mut inner = String::new();
                for k in kids(n) {
                    self.part(&mut inner, k, true);
                }
                if !inner.is_empty() {
                    let _ = write!(out, "<AttachedParts>{inner}</AttachedParts>");
                }
                out.push_str("</ExternalPod>");
            }
            (k, _) => {
                // Mass components, shock cords and anything else: by mass.
                out.push_str("<MassObject>");
                self.common(out, n, ci, true);
                if text(n, "overridemass").is_none() {
                    tag(out, "KnownMass", c.mass * MM);
                    tag(out, "KnownCG", c.cg * MM);
                }
                let len = match &c.geometry {
                    Geometry::ShockCord { length } => *length,
                    _ => c.length,
                };
                tag(out, "Len", mm(len));
                tag(out, "TypeCode", u8::from(k == "shockcord"));
                out.push_str("</MassObject>");
            }
        }
    }
}
