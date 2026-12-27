//! STEP (ISO 10303-21, AP214) export of the rocket's solid parts, for CAD.
//!
//! Bodies of revolution (nose cones, transitions, tubes, couplers, rings,
//! bulkheads) are written as exact B-reps: each edge of the part's section
//! becomes a plane, cylinder or cone, joined at circles. The nose and
//! transition profiles are followed with short cone segments. Fins are
//! prisms of their outline (with any through-the-wall tab), one solid per
//! fin. Recovery gear, masses and rail hardware are not written.
//!
//! The rocket stands nose up: +Z runs from the aft end to the nose tip,
//! with the aft end at Z = 0. Millimetres.

use crate::design::{Component, Design, Geometry};
use std::collections::HashMap;
use std::fmt::Write;

/// What was written and what was left out.
#[derive(Debug, Clone, serde::Serialize)]
pub struct StepExport {
    pub text: String,
    /// Solids written, by part name (a fin set gives one per fin).
    pub solids: Vec<String>,
    /// Parts with no solid shape to write.
    pub skipped: Vec<String>,
}

struct W {
    out: String,
    n: usize,
}

impl W {
    fn add(&mut self, entity: &str) -> usize {
        self.n += 1;
        let _ = writeln!(self.out, "#{}={};", self.n, entity);
        self.n
    }
    fn point(&mut self, p: [f64; 3]) -> usize {
        self.add(&format!(
            "CARTESIAN_POINT('',({},{},{}))",
            num(p[0]),
            num(p[1]),
            num(p[2])
        ))
    }
    fn dir(&mut self, d: [f64; 3]) -> usize {
        self.add(&format!(
            "DIRECTION('',({},{},{}))",
            num(d[0]),
            num(d[1]),
            num(d[2])
        ))
    }
    fn placement(&mut self, at: [f64; 3], axis: [f64; 3], reference: [f64; 3]) -> usize {
        let p = self.point(at);
        let a = self.dir(axis);
        let r = self.dir(reference);
        self.add(&format!("AXIS2_PLACEMENT_3D('',#{p},#{a},#{r})"))
    }
}

/// A STEP real: always with a decimal point.
fn num(v: f64) -> String {
    let v = if v.abs() < 1e-12 { 0.0 } else { v };
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0');
    if s.ends_with('.') {
        format!("{s}0")
    } else {
        s.to_string()
    }
}

fn esc(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .collect::<String>()
        .replace('\\', "\\\\")
        .replace('\'', "''")
}

