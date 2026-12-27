//! Build a rocket from scratch: a starter design, adding and removing
//! parts, placing them, and choosing the motor. Everything is written as
//! OpenRocket XML, so a design made here opens in OpenRocket too, and the
//! rest of RocketCooker reads it exactly like any other `.ork` file.

use crate::orkedit::OrkFile;
use std::fmt::Write as _;

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A fresh id in OpenRocket's UUID form.
pub fn new_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut bits = [0u64; 2];
    for (i, b) in bits.iter_mut().enumerate() {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(COUNT.fetch_add(1, Ordering::Relaxed));
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.write_usize(i);
        *b = h.finish();
    }
    let x = ((bits[0] as u128) << 64) | bits[1] as u128;
    let s = format!("{x:032x}");
    // Version 4, variant 1, as a random UUID.
    format!(
        "{}-{}-4{}-{}{}-{}",
        &s[0..8],
        &s[8..12],
        &s[13..16],
        ["8", "9", "a", "b"][(x & 3) as usize],
        &s[17..20],
        &s[20..32]
    )
}

/// Parts that can be added, with where they can go.
pub const ADDABLE: &[(&str, &str)] = &[
    ("nosecone", "stage"),
    ("bodytube", "stage"),
    ("transition", "stage"),
    ("trapezoidfinset", "body"),
    ("ellipticalfinset", "body"),
    ("tubefinset", "body"),
    ("innertube", "body"),
    ("tubecoupler", "body"),
    ("centeringring", "body"),
    ("bulkhead", "body"),
    ("engineblock", "body"),
    ("launchlug", "body"),
    ("railbutton", "body"),
    ("parachute", "body"),
    ("streamer", "body"),
    ("shockcord", "body"),
    ("masscomponent", "body"),
];

/// Hardware usually modelled as a mass, with a typical mass (kg) and packed
/// length (m). The masses are typical catalogue values; set your own.
pub const HARDWARE: &[(&str, f64, f64)] = &[
    ("Eye bolt, 1/4 in forged, with nut and washer", 0.040, 0.06),
    ("Quick link, 3/16 in", 0.015, 0.04),
    ("Swivel", 0.008, 0.03),
    ("Motor retainer", 0.030, 0.015),
    ("Nomex blanket", 0.015, 0.05),
    ("Altimeter", 0.010, 0.05),
    ("Battery, 9 V", 0.045, 0.05),
    ("Nose weight", 0.050, 0.02),
];

/// Starter rocket: a 66 mm airframe with an ogive nose, a 38 mm motor
/// mount on two centering rings, three plywood fins, a 36 in parachute on
/// a Kevlar shock cord and two rail buttons. No motor yet.
pub fn starter(name: &str) -> String {
    let (rocket, stage, config) = (new_id(), new_id(), new_id());
    let id = new_id;
    format!(
        r#"<?xml version='1.0' encoding='utf-8'?>
<openrocket version="1.9" creator="RocketCooker">
  <rocket>
    <name>{name}</name>
    <id>{rocket}</id>
    <axialoffset method="absolute">0.0</axialoffset>
    <position type="absolute">0.0</position>
    <motorconfiguration configid="{config}" default="true">
      <stage number="0" active="true"/>
    </motorconfiguration>
    <referencetype>maximum</referencetype>
    <subcomponents>
      <stage>
        <name>Sustainer</name>
        <id>{stage}</id>
        <subcomponents>
          <nosecone>
            <name>Nose cone</name>
            <id>{nose}</id>
            <finish>normal</finish>
            <material type="bulk" density="1050.0">Polystyrene, cast, bulk</material>
            <length>0.28</length>
            <thickness>0.002</thickness>
            <shape>ogive</shape>
            <shapeparameter>1.0</shapeparameter>
            <aftradius>0.033</aftradius>
            <aftshoulderradius>0.0315</aftshoulderradius>
            <aftshoulderlength>0.06</aftshoulderlength>
            <aftshoulderthickness>0.002</aftshoulderthickness>
            <aftshouldercapped>false</aftshouldercapped>
            <isflipped>false</isflipped>
          </nosecone>
          <bodytube>
            <name>Body tube</name>
            <id>{body}</id>
            <finish>normal</finish>
            <material type="bulk" density="680.0">Cardboard</material>
            <length>0.75</length>
            <thickness>0.0015</thickness>
            <radius>auto</radius>
            <subcomponents>
              <shockcord>
                <name>Kevlar shock cord</name>
                <id>{cord}</id>
                <axialoffset method="top">0.03</axialoffset>
                <position type="top">0.03</position>
                <packedlength>0.08</packedlength>
                <packedradius>0.02</packedradius>
                <radialposition>0.0</radialposition>
                <radialdirection>0.0</radialdirection>
                <cordlength>4.0</cordlength>
                <material type="line" density="0.0034">Tubular Kevlar shock cord, LOC Precision, 1/8 in [loc-kevlar-tubular-1-8]</material>
              </shockcord>
              <parachute>
                <name>Parachute</name>
                <id>{chute}</id>
                <axialoffset method="top">0.12</axialoffset>
                <position type="top">0.12</position>
                <packedlength>0.1</packedlength>
                <packedradius>0.028</packedradius>
                <radialposition>0.0</radialposition>
                <radialdirection>0.0</radialdirection>
                <cd>1.5</cd>
                <material type="surface" density="0.067">Ripstop nylon</material>
                <deployevent>ejection</deployevent>
                <deployaltitude>200.0</deployaltitude>
                <deploydelay>0.0</deploydelay>
                <diameter>0.9144</diameter>
                <linecount>8</linecount>
                <linelength>0.9</linelength>
                <linematerial type="line" density="0.0018">Nylon 1/8 in</linematerial>
              </parachute>
              <trapezoidfinset>
                <name>Fins</name>
                <id>{fins}</id>
                <instancecount>3</instancecount>
                <fincount>3</fincount>
                <radiusoffset method="surface">0.0</radiusoffset>
                <angleoffset method="relative">0.0</angleoffset>
                <rotation>0.0</rotation>
                <axialoffset method="bottom">0.0</axialoffset>
                <position type="bottom">0.0</position>
                <finish>normal</finish>
                <material type="bulk" density="630.0">Plywood (birch)</material>
                <thickness>0.003</thickness>
                <crosssection>rounded</crosssection>
                <cant>0.0</cant>
                <filletradius>0.0</filletradius>
                <rootchord>0.14</rootchord>
                <tipchord>0.06</tipchord>
                <sweeplength>0.07</sweeplength>
                <height>0.08</height>
              </trapezoidfinset>
              <centeringring>
                <name>Centering ring</name>
                <id>{ring1}</id>
                <instancecount>1</instancecount>
                <instanceseparation>0.0</instanceseparation>
                <axialoffset method="bottom">-0.235</axialoffset>
                <position type="bottom">-0.235</position>
                <material type="bulk" density="630.0">Plywood (birch)</material>
                <length>0.005</length>
                <radialposition>0.0</radialposition>
                <radialdirection>0.0</radialdirection>
                <outerradius>auto</outerradius>
                <innerradius>auto</innerradius>
              </centeringring>
              <centeringring>
                <name>Centering ring</name>
                <id>{ring2}</id>
                <instancecount>1</instancecount>
                <instanceseparation>0.0</instanceseparation>
                <axialoffset method="bottom">-0.005</axialoffset>
                <position type="bottom">-0.005</position>
                <material type="bulk" density="630.0">Plywood (birch)</material>
                <length>0.005</length>
                <radialposition>0.0</radialposition>
                <radialdirection>0.0</radialdirection>
                <outerradius>auto</outerradius>
                <innerradius>auto</innerradius>
              </centeringring>
              <railbutton>
                <name>Rail buttons</name>
                <id>{rail}</id>
                <instancecount>2</instancecount>
                <instanceseparation>0.4</instanceseparation>
                <angleoffset method="relative">180.0</angleoffset>
                <axialoffset method="bottom">-0.45</axialoffset>
                <position type="bottom">-0.45</position>
                <finish>normal</finish>
                <material type="bulk" density="1420.0">Delrin</material>
                <outerdiameter>0.0112</outerdiameter>
                <innerdiameter>0.0058</innerdiameter>
                <height>0.0076</height>
                <baseheight>0.0019</baseheight>
                <flangeheight>0.0019</flangeheight>
                <screwheight>0.0</screwheight>
              </railbutton>
              <innertube>
                <name>Motor mount tube</name>
                <id>{mmt}</id>
                <axialoffset method="bottom">0.0</axialoffset>
                <position type="bottom">0.0</position>
                <material type="bulk" density="680.0">Cardboard</material>
                <length>0.25</length>
                <radialposition>0.0</radialposition>
                <radialdirection>0.0</radialdirection>
                <outerradius>0.0201</outerradius>
                <thickness>0.0011</thickness>
                <clusterconfiguration>single</clusterconfiguration>
                <clusterscale>1.0</clusterscale>
                <clusterrotation>0.0</clusterrotation>
                <motormount>
                  <ignitionevent>automatic</ignitionevent>
                  <ignitiondelay>0.0</ignitiondelay>
                  <overhang>0.005</overhang>
                </motormount>
              </innertube>
            </subcomponents>
          </bodytube>
        </subcomponents>
      </stage>
    </subcomponents>
  </rocket>
</openrocket>
"#,
        name = escape(name),
        nose = id(),
        body = id(),
        cord = id(),
        chute = id(),
        fins = id(),
        ring1 = id(),
        ring2 = id(),
        rail = id(),
        mmt = id(),
    )
}