/// The closed section of a body of revolution in (z, r), counter-clockwise,
/// in millimetres, with points on the axis at r = 0.
fn revolve(w: &mut W, name: &str, section: &[[f64; 2]]) -> Option<usize> {
    // Drop repeated points.
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for p in section {
        let p = [p[0], p[1].max(0.0)];
        if pts
            .last()
            .is_none_or(|q| (q[0] - p[0]).abs() + (q[1] - p[1]).abs() > 1e-6)
        {
            pts.push(p);
        }
    }
    while pts.len() > 2 && {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        (a[0] - b[0]).abs() + (a[1] - b[1]).abs() <= 1e-6
    } {
        pts.pop();
    }
    if pts.len() < 3 {
        return None;
    }
    let area: f64 = (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area.abs() < 1e-9 {
        return None;
    }
    if area < 0.0 {
        pts.reverse();
    }
    let on_axis = |p: [f64; 2]| p[1] < 1e-6;
    // A circle (or an apex vertex on the axis) at each point of the section.
    enum Ring {
        Circle(usize),
        Apex(usize),
    }
    let rings: Vec<Ring> = pts
        .iter()
        .map(|&[z, r]| {
            let v = w.point([r.max(0.0), 0.0, z]);
            let v = w.add(&format!("VERTEX_POINT('',#{v})"));
            if on_axis([z, r]) {
                Ring::Apex(v)
            } else {
                let pl = w.placement([0.0, 0.0, z], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
                let c = w.add(&format!("CIRCLE('',#{pl},{})", num(r)));
                Ring::Circle(w.add(&format!("EDGE_CURVE('',#{v},#{v},#{c},.T.)")))
            }
        })
        .collect();
    let mut faces = Vec::new();
    for i in 0..pts.len() {
        let j = (i + 1) % pts.len();
        let (a, b) = (pts[i], pts[j]);
        if on_axis(a) && on_axis(b) {
            continue;
        }
        let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
        // The section runs counter-clockwise, so the solid's outward normal
        // is to the right of each edge: (dr, -dz) in (z, r). Each face is
        // bounded clockwise at its first circle and counter-clockwise at its
        // second, seen from outside.
        let mut bounds = Vec::new();
        for (k, sense) in [(i, false), (j, true)] {
            match rings[k] {
                Ring::Circle(e) => {
                    let oe = w.add(&format!(
                        "ORIENTED_EDGE('',*,*,#{e},{})",
                        if sense { ".T." } else { ".F." }
                    ));
                    let lp = w.add(&format!("EDGE_LOOP('',(#{oe}))"));
                    bounds.push(lp);
                }
                Ring::Apex(v) => {
                    // A plane ending on the axis is a disc: no bound there.
                    if dz.abs() > 1e-9 {
                        bounds.push(w.add(&format!("VERTEX_LOOP('',#{v})")));
                    }
                }
            }
        }
        let (surface, same) = if dz.abs() <= 1e-9 {
            let pl = w.placement([0.0, 0.0, a[0]], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
            (w.add(&format!("PLANE('',#{pl})")), dr > 0.0)
        } else if dr.abs() <= 1e-9 {
            let pl = w.placement([0.0, 0.0, a[0]], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
            (
                w.add(&format!("CYLINDRICAL_SURFACE('',#{pl},{})", num(a[1]))),
                dz < 0.0,
            )
        } else {
            // Placed at the wider end, the axis pointing the way it widens.
            let (wide, narrow) = if a[1] > b[1] { (a, b) } else { (b, a) };
            let up = if wide[0] > narrow[0] { 1.0 } else { -1.0 };
            let angle = (dr.abs() / dz.abs()).atan();
            let pl = w.placement([0.0, 0.0, wide[0]], [0.0, 0.0, up], [1.0, 0.0, 0.0]);
            (
                w.add(&format!(
                    "CONICAL_SURFACE('',#{pl},{},{})",
                    num(wide[1]),
                    num(angle)
                )),
                dz < 0.0,
            )
        };
        if dz.abs() <= 1e-9 && bounds.len() == 2 && b[1] > a[1] {
            bounds.swap(0, 1);
        }
        let fb: Vec<String> = bounds
            .iter()
            .enumerate()
            .map(|(k, lp)| {
                let kind = if k == 0 {
                    "FACE_OUTER_BOUND"
                } else {
                    "FACE_BOUND"
                };
                format!("#{}", w.add(&format!("{kind}('',#{lp},.T.)")))
            })
            .collect();
        faces.push(w.add(&format!(
            "ADVANCED_FACE('',({}),#{surface},{})",
            fb.join(","),
            if same { ".T." } else { ".F." }
        )));
    }
    Some(solid(w, name, &faces))
}

fn solid(w: &mut W, name: &str, faces: &[usize]) -> usize {
    let list: Vec<String> = faces.iter().map(|f| format!("#{f}")).collect();
    let shell = w.add(&format!("CLOSED_SHELL('',({}))", list.join(",")));
    w.add(&format!("MANIFOLD_SOLID_BREP('{}',#{shell})", esc(name)))
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

/// A closed polyhedron of planar faces (each a loop of vertex indices).
/// Faces may wind either way as long as they all agree; the whole solid is
/// turned outward-facing if its volume comes out negative.
fn polyhedron(w: &mut W, name: &str, verts: &[[f64; 3]], faces: &[Vec<usize>]) -> usize {
    let vol: f64 = faces
        .iter()
        .flat_map(|f| (1..f.len() - 1).map(move |k| (f[0], f[k], f[k + 1])))
        .map(|(a, b, c)| dot(verts[a], cross(verts[b], verts[c])))
        .sum();
    let faces: Vec<Vec<usize>> = if vol < 0.0 {
        faces
            .iter()
            .map(|f| f.iter().rev().copied().collect())
            .collect()
    } else {
        faces.to_vec()
    };
    let vp: Vec<usize> = verts
        .iter()
        .map(|&p| {
            let p = w.point(p);
            w.add(&format!("VERTEX_POINT('',#{p})"))
        })
        .collect();
    let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
    let mut out = Vec::new();
    for f in &faces {
        let mut oes = Vec::new();
        for k in 0..f.len() {
            let (a, b) = (f[k], f[(k + 1) % f.len()]);
            let key = (a.min(b), a.max(b));
            let e = match edges.get(&key) {
                Some(&e) => e,
                None => {
                    let (s, t) = key;
                    let d = unit(sub(verts[t], verts[s]));
                    let p = w.point(verts[s]);
                    let dv = w.dir(d);
                    let len = dot(sub(verts[t], verts[s]), d);
                    let vec = w.add(&format!("VECTOR('',#{dv},{})", num(len)));
                    let line = w.add(&format!("LINE('',#{p},#{vec})"));
                    let e = w.add(&format!("EDGE_CURVE('',#{},#{},#{line},.T.)", vp[s], vp[t]));
                    edges.insert(key, e);
                    e
                }
            };
            let sense = if a < b { ".T." } else { ".F." };
            oes.push(format!(
                "#{}",
                w.add(&format!("ORIENTED_EDGE('',*,*,#{e},{sense})"))
            ));
        }
        let lp = w.add(&format!("EDGE_LOOP('',({}))", oes.join(",")));
        let fb = w.add(&format!("FACE_OUTER_BOUND('',#{lp},.T.)"));
        // Newell's normal of the (outward) loop.
        let mut n = [0.0; 3];
        for k in 0..f.len() {
            let (p, q) = (verts[f[k]], verts[f[(k + 1) % f.len()]]);
            n[0] += (p[1] - q[1]) * (p[2] + q[2]);
            n[1] += (p[2] - q[2]) * (p[0] + q[0]);
            n[2] += (p[0] - q[0]) * (p[1] + q[1]);
        }
        let n = unit(n);
        let p0 = verts[f[0]];
        let refd = unit(sub(verts[f[1]], p0));
        let refd = unit(sub(
            refd,
            [
                n[0] * dot(refd, n),
                n[1] * dot(refd, n),
                n[2] * dot(refd, n),
            ],
        ));
        let pl = w.placement(p0, n, refd);
        let plane = w.add(&format!("PLANE('',#{pl})"));
        out.push(w.add(&format!("ADVANCED_FACE('',(#{fb}),#{plane},.T.)")));
    }
    solid(w, name, &out)
}

/// The section of a hollow (or solid) body from its outer profile in
/// (x, r) and wall thickness, as (z, r) in mm with z = `top` − x.
fn body_section(profile: &[[f64; 2]], thickness: f64, top: f64) -> Vec<[f64; 2]> {
    let z = |x: f64| (top - x) * 1000.0;
    let mm = |r: f64| r * 1000.0;
    let (first, last) = (profile[0], profile[profile.len() - 1]);
    let outer = profile.iter().map(|p| [z(p[0]), mm(p[1])]);
    let inner = |p: &[f64; 2]| p[1] - thickness;
    let front_plug = |s: &mut Vec<[f64; 2]>| {
        if first[1] > 1e-9 {
            s.push([z(first[0]), 0.0]);
        }
    };
    let mut s: Vec<[f64; 2]> = Vec::new();
    if thickness <= 0.0 || profile.iter().all(|p| inner(p) <= 1e-6) {
        // Solid.
        front_plug(&mut s);
        s.extend(outer);
        if last[1] > 1e-9 {
            s.push([z(last[0]), 0.0]);
        }
        return s;
    }
    // Inside wall, from the aft end forward.
    let mut wall: Vec<[f64; 2]> = Vec::new();
    let mut prev: Option<[f64; 2]> = None;
    for p in profile.iter().rev() {
        let ri = inner(p);
        if ri > 1e-6 {
            wall.push([z(p[0]), mm(ri)]);
            prev = Some(*p);
            continue;
        }
        // The inside wall meets the axis: the part is closed in front.
        let x = match prev {
            Some(q) => {
                let rq = inner(&q);
                q[0] + rq / (rq - ri) * (p[0] - q[0])
            }
            None => p[0],
        };
        wall.push([z(x), 0.0]);
        front_plug(&mut s);
        s.extend(outer);
        s.extend(wall);
        return s;
    }
    // Hollow all the way: open at both ends.
    s.extend(outer);
    s.extend(wall);
    s
}

fn rect(x0: f64, x1: f64, ri: f64, ro: f64, top: f64) -> Vec<[f64; 2]> {
    let z = |x: f64| (top - x) * 1000.0;
    vec![
        [z(x1), ri * 1000.0],
        [z(x0), ri * 1000.0],
        [z(x0), ro * 1000.0],
        [z(x1), ro * 1000.0],
    ]
}

/// A shoulder's section: a tube, closed at its far end when capped.
fn shoulder_section(part_x: f64, sh: &crate::design::Shoulder, top: f64) -> Vec<[f64; 2]> {
    let (x0, x1) = (part_x + sh.front, part_x + sh.front + sh.length);
    let ri = (sh.radius - sh.thickness).max(0.0);
    if !sh.capped || sh.thickness <= 0.0 || ri <= 0.0 {
        return rect(x0, x1, ri, sh.radius, top);
    }
    let z = |x: f64| (top - x) * 1000.0;
    let (r, ri, t) = (sh.radius * 1000.0, ri * 1000.0, sh.thickness);
    // The cap is at the end away from the part.
    let (near, far, step) = if sh.ahead { (x1, x0, t) } else { (x0, x1, -t) };
    vec![
        [z(near), ri],
        [z(far + step), ri],
        [z(far + step), 0.0],
        [z(far), 0.0],
        [z(far), r],
        [z(near), r],
    ]
}

/// The fin outline with its through-the-wall tab cut into the root edge.
pub(crate) fn fin_with_tab(outline: &[[f64; 2]], tab: Option<[f64; 3]>) -> Vec<[f64; 2]> {
    let mut pts = outline.to_vec();
    let Some([h, l, front]) = tab else {
        return pts;
    };
    let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) else {
        return pts;
    };
    if h <= 0.0 || l <= 0.0 || a[1].abs() > 1e-9 || b[1].abs() > 1e-9 {
        return pts;
    }
    // The root edge runs from the last point back to the first.
    let (lo, hi) = (a[0].min(b[0]), a[0].max(b[0]));
    let (t0, t1) = (front.clamp(lo, hi), (front + l).clamp(lo, hi));
    if t1 - t0 < 1e-6 {
        return pts;
    }
    let tab = if b[0] > a[0] {
        [[t1, 0.0], [t1, -h], [t0, -h], [t0, 0.0]]
    } else {
        [[t0, 0.0], [t0, -h], [t1, -h], [t1, 0.0]]
    };
    for p in tab {
        let q = *pts.last().unwrap();
        if (q[0] - p[0]).abs() + (q[1] - p[1]).abs() > 1e-9 {
            pts.push(p);
        }
    }
    if (pts[pts.len() - 1][0] - a[0]).abs() + pts[pts.len() - 1][1].abs() < 1e-9 {
        pts.pop();
    }
    pts
}

/// Writes the rocket's solid parts as a STEP file.
pub fn export(design: &Design) -> StepExport {
    let mut w = W {
        out: String::new(),
        n: 0,
    };
    let top = design.length();
    let mut solids = Vec::new();
    let mut ids = Vec::new();
    let mut skipped = Vec::new();
    // Where each solid's copies go across the axis (pods and boosters).
    let mut places: Vec<Vec<[f64; 2]>> = Vec::new();
    for (ci, c) in design.components.iter().enumerate() {
        let before = ids.len();
        part(&mut w, design, c, top, &mut ids, &mut solids);
        if ids.len() == before {
            skipped.push(c.name.clone());
        }
        let at = design.offsets(ci);
        places.resize(ids.len(), at);
    }
    let mut head = String::new();
    let name = esc(&design.name);
    let _ = writeln!(head, "ISO-10303-21;\nHEADER;");
    let _ = writeln!(
        head,
        "FILE_DESCRIPTION(('{name}: solid parts from RocketCooker'),'2;1');"
    );
    let _ = writeln!(
        head,
        "FILE_NAME('{name}.step','',(''),(''),'RocketCooker {}','RocketCooker','');",
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(
        head,
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;"
    );
    // Product structure, units and the representation holding the solids.
    let ctx = w.add("APPLICATION_CONTEXT('automotive design')");
    w.add(&format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{ctx})"
    ));
    let pc = w.add(&format!("PRODUCT_CONTEXT('',#{ctx},'mechanical')"));
    let prod = w.add(&format!("PRODUCT('{name}','{name}','',(#{pc}))"));
    w.add(&format!(
        "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{prod}))"
    ));
    let pdf = w.add(&format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pdc = w.add(&format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{ctx},'design')"
    ));
    let pd = w.add(&format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = w.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let mm = w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let rad = w.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let sr = w.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let unc = w.add(&format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-05),#{mm},'distance_accuracy_value','confusion accuracy')"
    ));
    let gc = w.add(&format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('',''))"
    ));
    // The rocket is an assembly with one part per solid, so CAD shows
    // each by name.
    let origin = w.placement([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let root = w.add(&format!("SHAPE_REPRESENTATION('{name}',(#{origin}),#{gc})"));
    w.add(&format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{root})"));
    for (k, (brep, part)) in ids.iter().zip(&solids).enumerate() {
        let part = esc(part);
        let p = w.add(&format!("PRODUCT('{part}','{part}','',(#{pc}))"));
        w.add(&format!(
            "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{p}))"
        ));
        let f = w.add(&format!("PRODUCT_DEFINITION_FORMATION('','',#{p})"));
        let d = w.add(&format!("PRODUCT_DEFINITION('design','',#{f},#{pdc})"));
        let sh = w.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{d})"));
        let o = w.placement([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let rep = w.add(&format!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('{part}',(#{o},#{brep}),#{gc})"
        ));
        w.add(&format!("SHAPE_DEFINITION_REPRESENTATION(#{sh},#{rep})"));
        // One occurrence per copy, moved sideways (mm) for pods.
        for (j, off) in places[k].iter().enumerate() {
            let at = if *off == [0.0, 0.0] {
                origin
            } else {
                w.placement(
                    [off[0] * 1000.0, off[1] * 1000.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [1.0, 0.0, 0.0],
                )
            };
            let use_ = w.add(&format!(
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE('{}','{part}','',#{pd},#{d},$)",
                format_args!("{}.{}", k + 1, j + 1)
            ));
            let ush = w.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{use_})"));
            let t = w.add(&format!("ITEM_DEFINED_TRANSFORMATION('','',#{o},#{at})"));
            let rel = w.add(&format!(
                "(REPRESENTATION_RELATIONSHIP('','',#{rep},#{root})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{t})SHAPE_REPRESENTATION_RELATIONSHIP())"
            ));
            w.add(&format!(
                "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rel},#{ush})"
            ));
        }
    }
    let text = format!("{head}{}ENDSEC;\nEND-ISO-10303-21;\n", w.out);
    StepExport {
        text,
        solids,
        skipped,
    }
}

fn part(
    w: &mut W,
    design: &Design,
    c: &Component,
    top: f64,
    ids: &mut Vec<usize>,
    names: &mut Vec<String>,
) {
    let mut push = |id: Option<usize>, name: String| {
        if let Some(id) = id {
            ids.push(id);
            names.push(name);
        }
    };
    match &c.geometry {
        Geometry::NoseCone { thickness, .. } | Geometry::Transition { thickness, .. } => {
            if let Some(p) = crate::viewer::body_profile(c, 64) {
                let s = body_section(&p, *thickness, top);
                push(revolve(w, &c.name, &s), c.name.clone());
            }
            for sh in &c.shoulders {
                let name = format!("{} shoulder", c.name);
                push(revolve(w, &name, &shoulder_section(c.x, sh, top)), name);
            }
        }
        Geometry::Tube {
            outer_radius,
            thickness,
        } if c.kind != "launchlug" && c.length > 0.0 => {
            let ri = (outer_radius - thickness).max(0.0);
            let s = rect(c.x, c.x + c.length, ri, *outer_radius, top);
            push(revolve(w, &c.name, &s), c.name.clone());
        }
        Geometry::Ring {
            outer_radius,
            inner_radius,
        } if c.length > 0.0 && outer_radius > inner_radius => {
            let s = rect(c.x, c.x + c.length, *inner_radius, *outer_radius, top);
            push(revolve(w, &c.name, &s), c.name.clone());
        }
        Geometry::FinSet {
            count,
            shape,
            thickness,
            roll,
            tab,
            ..
        } if *thickness > 0.0 => {
            let root = c
                .parent
                .and_then(|p| match design.components[p].geometry {
                    Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                    _ => None,
                })
                .unwrap_or_else(|| design.max_radius());
            let outline = fin_with_tab(&crate::viewer::fin_outline(shape), *tab);
            let n = outline.len();
            if n < 3 {
                return;
            }
            for k in 0..*count {
                let a = roll + std::f64::consts::TAU * k as f64 / *count as f64;
                let (rho, tau) = ([a.cos(), a.sin(), 0.0], [-a.sin(), a.cos(), 0.0]);
                let at = |p: [f64; 2], side: f64| -> [f64; 3] {
                    let r = (root + p[1]) * 1000.0;
                    let t = side * thickness * 500.0;
                    [
                        r * rho[0] + t * tau[0],
                        r * rho[1] + t * tau[1],
                        (top - c.x - p[0]) * 1000.0,
                    ]
                };
                let mut verts: Vec<[f64; 3]> = outline.iter().map(|&p| at(p, 1.0)).collect();
                verts.extend(outline.iter().map(|&p| at(p, -1.0)));
                let mut faces = vec![(0..n).collect::<Vec<_>>(), (n..2 * n).rev().collect()];
                for i in 0..n {
                    let j = (i + 1) % n;
                    faces.push(vec![j, i, n + i, n + j]);
                }
                let name = if *count > 1 {
                    format!("{} {}", c.name, k + 1)
                } else {
                    c.name.clone()
                };
                push(Some(polyhedron(w, &name, &verts, &faces)), name);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(name: &str) -> Design {
        let p = format!(
            "{}/../../validation/openrocket/examples/{name}.ork",
            env!("CARGO_MANIFEST_DIR")
        );
        crate::ork::read_file(std::path::Path::new(&p)).unwrap()
    }

    /// Every `#n` used is defined exactly once.
    fn references_resolve(text: &str) {
        let mut defined = std::collections::HashSet::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix('#') {
                let id: usize = rest.split('=').next().unwrap().parse().unwrap();
                assert!(defined.insert(id), "#{id} defined twice");
            }
        }
        for line in text.lines().filter(|l| l.starts_with('#')) {
            let body = line.split_once('=').unwrap().1;
            for part in body.split('#').skip(1) {
                let id: usize = part
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap();
                assert!(defined.contains(&id), "#{id} used but not defined");
            }
        }
    }

    #[test]
    fn writes_every_body_and_fin_as_a_solid() {
        let d = example("A simple model rocket");
        let s = export(&d);
        references_resolve(&s.text);
        assert!(s.text.starts_with("ISO-10303-21;"));
        assert!(s.text.trim_end().ends_with("END-ISO-10303-21;"));
        assert!(s.solids.iter().any(|n| n == "Nose cone"));
        assert!(s.solids.iter().any(|n| n == "Body tube"));
        let fins = s
            .solids
            .iter()
            .filter(|n| n.starts_with("Trapezoidal fin set"))
            .count();
        assert_eq!(fins, 3);
        assert!(s.skipped.iter().any(|n| n == "Parachute"));
        assert_eq!(
            s.text.matches("MANIFOLD_SOLID_BREP(").count(),
            s.solids.len()
        );
    }

    #[test]
    fn pods_sit_beside_the_body_at_openrocket_radius() {
        let d = example("Pods--airframes and winglets");
        let i = d
            .components
            .iter()
            .position(|c| c.name == "Wing pods")
            .unwrap();
        let [r, a] = d.components[i].radial.unwrap();
        assert_eq!(a, 90.0);
        // `relative` 2 in: the gap between the body tube and the pod.
        let parent = d.components[i].parent.unwrap();
        let Geometry::Tube {
            outer_radius: rb, ..
        } = d.components[parent].geometry
        else {
            panic!("pods hang on a body tube")
        };
        let pod_r = d
            .components
            .iter()
            .filter(|c| c.parent == Some(i) && c.kind == "bodytube")
            .find_map(|c| match c.geometry {
                Geometry::Tube { outer_radius, .. } => Some(outer_radius),
                _ => None,
            })
            .unwrap();
        assert!((r - (0.0508 + rb + pod_r)).abs() < 1e-9);
        let nose = d
            .components
            .iter()
            .position(|c| c.name == "Pod nose")
            .unwrap();
        let off = d.offsets(nose);
        assert_eq!(off.len(), 2);
        assert!(off[0][0].abs() < 1e-9 && (off[0][1] - r).abs() < 1e-9);
        assert!((off[1][1] + r).abs() < 1e-9);
        let e = export(&d);
        references_resolve(&e.text);
        // Two occurrences of the pod nose.
        assert_eq!(e.text.matches("'Pod nose','',#").count(), 2);
    }

    #[test]
    fn hollow_nose_section_closes_on_the_axis() {
        let profile: Vec<[f64; 2]> = (0..=10)
            .map(|i| [0.01 * i as f64, 0.002 * i as f64])
            .collect();
        let s = body_section(&profile, 0.002, 0.1);
        // Tip on the axis, out along the cone, in at the base, back along the
        // inside to where the wall meets the axis.
        assert_eq!(s[0], [100.0, 0.0]);
        assert!((s[10][1] - 20.0).abs() < 1e-9);
        assert!((s[11][1] - 18.0).abs() < 1e-9);
        let last = s[s.len() - 1];
        assert!(
            last[1].abs() < 1e-9 && (last[0] - 90.0).abs() < 1e-6,
            "{last:?}"
        );
    }

    #[test]
    fn fin_tab_is_cut_into_the_root_edge() {
        let o = vec![[0.0, 0.0], [0.02, 0.05], [0.06, 0.05], [0.1, 0.0]];
        let t = fin_with_tab(&o, Some([0.01, 0.06, 0.02]));
        assert_eq!(t.len(), 8);
        assert_eq!(t[4], [0.08, 0.0]);
        assert_eq!(t[5], [0.08, -0.01]);
        assert_eq!(t[7], [0.02, 0.0]);
    }
}