/// XML for a new part of `kind`, sized for a parent tube of outer radius
/// `r` (inner radius `ri`). `label` names hardware for a mass component.
pub fn part_xml(kind: &str, r: f64, ri: f64, label: Option<&str>) -> Result<String, String> {
    let id = new_id();
    let r = if r > 0.0 { r } else { 0.033 };
    let ri = if ri > 0.0 && ri < r { ri } else { r * 0.95 };
    let pos = |method: &str, v: f64| {
        format!(
            "<axialoffset method=\"{method}\">{v}</axialoffset><position type=\"{method}\">{v}</position>"
        )
    };
    let x = match kind {
        "nosecone" => format!(
            "<nosecone><name>Nose cone</name><id>{id}</id><finish>normal</finish><material type=\"bulk\" density=\"1050.0\">Polystyrene, cast, bulk</material><length>{}</length><thickness>0.002</thickness><shape>ogive</shape><shapeparameter>1.0</shapeparameter><aftradius>auto</aftradius><aftshoulderradius>{}</aftshoulderradius><aftshoulderlength>{}</aftshoulderlength><aftshoulderthickness>0.002</aftshoulderthickness><isflipped>false</isflipped></nosecone>",
            r * 8.0, ri, r * 2.0
        ),
        "bodytube" => format!(
            "<bodytube><name>Body tube</name><id>{id}</id><finish>normal</finish><material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.3</length><thickness>0.0015</thickness><radius>auto</radius></bodytube>"
        ),
        "transition" => format!(
            "<transition><name>Transition</name><id>{id}</id><finish>normal</finish><material type=\"bulk\" density=\"1050.0\">Polystyrene, cast, bulk</material><length>{}</length><thickness>0.002</thickness><shape>conical</shape><foreradius>auto</foreradius><aftradius>{}</aftradius><foreshoulderradius>0.0</foreshoulderradius><foreshoulderlength>0.0</foreshoulderlength><aftshoulderradius>0.0</aftshoulderradius><aftshoulderlength>0.0</aftshoulderlength></transition>",
            r * 2.0, r * 1.5
        ),
        "trapezoidfinset" => format!(
            "<trapezoidfinset><name>Fins</name><id>{id}</id><instancecount>3</instancecount><fincount>3</fincount><radiusoffset method=\"surface\">0.0</radiusoffset><angleoffset method=\"relative\">0.0</angleoffset><rotation>0.0</rotation>{}<finish>normal</finish><material type=\"bulk\" density=\"630.0\">Plywood (birch)</material><thickness>0.003</thickness><crosssection>rounded</crosssection><cant>0.0</cant><filletradius>0.0</filletradius><rootchord>{}</rootchord><tipchord>{}</tipchord><sweeplength>{}</sweeplength><height>{}</height></trapezoidfinset>",
            pos("bottom", 0.0), r * 4.2, r * 1.8, r * 2.1, r * 2.4
        ),
        "ellipticalfinset" => format!(
            "<ellipticalfinset><name>Fins</name><id>{id}</id><instancecount>3</instancecount><fincount>3</fincount><radiusoffset method=\"surface\">0.0</radiusoffset><angleoffset method=\"relative\">0.0</angleoffset><rotation>0.0</rotation>{}<finish>normal</finish><material type=\"bulk\" density=\"630.0\">Plywood (birch)</material><thickness>0.003</thickness><crosssection>rounded</crosssection><cant>0.0</cant><filletradius>0.0</filletradius><rootchord>{}</rootchord><height>{}</height></ellipticalfinset>",
            pos("bottom", 0.0), r * 4.2, r * 2.4
        ),
        // Six tubes sized to touch, two calibres long, in the body's own wall.
        "tubefinset" => format!(
            "<tubefinset><name>Tube fins</name><id>{id}</id><instancecount>6</instancecount><fincount>6</fincount><radiusoffset method=\"coaxial\">0.0</radiusoffset><angleoffset method=\"fixed\">0.0</angleoffset><rotation>0.0</rotation>{}<finish>normal</finish><material type=\"bulk\" density=\"680.0\">Cardboard</material><radius>auto</radius><length>{}</length><thickness>{}</thickness></tubefinset>",
            pos("bottom", 0.0), r * 4.0, (r - ri).clamp(0.0003, 0.002)
        ),
        "innertube" => format!(
            "<innertube><name>Motor mount tube</name><id>{id}</id>{}<material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.2</length><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><outerradius>{}</outerradius><thickness>0.0011</thickness><clusterconfiguration>single</clusterconfiguration><clusterscale>1.0</clusterscale><clusterrotation>0.0</clusterrotation><motormount><ignitionevent>automatic</ignitionevent><ignitiondelay>0.0</ignitiondelay><overhang>0.005</overhang></motormount></innertube>",
            pos("bottom", 0.0), (ri * 0.6).max(0.0095)
        ),
        "tubecoupler" => format!(
            "<tubecoupler><name>Coupler</name><id>{id}</id>{}<material type=\"bulk\" density=\"680.0\">Cardboard</material><length>{}</length><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><outerradius>auto</outerradius><thickness>0.0015</thickness></tubecoupler>",
            pos("bottom", r * 2.0), r * 4.0
        ),
        "centeringring" => format!(
            "<centeringring><name>Centering ring</name><id>{id}</id><instancecount>1</instancecount><instanceseparation>0.0</instanceseparation>{}<material type=\"bulk\" density=\"630.0\">Plywood (birch)</material><length>0.005</length><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><outerradius>auto</outerradius><innerradius>auto</innerradius></centeringring>",
            pos("bottom", -0.1)
        ),
        "bulkhead" => format!(
            "<bulkhead><name>Bulkhead</name><id>{id}</id><instancecount>1</instancecount><instanceseparation>0.0</instanceseparation>{}<material type=\"bulk\" density=\"630.0\">Plywood (birch)</material><length>0.005</length><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><outerradius>auto</outerradius></bulkhead>",
            pos("top", 0.0)
        ),
        "engineblock" => format!(
            "<engineblock><name>Engine block</name><id>{id}</id>{}<material type=\"bulk\" density=\"680.0\">Cardboard</material><length>0.006</length><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><outerradius>auto</outerradius><thickness>0.002</thickness></engineblock>",
            pos("top", 0.0)
        ),
        "launchlug" => format!(
            "<launchlug><name>Launch lug</name><id>{id}</id><instancecount>1</instancecount><instanceseparation>0.0</instanceseparation><angleoffset method=\"relative\">180.0</angleoffset>{}<finish>normal</finish><material type=\"bulk\" density=\"680.0\">Cardboard</material><radius>0.0025</radius><thickness>0.0005</thickness><length>0.05</length></launchlug>",
            pos("middle", 0.0)
        ),
        "railbutton" => format!(
            "<railbutton><name>Rail buttons</name><id>{id}</id><instancecount>2</instancecount><instanceseparation>0.3</instanceseparation><angleoffset method=\"relative\">180.0</angleoffset>{}<finish>normal</finish><material type=\"bulk\" density=\"1420.0\">Delrin</material><outerdiameter>0.0112</outerdiameter><innerdiameter>0.0058</innerdiameter><height>0.0076</height><baseheight>0.0019</baseheight><flangeheight>0.0019</flangeheight><screwheight>0.0</screwheight></railbutton>",
            pos("bottom", -0.05)
        ),
        "parachute" => format!(
            "<parachute><name>Parachute</name><id>{id}</id>{}<packedlength>0.08</packedlength><packedradius>{}</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><cd>1.5</cd><material type=\"surface\" density=\"0.067\">Ripstop nylon</material><deployevent>ejection</deployevent><deployaltitude>200.0</deployaltitude><deploydelay>0.0</deploydelay><diameter>0.6</diameter><linecount>6</linecount><linelength>0.6</linelength><linematerial type=\"line\" density=\"0.0018\">Nylon 1/8 in</linematerial></parachute>",
            pos("top", 0.05), ri * 0.85
        ),
        "streamer" => format!(
            "<streamer><name>Streamer</name><id>{id}</id>{}<packedlength>0.05</packedlength><packedradius>{}</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><cd>0.6</cd><material type=\"surface\" density=\"0.067\">Ripstop nylon</material><deployevent>ejection</deployevent><deployaltitude>200.0</deployaltitude><deploydelay>0.0</deploydelay><striplength>1.0</striplength><stripwidth>0.1</stripwidth></streamer>",
            pos("top", 0.05), ri * 0.85
        ),
        "shockcord" => format!(
            "<shockcord><name>Kevlar shock cord</name><id>{id}</id>{}<packedlength>0.06</packedlength><packedradius>{}</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><cordlength>3.0</cordlength><material type=\"line\" density=\"0.0034\">Tubular Kevlar shock cord, LOC Precision, 1/8 in [loc-kevlar-tubular-1-8]</material></shockcord>",
            pos("top", 0.02), ri * 0.6
        ),
        "masscomponent" => {
            let (name, mass, len) = label
                .and_then(|l| HARDWARE.iter().find(|h| h.0 == l))
                .map(|h| {
                    // Presets with a rated library entry carry its id, so the
                    // check knows their strength.
                    let name = match h.0 {
                        n if n.starts_with("Eye bolt, 1/4 in forged") => {
                            format!("{n} [eye-bolt-forged-1-4]")
                        }
                        n => n.to_string(),
                    };
                    (name, h.1, h.2)
                })
                .unwrap_or_else(|| (label.unwrap_or("Mass").to_string(), 0.02, 0.03));
            format!(
                "<masscomponent><name>{}</name><id>{id}</id>{}<packedlength>{len}</packedlength><packedradius>{}</packedradius><radialposition>0.0</radialposition><radialdirection>0.0</radialdirection><mass>{mass}</mass><masscomponenttype>masscomponent</masscomponenttype></masscomponent>",
                escape(&name),
                pos("top", 0.0),
                ri * 0.5
            )
        }
        other => return Err(format!("can't add a '{other}' part")),
    };
    Ok(x)
}

/// Canopy diameter (m) for a descent rate `v` (m/s) with drag coefficient
/// `cd`, for the rocket's mass without propellant: D = sqrt(8 m g / (π ρ cd v²))
/// with sea-level air.
pub fn recommended_chute_diameter(design: &crate::design::Design, cd: f64, v: f64) -> f64 {
    let all: Vec<usize> = (0..design.stages.len()).collect();
    let mut m = crate::sim::structure_mass(design, &all).mass;
    for mount in &design.motor_mounts {
        let mm = design
            .default_config
            .as_ref()
            .and_then(|c| mount.motors.get(c))
            .or_else(|| mount.motors.values().next());
        if let Some(motor) = mm.and_then(|mm| design.motor_for(mm)) {
            m += motor.burnout_mass() * mount.count.max(1) as f64;
        }
    }
    let rho = 1.225;
    let d = (8.0 * m * crate::constants::G0 / (std::f64::consts::PI * rho * cd * v * v)).sqrt();
    // Round up to a whole inch, as canopies are sold.
    (d / 0.0254).ceil() * 0.0254
}

impl OrkFile {
    /// A new design: the starter rocket (see [`starter`]).
    pub fn new_rocket(name: &str) -> OrkFile {
        OrkFile::open(starter(name).as_bytes()).expect("starter design parses")
    }

    fn doc(&self) -> Result<roxmltree::Document<'_>, String> {
        roxmltree::Document::parse(self.xml()).map_err(|e| e.to_string())
    }

    /// Element range of the part (or stage) with id `id`.
    pub(crate) fn element(&self, id: &str) -> Result<(std::ops::Range<usize>, String), String> {
        let doc = self.doc()?;
        let n = doc
            .descendants()
            .find(|n| {
                n.is_element()
                    && n.children()
                        .any(|c| c.has_tag_name("id") && c.text().map(str::trim) == Some(id))
            })
            .ok_or_else(|| format!("no part with id {id}"))?;
        Ok((n.range(), n.tag_name().name().to_string()))
    }

    /// Add a part of `kind` inside `parent_id` (a stage for nose cones,
    /// body tubes and transitions; a tube for everything else), sized to
    /// it. `label` picks a hardware preset for a mass component (see
    /// [`HARDWARE`]). Returns the new part's id.
    pub fn add_part(
        &mut self,
        parent_id: &str,
        kind: &str,
        label: Option<&str>,
    ) -> Result<String, String> {
        let (r, ri, parent_kind) = {
            let design = self.design().map_err(|e| e.to_string())?;
            let doc = self.doc()?;
            let parent = doc
                .descendants()
                .find(|n| {
                    n.is_element()
                        && n.children().any(|c| {
                            c.has_tag_name("id") && c.text().map(str::trim) == Some(parent_id)
                        })
                })
                .ok_or_else(|| format!("no part with id {parent_id}"))?;
            let pk = parent.tag_name().name().to_string();
            let radius = |c: &crate::design::Component| match &c.geometry {
                crate::design::Geometry::Tube {
                    outer_radius,
                    thickness,
                } => (*outer_radius, outer_radius - thickness),
                crate::design::Geometry::NoseCone {
                    aft_radius,
                    thickness,
                    ..
                } => (*aft_radius, aft_radius - thickness),
                crate::design::Geometry::Transition {
                    aft_radius,
                    thickness,
                    ..
                } => (*aft_radius, aft_radius - thickness),
                _ => (0.0, 0.0),
            };
            let (r, ri) = design
                .components
                .iter()
                .find(|c| c.id == parent_id)
                .map(radius)
                .unwrap_or((design.max_radius(), 0.0));
            (r, ri, pk)
        };
        let wants = ADDABLE
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, w)| *w)
            .ok_or_else(|| format!("can't add a '{kind}' part"))?;
        let fits = match wants {
            "stage" => parent_kind == "stage",
            _ => matches!(
                parent_kind.as_str(),
                "bodytube" | "nosecone" | "transition" | "innertube" | "tubecoupler"
            ),
        };
        if !fits {
            return Err(if wants == "stage" {
                "nose cones, body tubes and transitions go in a stage".into()
            } else {
                "this part goes inside a body tube, nose cone, transition, coupler or motor tube"
                    .into()
            });
        }
        let xml = part_xml(kind, r, ri, label)?;
        let new_id = {
            let d = roxmltree::Document::parse(&xml).map_err(|e| e.to_string())?;
            d.descendants()
                .find(|n| n.has_tag_name("id"))
                .and_then(|n| n.text())
                .unwrap_or("")
                .to_string()
        };
        let (range, _) = self.element(parent_id)?;
        let at = {
            let doc = self.doc()?;
            let parent = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found above");
            match parent.children().find(|c| c.has_tag_name("subcomponents")) {
                // Before </subcomponents>: the new part goes last.
                Some(s) => (s.range().end - "</subcomponents>".len(), None),
                // No children yet: a new <subcomponents> before the end tag.
                None => {
                    let end = parent.range().end;
                    let close = format!("</{}>", parent.tag_name().name());
                    (end - close.len(), Some(()))
                }
            }
        };
        let insert = match at.1 {
            Some(()) => format!("<subcomponents>{xml}</subcomponents>"),
            None => xml,
        };
        let mut s = self.xml().to_string();
        s.insert_str(at.0, &insert);
        self.replace_xml(s)?;
        Ok(new_id)
    }

    /// How a part is placed: (method, offset in metres), as written.
    pub fn position(&self, id: &str) -> Option<(String, f64)> {
        let (range, _) = self.element(id).ok()?;
        let doc = self.doc().ok()?;
        let node = doc.descendants().find(|n| n.range() == range)?;
        let a = node
            .children()
            .find(|c| c.has_tag_name("axialoffset"))
            .map(|c| (c.attribute("method"), c.text()))
            .or_else(|| {
                node.children()
                    .find(|c| c.has_tag_name("position"))
                    .map(|c| (c.attribute("type"), c.text()))
            })?;
        Some((
            a.0.unwrap_or("after").to_lowercase(),
            a.1.and_then(|t| t.trim().parse().ok()).unwrap_or(0.0),
        ))
    }

    /// Remove a part and everything inside it.
    pub fn remove_part(&mut self, id: &str) -> Result<(), String> {
        let (range, kind) = self.element(id)?;
        if kind == "stage" || kind == "rocket" {
            return Err("a stage can't be removed here".into());
        }
        let mut s = self.xml().to_string();
        s.replace_range(range, "");
        self.replace_xml(s)
    }

    /// Place a part: `method` is `top`, `middle`, `bottom` (relative to its
    /// parent) or `after` (for nose cones, body tubes and transitions, which
    /// follow each other), `offset` in metres.
    pub fn set_position(&mut self, id: &str, method: &str, offset: f64) -> Result<(), String> {
        if !matches!(method, "top" | "middle" | "bottom" | "after" | "absolute") {
            return Err(format!("unknown position '{method}'"));
        }
        if !offset.is_finite() {
            return Err("the offset must be a number".into());
        }
        let (range, _) = self.element(id)?;
        let (a, p) = {
            let doc = self.doc()?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found");
            let a = node
                .children()
                .find(|c| c.has_tag_name("axialoffset"))
                .map(|c| c.range());
            let p = node
                .children()
                .find(|c| c.has_tag_name("position"))
                .map(|c| c.range());
            let name_end = node
                .children()
                .find(|c| c.has_tag_name("id"))
                .map(|c| c.range().end)
                .ok_or("part without an id")?;
            (a.unwrap_or(name_end..name_end), p)
        };
        let new = format!(
            "<axialoffset method=\"{method}\">{offset}</axialoffset><position type=\"{method}\">{offset}</position>"
        );
        let mut s = self.xml().to_string();
        // Remove the old <position> first (it comes after <axialoffset>).
        if let Some(p) = p {
            if p.start >= a.end {
                s.replace_range(p, "");
                s.replace_range(a, &new);
            } else {
                s.replace_range(a, &new);
                s.replace_range(p, "");
            }
        } else {
            s.replace_range(a, &new);
        }
        self.replace_xml(s)
    }

    /// Put a motor in a motor mount tube for the default flight
    /// configuration (made if the design has none). `diameter` and `length`
    /// in metres; `delay` in seconds, `None` for a plugged motor.
    pub fn set_motor(
        &mut self,
        mount_id: &str,
        manufacturer: &str,
        designation: &str,
        diameter: f64,
        length: f64,
        delay: Option<f64>,
    ) -> Result<(), String> {
        self.set_motor_in(
            mount_id,
            manufacturer,
            designation,
            diameter,
            length,
            delay,
            None,
        )
    }

    /// [`OrkFile::set_motor`] for the flight configuration `config` (the
    /// default one when `None` or unknown).
    #[allow(clippy::too_many_arguments)]
    pub fn set_motor_in(
        &mut self,
        mount_id: &str,
        manufacturer: &str,
        designation: &str,
        diameter: f64,
        length: f64,
        delay: Option<f64>,
        config: Option<&str>,
    ) -> Result<(), String> {
        let (range, kind) = self.element(mount_id)?;
        if !matches!(kind.as_str(), "innertube" | "bodytube") {
            return Err("a motor goes in a motor mount tube".into());
        }
        // The default configuration's id, or a new one.
        let (config, rocket_insert) = {
            let doc = self.doc()?;
            let rocket = doc
                .descendants()
                .find(|n| n.has_tag_name("rocket"))
                .ok_or("no rocket in the file")?;
            let configs: Vec<_> = rocket
                .children()
                .filter(|c| c.has_tag_name("motorconfiguration"))
                .collect();
            let default = configs
                .iter()
                .find(|c| config.is_some() && c.attribute("configid") == config)
                .or_else(|| {
                    configs
                        .iter()
                        .find(|c| c.attribute("default") == Some("true"))
                })
                .or(configs.first())
                .and_then(|c| c.attribute("configid"))
                .map(str::to_string);
            match default {
                Some(c) => (c, None),
                None => {
                    let at = rocket
                        .children()
                        .find(|c| c.has_tag_name("id"))
                        .map(|c| c.range().end)
                        .ok_or("rocket without an id")?;
                    (new_id(), Some(at))
                }
            }
        };
        let motor = format!(
            "<motor configid=\"{config}\"><type>single</type><manufacturer>{}</manufacturer><designation>{}</designation><diameter>{diameter}</diameter><length>{length}</length><delay>{}</delay></motor>",
            escape(manufacturer),
            escape(designation),
            delay.map(|d| d.to_string()).unwrap_or_else(|| "none".into())
        );
        let mut s = self.xml().to_string();
        {
            let doc = roxmltree::Document::parse(&s).map_err(|e| e.to_string())?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found");
            let mm = node.children().find(|c| c.has_tag_name("motormount"));
            let edit = match mm {
                Some(mm) => {
                    // Replace this configuration's motor, or add one.
                    match mm.children().find(|c| {
                        c.has_tag_name("motor") && c.attribute("configid") == Some(config.as_str())
                    }) {
                        Some(m) => (m.range(), motor.clone()),
                        None => {
                            let end = mm.range().end - "</motormount>".len();
                            (end..end, motor.clone())
                        }
                    }
                }
                None => {
                    let close = format!("</{kind}>");
                    let end = node.range().end - close.len();
                    (
                        end..end,
                        format!("<motormount><ignitionevent>automatic</ignitionevent><ignitiondelay>0.0</ignitiondelay><overhang>0.005</overhang>{motor}</motormount>"),
                    )
                }
            };
            drop(doc);
            s.replace_range(edit.0, &edit.1);
        }
        if let Some(at) = rocket_insert {
            s.insert_str(
                at,
                &format!("<motorconfiguration configid=\"{config}\" default=\"true\"><stage number=\"0\" active=\"true\"/></motorconfiguration>"),
            );
        }
        self.replace_xml(s)
    }
}

/// Marks a mass component as a part imported from a STEP file, in the
/// part's `<comment>` (which OpenRocket keeps): the file and which of its
/// axes runs along the rocket.
const STEP_TAG: &str = "RocketCooker STEP part: ";
/// The tag in files saved before the app was called RocketCooker; still read.
const OLD_STEP_TAG: &str = "newrocket STEP part: ";

/// A part imported from CAD (a STEP file), as measured from its mesh.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StepPart {
    /// The STEP file.
    pub path: String,
    /// The CAD axis (`x`, `y` or `z`, `-` prefix for reversed) along the
    /// rocket, nose first.
    pub axis: String,
    /// Mass, kg.
    pub mass: f64,
    /// Length along the rocket axis, m.
    pub length: f64,
    /// Largest distance from the rocket axis, m.
    pub radius: f64,
    /// Centre of mass from the part's front end, m.
    pub cg: f64,
}

impl OrkFile {
    /// Add a part imported from a STEP file inside `parent_id`: a mass
    /// component with the part's mass, length and centre of mass, which
    /// OpenRocket reads too; the app draws the CAD mesh in its place.
    pub fn add_step_part(
        &mut self,
        parent_id: &str,
        name: &str,
        part: &StepPart,
    ) -> Result<String, String> {
        let ok = |v: f64| v.is_finite() && v >= 0.0;
        if !(ok(part.mass) && part.length > 0.0 && ok(part.radius) && ok(part.cg)) {
            return Err("the STEP part needs a mass, a length and a centre of mass".into());
        }
        if !matches!(part.axis.trim_start_matches('-'), "x" | "y" | "z") {
            return Err(format!("unknown axis '{}'", part.axis));
        }
        let id = self.add_part(parent_id, "masscomponent", None)?;
        self.rename(&id, name)?;
        self.put(&id, "mass", "", &part.mass.to_string())?;
        self.put(&id, "packedlength", "", &part.length.to_string())?;
        self.put(&id, "packedradius", "", &part.radius.to_string())?;
        self.put(&id, "overridecg", "", &part.cg.min(part.length).to_string())?;
        self.put(
            &id,
            "comment",
            "",
            &escape(&format!("{STEP_TAG}{} | axis={}", part.path, part.axis)),
        )?;
        Ok(id)
    }

    /// Text of a child element of a part, such as a parachute's
    /// `linematerial`.
    pub fn child_text(&self, id: &str, element: &str) -> Option<String> {
        let (range, _) = self.element(id).ok()?;
        let doc = self.doc().ok()?;
        let node = doc.descendants().find(|n| n.range() == range)?;
        node.children()
            .find(|c| c.has_tag_name(element))
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    }

    /// The STEP file and axis of a part added by [`OrkFile::add_step_part`].
    pub fn step_source(&self, id: &str) -> Option<(String, String)> {
        let (range, _) = self.element(id).ok()?;
        let doc = self.doc().ok()?;
        let node = doc.descendants().find(|n| n.range() == range)?;
        let text = node
            .children()
            .find(|c| c.has_tag_name("comment"))?
            .text()?
            .trim()
            .to_string();
        let rest = text
            .strip_prefix(STEP_TAG)
            .or_else(|| text.strip_prefix(OLD_STEP_TAG))?;
        let (path, axis) = rest.rsplit_once(" | axis=")?;
        Some((path.to_string(), axis.trim().to_string()))
    }

    /// Move a part one place forward (`-1`, towards the nose) or aft (`1`)
    /// among its siblings. For nose cones, body tubes and transitions this
    /// is how they are positioned: they follow each other in order.
    pub fn move_part(&mut self, id: &str, dir: i32) -> Result<(), String> {
        let (range, _) = self.element(id)?;
        let (a, b) = {
            let doc = self.doc()?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found");
            let sib = if dir < 0 {
                node.prev_sibling_element()
            } else {
                node.next_sibling_element()
            }
            .ok_or(if dir < 0 {
                "already the first part here"
            } else {
                "already the last part here"
            })?;
            if dir < 0 {
                (sib.range(), node.range())
            } else {
                (node.range(), sib.range())
            }
        };
        // Swap the two elements, keeping what lies between them.
        let s = self.xml();
        let swapped = format!(
            "{}{}{}{}{}",
            &s[..a.start],
            &s[b.clone()],
            &s[a.end..b.start],
            &s[a.clone()],
            &s[b.end..]
        );
        self.replace_xml(swapped)
    }

    /// Put a part back to the size it gets when added, worked out from the
    /// tube it sits in (name, material and position stay). A parachute is
    /// sized for about 5 m/s descent with the rocket's dry mass.
    pub fn reset_size(&mut self, id: &str) -> Result<(), String> {
        let design = self.design().map_err(|e| e.to_string())?;
        let (kind, parent_id) = {
            let (range, kind) = self.element(id)?;
            let doc = self.doc()?;
            let node = doc
                .descendants()
                .find(|n| n.range() == range)
                .expect("found");
            let parent = node
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| {
                    p.children()
                        .find(|c| c.has_tag_name("id"))
                        .and_then(|c| c.text())
                        .map(|t| t.trim().to_string())
                })
                .ok_or("part without a parent")?;
            (kind, parent)
        };
        if kind == "masscomponent" || kind == "stage" {
            return Err("this part has no recommended size; set its mass and size".into());
        }
        let (r, ri) = self.parent_radii(&design, &parent_id);
        let fresh = part_xml(&kind, r, ri, None)?;
        let doc = roxmltree::Document::parse(&fresh).map_err(|e| e.to_string())?;
        let root = doc.root_element();
        const SIZE: &[&str] = &[
            "length",
            "thickness",
            "radius",
            "outerradius",
            "innerradius",
            "aftradius",
            "foreradius",
            "aftshoulderradius",
            "aftshoulderlength",
            "aftshoulderthickness",
            "rootchord",
            "tipchord",
            "sweeplength",
            "height",
            "packedlength",
            "packedradius",
            "cordlength",
            "diameter",
            "linelength",
            "striplength",
            "stripwidth",
            "outerdiameter",
            "innerdiameter",
            "baseheight",
            "flangeheight",
        ];
        for e in root.children().filter(|e| e.is_element()) {
            let name = e.tag_name().name();
            if !SIZE.contains(&name) {
                continue;
            }
            let attrs: String = e
                .attributes()
                .map(|a| format!(" {}=\"{}\"", a.name(), escape(a.value())))
                .collect();
            self.put(id, name, &attrs, &escape(e.text().unwrap_or("")))?;
        }
        let tabbed = self
            .child_text(id, "tabheight")
            .and_then(|t| t.parse::<f64>().ok())
            .is_some_and(|h| h > 0.0);
        if tabbed {
            // Tabs follow the new root chord.
            self.set_fin_tabs(id, true)?;
        }
        if kind == "parachute" {
            let d = recommended_chute_diameter(&design, 1.5, 5.0);
            self.put(id, "diameter", "", &format!("{d:.3}"))?;
            self.put(id, "linelength", "", &format!("{d:.3}"))?;
        }
        Ok(())
    }

    /// Outside and inside radius of the part with id `parent_id`.
    fn parent_radii(&self, design: &crate::design::Design, parent_id: &str) -> (f64, f64) {
        use crate::design::Geometry;
        design
            .components
            .iter()
            .find(|c| c.id == parent_id)
            .and_then(|c| match &c.geometry {
                Geometry::Tube {
                    outer_radius,
                    thickness,
                } => Some((*outer_radius, outer_radius - thickness)),
                Geometry::NoseCone {
                    aft_radius,
                    thickness,
                    ..
                }
                | Geometry::Transition {
                    aft_radius,
                    thickness,
                    ..
                } => Some((*aft_radius, aft_radius - thickness)),
                _ => None,
            })
            .unwrap_or((design.max_radius(), 0.0))
    }

    /// Through-the-wall fin tabs: tabs as long as the root chord that run
    /// from the body tube wall down to the motor mount tube behind the fins,
    /// as OpenRocket stores them. `on = false` removes the tabs.
    /// Sizes, shape, material and mass of a catalogue part, as
    /// OpenRocket applies a component preset. Returns what was set, for
    /// the undo note and the user.
    pub fn apply_preset(&mut self, id: &str, p: &crate::presets::Preset) -> Result<(), String> {
        let (_, kind) = self.element(id)?;
        if !p.fits_kind(&kind) {
            return Err(format!("a {} preset does not fit a {kind}", p.kind));
        }
        let num = |v: f64| format!("{v}");
        let half = |k: &str| p.get(k).map(|d| d / 2.0);
        let mut set: Vec<(&str, String)> = Vec::new();
        let wall = |od: Option<f64>, id_: Option<f64>| match (od, id_) {
            (Some(o), Some(i)) if o > i => Some((o - i) / 2.0),
            _ => None,
        };
        match kind.as_str() {
            "bodytube" | "innertube" | "tubecoupler" | "launchlug" => {
                let r = half("outsidediameter").ok_or("the part has no outside diameter")?;
                let key = if matches!(kind.as_str(), "bodytube" | "launchlug") {
                    "radius"
                } else {
                    "outerradius"
                };
                set.push((key, num(r)));
                if let Some(t) = wall(p.get("outsidediameter"), p.get("insidediameter")) {
                    set.push(("thickness", num(t)));
                }
                if let Some(l) = p.get("length") {
                    set.push(("length", num(l)));
                }
            }
            "centeringring" | "bulkhead" | "engineblock" => {
                let r = half("outsidediameter").ok_or("the part has no outside diameter")?;
                set.push(("outerradius", num(r)));
                if kind != "bulkhead" {
                    set.push(("innerradius", num(half("insidediameter").unwrap_or(0.0))));
                }
                if let Some(l) = p.get("length").or(p.get("thickness")) {
                    set.push(("length", num(l)));
                }
            }
            "nosecone" | "transition" => {
                if let Some(sh) = &p.shape {
                    if crate::orkedit::SHAPES.contains(&sh.as_str()) {
                        set.push(("shape", sh.clone()));
                    }
                }
                if kind == "nosecone" {
                    let r = half("outsidediameter").ok_or("the nose has no outside diameter")?;
                    set.push(("aftradius", num(r)));
                    if let (Some(d), Some(l)) = (half("shoulderdiameter"), p.get("shoulderlength"))
                    {
                        set.push(("aftshoulderradius", num(d)));
                        set.push(("aftshoulderlength", num(l)));
                    }
                } else {
                    let fore =
                        half("foreoutsidediameter").ok_or("the transition has no fore diameter")?;
                    let aft =
                        half("aftoutsidediameter").ok_or("the transition has no aft diameter")?;
                    set.push(("foreradius", num(fore)));
                    set.push(("aftradius", num(aft)));
                    for end in ["fore", "aft"] {
                        if let (Some(d), Some(l)) = (
                            half(&format!("{end}shoulderdiameter")),
                            p.get(&format!("{end}shoulderlength")),
                        ) {
                            set.push((
                                if end == "fore" {
                                    "foreshoulderradius"
                                } else {
                                    "aftshoulderradius"
                                },
                                num(d),
                            ));
                            set.push((
                                if end == "fore" {
                                    "foreshoulderlength"
                                } else {
                                    "aftshoulderlength"
                                },
                                num(l),
                            ));
                        }
                    }
                }
                if let Some(l) = p.get("length") {
                    set.push(("length", num(l)));
                }
                if p.filled {
                    set.push(("thickness", "filled".into()));
                } else if let Some(t) = p.get("thickness") {
                    set.push(("thickness", num(t)));
                }
            }
            "parachute" => {
                let d = p.get("diameter").ok_or("the parachute has no diameter")?;
                set.push(("diameter", num(d)));
                if let Some(cd) = p.get("dragcoefficient") {
                    set.push(("cd", num(cd)));
                }
                if let Some(n) = p.get("linecount") {
                    set.push(("linecount", format!("{}", n.round() as i64)));
                }
                if let Some(l) = p.get("linelength") {
                    set.push(("linelength", num(l)));
                }
                if let Some(l) = p.get("packedlength") {
                    set.push(("packedlength", num(l)));
                }
                if let Some(d) = half("packeddiameter") {
                    set.push(("packedradius", num(d)));
                }
            }
            "streamer" => {
                if let Some(l) = p.get("length") {
                    set.push(("striplength", num(l)));
                }
                if let Some(w) = p.get("width") {
                    set.push(("stripwidth", num(w)));
                }
            }
            k => return Err(format!("no catalogue parts for a {k}")),
        }
        for (k, v) in &set {
            self.put(id, k, "", v)?;
        }
        // Material: bulk densities are set; cloth and cord keep the file's
        // density per area or length when the catalogue gives none of that type.
        if let Some((name, density, ty)) = &p.material {
            let d = if ty == "bulk" { *density } else { None };
            let _ = self.set_material(id, name, d);
        }
        // The maker's weighed mass stands in for the computed one.
        match p.get("mass") {
            Some(m) if m > 0.0 => self.put(id, "overridemass", "", &num(m))?,
            _ => {
                let _ = self.unset(id, "overridemass");
            }
        }
        let tag = format!(
            " type=\"{}\" manufacturer=\"{}\" partno=\"{}\"",
            p.kind,
            escape_attr(&p.manufacturer),
            escape_attr(&p.part_number)
        );
        self.put(id, "preset", &tag, "")?;
        Ok(())
    }

    /// Gives a fin set a freeform outline: points (m) from the root's
    /// leading edge (0, 0) round to the root's trailing edge (chord, 0),
    /// y outward from the body. Trapezoidal and elliptical fin sets become
    /// freeform fin sets, as OpenRocket's "Convert to freeform" does.
    pub fn set_fin_points(&mut self, id: &str, points: &[[f64; 2]]) -> Result<(), String> {
        let n = points.len();
        if n < 3 {
            return Err("a fin needs at least three points".into());
        }
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("fin points must be numbers".into());
        }
        if points[0] != [0.0, 0.0] {
            return Err("the first point is the root's leading edge, at (0, 0)".into());
        }
        let last = points[n - 1];
        if last[1] != 0.0 || last[0] <= 0.0 {
            return Err(
                "the last point is the root's trailing edge, on the body behind the first".into(),
            );
        }
        if points[1..n - 1].iter().any(|p| p[1] <= 0.0) {
            return Err("points between the root's ends must stand out from the body".into());
        }
        // Edges must not cross (the outline is one simple polygon).
        let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]| {
            let o = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
                (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
            };
            o(a, b, c) * o(a, b, d) < 0.0 && o(c, d, a) * o(c, d, b) < 0.0
        };
        for i in 0..n {
            for j in i + 2..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                let (a, b) = (points[i], points[(i + 1) % n]);
                let (c, d) = (points[j], points[(j + 1) % n]);
                if cross(a, b, c, d) {
                    return Err("the fin's edges cross each other".into());
                }
            }
        }
        let (range, kind) = self.element(id)?;
        if !matches!(
            kind.as_str(),
            "trapezoidfinset" | "ellipticalfinset" | "freeformfinset"
        ) {
            return Err("only fin sets have a fin outline".into());
        }
        if kind != "freeformfinset" {
            // Rename the element and drop the old shape's own properties.
            let mut el = self.xml()[range.clone()].to_string();
            el.replace_range(1..1 + kind.len(), "freeformfinset");
            let close = format!("</{kind}>");
            let at = el.rfind(&close).ok_or("unclosed fin set")?;
            el.replace_range(at..at + close.len(), "</freeformfinset>");
            for tag in [
                "rootchord",
                "tipchord",
                "sweeplength",
                "sweepangle",
                "height",
                "tipshape",
            ] {
                let re_open = format!("<{tag}>");
                let re_close = format!("</{tag}>");
                // Only the fin set's own children: before its first <subcomponents>.
                let limit = el.find("<subcomponents>").unwrap_or(el.len());
                if let Some(a) = el[..limit].find(&re_open) {
                    if let Some(b) = el[a..].find(&re_close) {
                        let mut end = a + b + re_close.len();
                        // Take the line break and indent with it.
                        let rest = &el[end..];
                        end += rest.len() - rest.trim_start().len();
                        el.replace_range(a..end, "");
                    }
                }
            }
            let mut all = self.xml().to_string();
            all.replace_range(range, &el);
            self.replace_xml(all)?;
        }
        let pts: String = points
            .iter()
            .map(|p| format!("<point x=\"{}\" y=\"{}\"/>", p[0], p[1]))
            .collect();
        self.put(id, "finpoints", "", &pts)
    }

    pub fn set_fin_tabs(&mut self, id: &str, on: bool) -> Result<(), String> {
        use crate::design::Geometry;
        let design = self.design().map_err(|e| e.to_string())?;
        let ci = design
            .components
            .iter()
            .position(|c| c.id == id)
            .ok_or("no such part")?;
        let fins = &design.components[ci];
        if !matches!(fins.geometry, Geometry::FinSet { .. }) {
            return Err("only fin sets have tabs".into());
        }
        if !on {
            self.put(id, "tabheight", "", "0.0")?;
            self.put(id, "tablength", "", "0.0")?;
            return Ok(());
        }
        let body = fins.parent.ok_or("the fins are not on a tube")?;
        let inner = match design.components[body].geometry {
            Geometry::Tube {
                outer_radius,
                thickness,
            } => outer_radius - thickness,
            _ => return Err("fin tabs need the fins on a body tube".into()),
        };
        // The motor mount (inner tube) in the same body tube that overlaps the fins.
        let (a0, a1) = (fins.x, fins.x + fins.length);
        let mount = design
            .components
            .iter()
            .filter(|c| c.parent == Some(body) && c.kind == "innertube")
            .filter(|c| c.x < a1 && c.x + c.length > a0)
            .filter_map(|c| match c.geometry {
                Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                _ => None,
            })
            .fold(None, |m: Option<f64>, r| Some(m.map_or(r, |m| m.max(r))));
        let mount = mount.ok_or(
            "there is no motor mount tube behind the fins: add one inside the body tube first",
        )?;
        let height = inner - mount;
        if height <= 0.0 {
            return Err("the motor mount fills the body tube; there is no room for tabs".into());
        }
        // Tab as long as the root chord, but not past either end of the mount.
        let overlap = design
            .components
            .iter()
            .filter(|c| c.parent == Some(body) && c.kind == "innertube")
            .map(|c| (c.x.max(a0), (c.x + c.length).min(a1)))
            .filter(|(s, e)| e > s)
            .fold((a1, a0), |(s, e), (cs, ce)| (s.min(cs), e.max(ce)));
        let len = (overlap.1 - overlap.0).max(0.0);
        let mid_off = 0.5 * (overlap.0 + overlap.1) - 0.5 * (a0 + a1);
        self.put(id, "tabheight", "", &format!("{height}"))?;
        self.put(id, "tablength", "", &format!("{len}"))?;
        self.put(
            id,
            "tabposition",
            " relativeto=\"center\"",
            &format!("{mid_off}"),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_of(f: &OrkFile, kind: &str) -> String {
        f.design()
            .unwrap()
            .components
            .iter()
            .find(|c| c.kind == kind)
            .unwrap()
            .id
            .clone()
    }

    #[test]
    fn catalogue_parts_set_sizes_material_and_mass() {
        use crate::presets::catalogue;
        let mut f = OrkFile::new_rocket("T");
        let nose = id_of(&f, "nosecone");
        let p = catalogue()
            .iter()
            .find(|p| p.part_number == "BNC-20AM")
            .unwrap();
        f.apply_preset(&nose, p).unwrap();
        let d = f.design().unwrap();
        let c = d.components.iter().find(|c| c.id == nose).unwrap();
        assert!((c.mass - p.get("mass").unwrap()).abs() < 1e-9);
        assert!((c.length - 0.0508).abs() < 1e-9);
        assert_eq!(c.material.as_ref().unwrap().name, "Balsa");
        assert!(f.xml().contains("partno=\"BNC-20AM\""));
        // A body tube preset on the airframe tube.
        let tube = id_of(&f, "bodytube");
        let bt = catalogue()
            .iter()
            .find(|p| p.kind == "bodytube" && p.get("insidediameter").is_some())
            .unwrap();
        f.apply_preset(&tube, bt).unwrap();
        let d = f.design().unwrap();
        let c = d.components.iter().find(|c| c.id == tube).unwrap();
        match c.geometry {
            crate::design::Geometry::Tube {
                outer_radius,
                thickness,
            } => {
                assert!((outer_radius * 2.0 - bt.get("outsidediameter").unwrap()).abs() < 1e-9);
                let wall =
                    (bt.get("outsidediameter").unwrap() - bt.get("insidediameter").unwrap()) / 2.0;
                assert!((thickness - wall).abs() < 1e-9);
            }
            _ => panic!(),
        }
        // Applied twice: one preset tag.
        f.apply_preset(&tube, bt).unwrap();
        assert_eq!(f.xml().matches("<preset ").count(), 2);
        // A parachute preset does not fit a body tube.
        let chute = catalogue().iter().find(|p| p.kind == "parachute").unwrap();
        assert!(f.apply_preset(&tube, chute).is_err());
    }

    #[test]
    fn trapezoid_fins_become_freeform_with_the_new_outline() {
        let mut f = OrkFile::new_rocket("T");
        let id = id_of(&f, "trapezoidfinset");
        let pts = [
            [0.0, 0.0],
            [0.03, 0.05],
            [0.06, 0.055],
            [0.08, 0.02],
            [0.07, 0.0],
        ];
        f.set_fin_points(&id, &pts).unwrap();
        assert!(!f.xml().contains("<trapezoidfinset>"));
        let d = f.design().unwrap();
        let c = d.components.iter().find(|c| c.id == id).unwrap();
        match &c.geometry {
            crate::design::Geometry::FinSet {
                shape: crate::design::FinShape::Freeform { points },
                ..
            } => {
                assert_eq!(points.as_slice(), &pts);
            }
            g => panic!("not freeform: {g:?}"),
        }
        assert!((c.length - 0.07).abs() < 1e-12);
        // Bad outlines are refused and change nothing.
        let before = f.xml().to_string();
        assert!(f
            .set_fin_points(&id, &[[0.0, 0.0], [0.05, 0.05], [0.0, 0.05], [0.05, 0.0]])
            .is_err());
        assert!(f.set_fin_points(&id, &[[0.0, 0.0], [0.05, 0.0]]).is_err());
        assert_eq!(f.xml(), before);
        // Edited again in place.
        f.set_fin_points(&id, &[[0.0, 0.0], [0.02, 0.04], [0.05, 0.0]])
            .unwrap();
        assert_eq!(f.xml().matches("<finpoints>").count(), 1);
    }

    #[test]
    fn parts_reorder_reset_and_get_fin_tabs() {
        let mut f = OrkFile::new_rocket("T");
        // Reorder: the body tube moves in front of the nose cone and back.
        let body = id_of(&f, "bodytube");
        let order = |f: &OrkFile| -> Vec<String> {
            let d = f.design().unwrap();
            d.components
                .iter()
                .filter(|c| c.parent.is_none())
                .map(|c| c.kind.clone())
                .collect()
        };
        assert_eq!(order(&f), ["nosecone", "bodytube"]);
        f.move_part(&body, -1).unwrap();
        assert_eq!(order(&f), ["bodytube", "nosecone"]);
        assert!(f.move_part(&body, -1).is_err());
        f.move_part(&body, 1).unwrap();
        assert_eq!(order(&f), ["nosecone", "bodytube"]);
        // Reset: fins edited, then back to the size they were added at.
        let fins = id_of(&f, "trapezoidfinset");
        f.set(&fins, "rootchord", "0.5").unwrap();
        f.reset_size(&fins).unwrap();
        let rc: f64 = f.child_text(&fins, "rootchord").unwrap().parse().unwrap();
        assert!((rc - 0.033 * 4.2).abs() < 1e-9, "{rc}");
        // Parachute: sized for 5 m/s with the dry mass.
        let chute = id_of(&f, "parachute");
        f.reset_size(&chute).unwrap();
        let d: f64 = f.child_text(&chute, "diameter").unwrap().parse().unwrap();
        let want = recommended_chute_diameter(&f.design().unwrap(), 1.5, 5.0);
        assert!((d - want).abs() < 0.026 && d > 0.3 && d < 1.5, "{d}");
        // Tabs reach from the body wall to the motor mount and add mass.
        let before = f
            .design()
            .unwrap()
            .components
            .iter()
            .find(|c| c.id == fins)
            .unwrap()
            .mass;
        f.set_fin_tabs(&fins, true).unwrap();
        let d = f.design().unwrap();
        let tube = |k: &str| d.components.iter().find(|c| c.kind == k).unwrap();
        let (ro_b, t_b, ro_m) = match (&tube("bodytube").geometry, &tube("innertube").geometry) {
            (
                crate::design::Geometry::Tube {
                    outer_radius: a,
                    thickness: b,
                },
                crate::design::Geometry::Tube {
                    outer_radius: c, ..
                },
            ) => (*a, *b, *c),
            _ => unreachable!(),
        };
        let h: f64 = f.child_text(&fins, "tabheight").unwrap().parse().unwrap();
        assert!((h - (ro_b - t_b - ro_m)).abs() < 1e-9);
        assert!(d.components.iter().find(|c| c.id == fins).unwrap().mass > before);
        f.set_fin_tabs(&fins, false).unwrap();
        assert!(
            (f.design()
                .unwrap()
                .components
                .iter()
                .find(|c| c.id == fins)
                .unwrap()
                .mass
                - before)
                .abs()
                < 1e-12
        );
    }
    use crate::design::Geometry;

    #[test]
    fn ids_are_uuids_and_differ() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
    }

    #[test]
    fn starter_rocket_reads_as_a_complete_design() {
        let f = OrkFile::new_rocket("Test");
        let d = f.design().unwrap();
        assert_eq!(d.name, "Test");
        let kinds: Vec<&str> = d.components.iter().map(|c| c.kind.as_str()).collect();
        for k in [
            "nosecone",
            "bodytube",
            "trapezoidfinset",
            "innertube",
            "centeringring",
            "parachute",
            "shockcord",
            "railbutton",
        ] {
            assert!(kinds.contains(&k), "{k} missing: {kinds:?}");
        }
        // Centering rings take the body's inside and the motor tube's outside.
        let ring = d
            .components
            .iter()
            .find(|c| c.kind == "centeringring")
            .unwrap();
        match ring.geometry {
            Geometry::Ring {
                outer_radius,
                inner_radius,
            } => {
                assert!((outer_radius - 0.0315).abs() < 1e-9, "{outer_radius}");
                assert!((inner_radius - 0.0201).abs() < 1e-9, "{inner_radius}");
            }
            _ => panic!(),
        }
        assert_eq!(d.motor_mounts.len(), 1);
        assert!((d.length() - 1.03).abs() < 1e-9);
    }

    #[test]
    fn parts_are_added_sized_to_their_parent_placed_and_removed() {
        let mut f = OrkFile::new_rocket("T");
        let d = f.design().unwrap();
        let body = d
            .components
            .iter()
            .find(|c| c.kind == "bodytube")
            .unwrap()
            .id
            .clone();
        let stage = d.stages[0].id.clone();
        let n0 = d.components.len();
        let bolt = f
            .add_part(
                &body,
                "masscomponent",
                Some("Eye bolt, 1/4 in forged, with nut and washer"),
            )
            .unwrap();
        let tube = f.add_part(&stage, "bodytube", None).unwrap();
        let fins = f.add_part(&tube, "trapezoidfinset", None).unwrap();
        let d = f.design().unwrap();
        assert_eq!(d.components.len(), n0 + 3);
        let by = |id: &str| d.components.iter().find(|c| c.id == id).unwrap();
        assert!(by(&bolt).name.starts_with("Eye bolt"));
        // The new body tube follows the first, at the same radius (auto).
        let first = d.components.iter().find(|c| c.kind == "bodytube").unwrap();
        assert!((by(&tube).x - (first.x + first.length)).abs() < 1e-9);
        assert!(by(&fins).x > by(&tube).x);
        // A body tube can't go inside a body tube.
        assert!(f.add_part(&body, "bodytube", None).is_err());
        // Placing: 0.1 m below the top of the body tube.
        f.set_position(&bolt, "top", 0.1).unwrap();
        let d = f.design().unwrap();
        let b = d.components.iter().find(|c| c.id == bolt).unwrap();
        let first = d.components.iter().find(|c| c.kind == "bodytube").unwrap();
        assert!((b.x - (first.x + 0.1)).abs() < 1e-9);
        f.remove_part(&tube).unwrap();
        let d = f.design().unwrap();
        assert_eq!(d.components.len(), n0 + 1);
    }

    #[test]
    fn motor_goes_in_the_mount_for_the_default_configuration() {
        let mut f = OrkFile::new_rocket("T");
        let d = f.design().unwrap();
        let mmt = d
            .components
            .iter()
            .find(|c| c.kind == "innertube")
            .unwrap()
            .id
            .clone();
        f.set_motor(&mmt, "AeroTech", "H128W", 0.029, 0.194, Some(10.0))
            .unwrap();
        let d = f.design().unwrap();
        let cfg = d.default_config.clone().unwrap();
        let m = &d.motor_mounts[0].motors[&cfg];
        assert_eq!(m.designation, "H128W");
        assert_eq!(m.delay, Some(10.0));
        // Choosing another replaces it.
        f.set_motor(&mmt, "AeroTech", "I211W", 0.038, 0.248, None)
            .unwrap();
        let d = f.design().unwrap();
        assert_eq!(d.motor_mounts[0].motors.len(), 1);
        assert_eq!(d.motor_mounts[0].motors[&cfg].designation, "I211W");
    }

    #[test]
    fn a_step_part_keeps_its_mass_cg_and_file() {
        let mut f = OrkFile::new_rocket("T");
        let d = f.design().unwrap();
        let body = d
            .components
            .iter()
            .find(|c| c.kind == "bodytube")
            .unwrap()
            .id
            .clone();
        let part = StepPart {
            path: "C:\\cad\\av bay sled.step".into(),
            axis: "-z".into(),
            mass: 0.042,
            length: 0.12,
            radius: 0.03,
            cg: 0.05,
        };
        let id = f.add_step_part(&body, "Av bay sled", &part).unwrap();
        let d = f.design().unwrap();
        let c = d.components.iter().find(|c| c.id == id).unwrap();
        assert_eq!(c.kind, "masscomponent");
        assert_eq!(c.name, "Av bay sled");
        assert!((c.mass - 0.042).abs() < 1e-12);
        assert!((c.cg - 0.05).abs() < 1e-12, "cg {}", c.cg);
        assert!((c.length - 0.12).abs() < 1e-12);
        assert_eq!(
            f.step_source(&id),
            Some(("C:\\cad\\av bay sled.step".to_string(), "-z".to_string()))
        );
        assert!(f.step_source(&body).is_none());
        // A file saved before the app was called RocketCooker.
        let old = f.xml().replace(STEP_TAG, OLD_STEP_TAG);
        assert!(old.contains("newrocket STEP part: "));
        let old = OrkFile::open(old.as_bytes()).unwrap();
        assert_eq!(old.step_source(&id), f.step_source(&id));
    }
}

/// Elements holding a length, in components (scaled by [`OrkFile::scale`]).
const LENGTHS: &[&str] = &[
    "length",
    "position",
    "axialoffset",
    "radialposition",
    "radiusoffset",
    "thickness",
    "radius",
    "outerradius",
    "innerradius",
    "aftradius",
    "foreradius",
    "aftshoulderradius",
    "aftshoulderlength",
    "aftshoulderthickness",
    "foreshoulderradius",
    "foreshoulderlength",
    "foreshoulderthickness",
    "packedlength",
    "packedradius",
    "linelength",
    "diameter",
    "instanceseparation",
    "rootchord",
    "tipchord",
    "sweeplength",
    "height",
    "filletradius",
    "tabheight",
    "tablength",
    "tabposition",
    "cordlength",
    "overridecg",
    "overhang",
    "striplength",
    "stripwidth",
    "outerdiameter",
    "innerdiameter",
    "baseheight",
    "flangeheight",
    "screwheight",
];

impl OrkFile {
    /// Scales every part's dimensions and positions by `factor`, as
    /// OpenRocket's Scale does. Motors keep their size (motor mounts are
    /// scaled, so pick motors again if they no longer fit); mass overrides
    /// stay as they are; stored flights are dropped so they are flown again.
    pub fn scale(&mut self, factor: f64) -> Result<(), String> {
        if !(factor.is_finite() && (0.05..=20.0).contains(&factor)) {
            return Err("Scale by a factor between 0.05 and 20.".into());
        }
        let num = |v: f64| format!("{}", (v * factor * 1e9).round() / 1e9);
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        {
            let doc = self.doc()?;
            let rocket = doc
                .descendants()
                .find(|n| n.has_tag_name("rocket"))
                .ok_or("no rocket in the file")?;
            let in_motor = |n: roxmltree::Node| {
                n.ancestors()
                    .any(|a| a.has_tag_name("motor") || a.has_tag_name("motorconfiguration"))
            };
            for n in rocket.descendants().filter(|n| n.is_element()) {
                if in_motor(n) {
                    continue;
                }
                let tag = n.tag_name().name();
                let attrs: String = n
                    .attributes()
                    .map(|a| format!(" {}=\"{}\"", a.name(), escape(a.value())))
                    .collect();
                if tag == "point" {
                    let (Some(x), Some(y)) = (
                        n.attribute("x").and_then(|v| v.parse::<f64>().ok()),
                        n.attribute("y").and_then(|v| v.parse::<f64>().ok()),
                    ) else {
                        continue;
                    };
                    edits.push((
                        n.range(),
                        format!("<point x=\"{}\" y=\"{}\"/>", num(x), num(y)),
                    ));
                    continue;
                }
                if !LENGTHS.contains(&tag) || n.children().any(|c| c.is_element()) {
                    continue;
                }
                let text = n.text().unwrap_or("").trim();
                let new = if let Some(rest) = text.strip_prefix("auto") {
                    match rest.trim().parse::<f64>() {
                        Ok(v) => format!("auto {}", num(v)),
                        Err(_) => continue,
                    }
                } else {
                    match text.parse::<f64>() {
                        Ok(v) => num(v),
                        Err(_) => continue,
                    }
                };
                edits.push((n.range(), format!("<{tag}{attrs}>{new}</{tag}>")));
            }
            for fd in doc.descendants().filter(|n| n.has_tag_name("flightdata")) {
                edits.push((fd.range(), String::new()));
            }
        }
        edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
        let mut s = self.xml().to_string();
        for (r, t) in edits {
            s.replace_range(r, &t);
        }
        self.replace_xml(s)
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn scaling_doubles_sizes_and_positions_but_not_motors() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../validation/openrocket/examples/Dual parachute deployment.ork"
        );
        let before = crate::ork::read_file(std::path::Path::new(path)).unwrap();
        let mut f = OrkFile::open_path(std::path::Path::new(path)).unwrap();
        f.scale(2.0).unwrap();
        let after = f.design().unwrap();
        assert!((after.length() - 2.0 * before.length()).abs() < 1e-9);
        assert!((after.max_radius() - 2.0 * before.max_radius()).abs() < 1e-9);
        for (a, b) in after.components.iter().zip(&before.components) {
            assert!((a.x - 2.0 * b.x).abs() < 1e-9, "{}", a.name);
        }
        let motor =
            |d: &crate::design::Design| d.motor_mounts[0].motors.values().next().unwrap().diameter;
        assert_eq!(motor(&after), motor(&before));
        assert!(after.simulations.iter().all(|s| s.branches.is_empty()));
        assert!(f.scale(0.0).is_err());
    }
}

impl OrkFile {
    /// Adds a flight: a new flight configuration copied from simulation
    /// `from`'s (its motors, ignition, deployment and separation settings)
    /// and a simulation of it with the same launch site. Returns the new
    /// configuration's id.
    pub fn add_flight(&mut self, name: &str, from: usize) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the flight a name.".into());
        }
        if self
            .design()
            .map_err(|e| e.to_string())?
            .simulations
            .is_empty()
        {
            self.set_launch_site(&crate::orkedit::LaunchSite::of(None))?;
        }
        let id = new_id();
        let mut edits: Vec<(usize, String)> = Vec::new();
        {
            let doc = self.doc()?;
            let sims: Vec<_> = doc
                .descendants()
                .filter(|n| {
                    n.has_tag_name("simulation")
                        && n.parent().is_some_and(|p| p.has_tag_name("simulations"))
                })
                .collect();
            let sim = sims.get(from).or(sims.first()).ok_or("no flight to copy")?;
            let rocket = doc
                .descendants()
                .find(|n| n.has_tag_name("rocket"))
                .ok_or("no rocket in the file")?;
            let src = sim
                .descendants()
                .find(|n| n.has_tag_name("configid"))
                .and_then(|n| n.text())
                .map(|t| t.trim().to_string())
                .or_else(|| {
                    rocket
                        .children()
                        .find(|c| {
                            c.has_tag_name("motorconfiguration")
                                && c.attribute("default") == Some("true")
                        })
                        .and_then(|c| c.attribute("configid"))
                        .map(str::to_string)
                });
            let xml = self.xml();
            let retag = |text: &str, src: &str| {
                text.replace(
                    &format!("configid=\"{src}\""),
                    &format!("configid=\"{id}\""),
                )
                .replace(" default=\"true\"", "")
            };
            match &src {
                Some(src) => {
                    // Every per-configuration element of the source, copied.
                    for n in rocket
                        .descendants()
                        .filter(|n| n.is_element() && n.attribute("configid") == Some(src.as_str()))
                    {
                        let r = n.range();
                        edits.push((r.end, retag(&xml[r.clone()], src)));
                    }
                }
                None => {
                    let at = rocket
                        .children()
                        .find(|c| c.has_tag_name("id"))
                        .map(|c| c.range().end)
                        .ok_or("rocket without an id")?;
                    edits.push((at, format!("<motorconfiguration configid=\"{id}\"><stage number=\"0\" active=\"true\"/></motorconfiguration>")));
                }
            }
            // The simulation, renamed, on the new configuration, unflown.
            let mut copy = xml[sim.range()].to_string();
            if let Some(fd) = sim.children().find(|c| c.has_tag_name("flightdata")) {
                let (a, b) = (
                    fd.range().start - sim.range().start,
                    fd.range().end - sim.range().start,
                );
                copy.replace_range(a..b, "");
            }
            if let Some(n) = sim.children().find(|c| c.has_tag_name("name")) {
                let old = &xml[n.range()];
                copy = copy.replacen(old, &format!("<name>{}</name>", escape(name)), 1);
            }
            copy = match &src {
                Some(src) => copy.replacen(
                    &format!("<configid>{src}</configid>"),
                    &format!("<configid>{id}</configid>"),
                    1,
                ),
                None => copy.replacen(
                    "<conditions>",
                    &format!("<conditions><configid>{id}</configid>"),
                    1,
                ),
            };
            let copy = copy
                .replacen("status=\"loaded\"", "status=\"outdated\"", 1)
                .replacen("status=\"uptodate\"", "status=\"outdated\"", 1);
            edits.push((sims.last().expect("one at least").range().end, copy));
        }
        edits.sort_by_key(|e| std::cmp::Reverse(e.0));
        let mut s = self.xml().to_string();
        for (at, t) in edits {
            s.insert_str(at, &t);
        }
        self.replace_xml(s)?;
        Ok(id)
    }

    /// Renames simulation `index`.
    pub fn rename_flight(&mut self, index: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the flight a name.".into());
        }
        let r = {
            let doc = self.doc()?;
            let sim = doc
                .descendants()
                .filter(|n| {
                    n.has_tag_name("simulation")
                        && n.parent().is_some_and(|p| p.has_tag_name("simulations"))
                })
                .nth(index)
                .ok_or("no such flight")?;
            sim.children()
                .find(|c| c.has_tag_name("name"))
                .map(|c| c.range())
                .ok_or("flight without a name")?
        };
        let mut s = self.xml().to_string();
        s.replace_range(r, &format!("<name>{}</name>", escape(name)));
        self.replace_xml(s)
    }

    /// Sets a simulation's in-flight control: every extension it has, as
    /// OpenRocket stores them. They are tried first, so a script with a
    /// mistake is refused. Its stored flight no longer applies and is dropped.
    pub fn set_extensions(
        &mut self,
        index: usize,
        extensions: &[crate::design::Extension],
    ) -> Result<(), String> {
        let design = self.design().map_err(|e| e.to_string())?;
        crate::control::Controls::new(&design, extensions)?;
        if design.simulations.is_empty() {
            self.set_launch_site(&crate::orkedit::LaunchSite::of(None))?;
        }
        let mut block = String::new();
        for e in extensions {
            let _ = write!(block, "<extension extensionid=\"{}\">", escape(&e.id));
            for (k, v) in &e.entries {
                // OpenRocket reads each setting by its declared type.
                let kind = match k.as_str() {
                    "script" | "language" | "controlFinName" | "className" => "string",
                    _ if v == "true" || v == "false" => "boolean",
                    _ if v.parse::<f64>().is_ok_and(f64::is_finite) => "number",
                    _ => "string",
                };
                let _ = write!(
                    block,
                    "<entry key=\"{}\" type=\"{kind}\">{}</entry>",
                    escape(k),
                    escape(v)
                );
            }
            block.push_str("</extension>");
        }
        let (range, copy) = {
            let doc = self.doc()?;
            let sim = doc
                .descendants()
                .filter(|n| {
                    n.has_tag_name("simulation")
                        && n.parent().is_some_and(|p| p.has_tag_name("simulations"))
                })
                .nth(index)
                .ok_or("no such flight")?;
            let at = sim.range().start;
            let mut copy = self.xml()[sim.range()].to_string();
            let conditions = sim
                .children()
                .find(|c| c.has_tag_name("conditions"))
                .ok_or("flight without launch conditions")?
                .range()
                .end;
            // Back to front, so earlier positions stay right.
            let mut old: Vec<_> = sim
                .children()
                .filter(|c| c.has_tag_name("extension") || c.has_tag_name("flightdata"))
                .map(|c| (c.range(), ""))
                .chain([(conditions..conditions, block.as_str())])
                .collect();
            old.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
            for (r, new) in old {
                copy.replace_range(r.start - at..r.end - at, new);
            }
            let copy = copy
                .replacen("status=\"loaded\"", "status=\"outdated\"", 1)
                .replacen("status=\"uptodate\"", "status=\"outdated\"", 1);
            (sim.range(), copy)
        };
        let mut s = self.xml().to_string();
        s.replace_range(range, &copy);
        self.replace_xml(s)
    }

    /// Removes simulation `index` (its flight configuration stays, as in
    /// OpenRocket). The last flight can't be removed.
    pub fn remove_flight(&mut self, index: usize) -> Result<(), String> {
        let r = {
            let doc = self.doc()?;
            let sims: Vec<_> = doc
                .descendants()
                .filter(|n| {
                    n.has_tag_name("simulation")
                        && n.parent().is_some_and(|p| p.has_tag_name("simulations"))
                })
                .collect();
            if sims.len() < 2 {
                return Err("A design keeps at least one flight.".into());
            }
            sims.get(index).ok_or("no such flight")?.range()
        };
        let mut s = self.xml().to_string();
        s.replace_range(r, "");
        self.replace_xml(s)
    }
}

#[cfg(test)]
mod flight_tests {
    use super::*;

    #[test]
    fn a_new_flight_gets_its_own_motor() {
        let mut f = OrkFile::new_rocket("T");
        let d = f.design().unwrap();
        let mount = d
            .components
            .iter()
            .find(|c| c.kind == "innertube")
            .unwrap()
            .id
            .clone();
        f.set_motor(&mount, "AeroTech", "H128W", 0.029, 0.194, Some(10.0))
            .unwrap();
        let id = f.add_flight("Big motor", 0).unwrap();
        f.set_motor_in(
            &mount,
            "AeroTech",
            "I211W",
            0.029,
            0.229,
            Some(10.0),
            Some(&id),
        )
        .unwrap();
        let d = f.design().unwrap();
        assert_eq!(d.simulations.len(), 2);
        assert_eq!(d.simulations[1].name, "Big motor");
        assert_eq!(d.simulations[1].motor_config.as_deref(), Some(id.as_str()));
        let m = &d.motor_mounts[0].motors;
        assert_eq!(m[&id].designation, "I211W");
        let first = d.simulations[0].motor_config.clone().unwrap();
        assert_eq!(m[&first].designation, "H128W");
        f.rename_flight(1, "I211").unwrap();
        assert_eq!(f.design().unwrap().simulations[1].name, "I211");
        f.remove_flight(1).unwrap();
        assert!(f.remove_flight(0).is_err());
    }
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
