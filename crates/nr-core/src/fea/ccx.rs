//! CalculiX (`ccx`) input writer, runner and result reader.
//!
//! CalculiX is a free (GPL) finite-element solver with an Abaqus-style
//! input format. It is found as `ccx` on the PATH, or at `NR_CCX`.

use super::mesh::Mesh;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Linear elastic material, SI units.
#[derive(Debug, Clone, PartialEq)]
pub enum Elastic {
    Isotropic {
        e: f64,
        nu: f64,
    },
    /// Unidirectional ply, transversely isotropic about the fibre
    /// (1 = fibre direction): E1, E2, ν12, G12, G13, G23.
    Lamina {
        e1: f64,
        e2: f64,
        nu12: f64,
        g12: f64,
        g13: f64,
        g23: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub name: String,
    pub elastic: Elastic,
    pub density: f64,
    /// Mean thermal expansion from the reference temperature, 1/K.
    pub expansion: Option<f64>,
    pub conductivity: Option<f64>,
    pub specific_heat: Option<f64>,
}

/// One ply of a shell section.
#[derive(Debug, Clone, PartialEq)]
pub struct Ply {
    pub thickness: f64,
    pub material: String,
    /// Fibre angle from the section's local 1 direction, degrees.
    pub angle: f64,
}

/// The reference direction of ply angles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Orientation {
    /// Flat parts: 0° along `fibre`; `normal` is the shell normal.
    Flat { fibre: [f64; 3], normal: [f64; 3] },
    /// Tubes and cones round the x axis: 0° along the axis, 90° round it.
    Axial,
}

/// What is solved.
#[derive(Debug, Clone, PartialEq)]
pub enum Analysis {
    Static,
    /// Linear buckling: this many load multipliers.
    Buckle(usize),
    /// Natural frequencies: this many modes.
    Frequency(usize),
}

/// Loads and supports, by node set or node.
#[derive(Debug, Clone, PartialEq)]
pub enum Load {
    /// Fix degrees of freedom `first..=last` (1–3 translation, 4–6 rotation).
    Fix { set: String, first: u8, last: u8 },
    /// Force on every node of a set in direction 1–3, N per node.
    NodeForce { set: String, dof: u8, value: f64 },
    /// Force on one node.
    Force { node: usize, dof: u8, value: f64 },
    /// Pressure on every element, Pa: positive pushes against the shell
    /// normal (onto the face the normal points out of), as in Abaqus. On a
    /// tube from [`Mesh::tube`] internal pressure is negative.
    Pressure(f64),
    /// Pressure on each element (same sign convention), Pa.
    ElementPressures(Vec<f64>),
    /// Uniform temperature of all nodes, K (with the initial temperature
    /// in [`Model::initial_temperature`], this gives thermal strain).
    Temperature(f64),
    /// Temperature per node, K.
    NodeTemperatures(Vec<f64>),
    /// Mid-surface temperature (K) and gradient along the shell normal
    /// (K/m, positive when the face the normal points out of is hotter)
    /// per node.
    NodeTemperatureGradients(Vec<(f64, f64)>),
}

/// A shell model ready to write as CalculiX input.
#[derive(Debug, Clone)]
pub struct Model {
    pub mesh: Mesh,
    pub materials: Vec<Material>,
    /// One section for the whole mesh: plies from the negative to the
    /// positive face. A single ply is a homogeneous shell.
    pub plies: Vec<Ply>,
    /// How ply angles are measured; needed for lamina materials.
    pub orientation: Option<Orientation>,
    pub loads: Vec<Load>,
    pub analysis: Analysis,
    pub initial_temperature: Option<f64>,
}

/// What came back.
#[derive(Debug, Clone, Default)]
pub struct Results {
    /// Displacement of every node, m.
    pub displacement: Vec<[f64; 3]>,
    /// Stress at each element integration point: element, point,
    /// (sxx, syy, szz, sxy, sxz, syz), Pa, in global axes.
    pub stress: Vec<(usize, usize, [f64; 6])>,
    /// Buckling factors or natural frequencies (Hz).
    pub eigenvalues: Vec<f64>,
    /// Shape of every mode, for modal and buckling analyses (the first is
    /// also in `displacement`).
    pub modes: Vec<Vec<[f64; 3]>>,
}

impl Results {
    /// Largest von Mises stress on the shell faces, Pa (see
    /// [`Results::face_stress`]).
    pub fn max_von_mises(&self) -> f64 {
        self.face_stress()
            .iter()
            .map(|(_, s)| von_mises(s))
            .fold(0.0, f64::max)
    }

    /// Stress on the lower and upper face of every shell layer, Pa.
    ///
    /// CalculiX expands S8R shells to C3D20R solids and reports stress at
    /// the 2×2×2 integration points of each layer, which sit at ±1/√3 of
    /// the layer's half-thickness: points 1–4 below the mid-plane, 5–8
    /// above it at the same in-plane positions. Stress is linear through a
    /// layer, so the face values are the pair's mean ± √3 times its half
    /// difference. Without this a bending stress reads 1/√3 (58 %) of its
    /// face value. Elements without a multiple of 8 points are returned
    /// as reported.
    pub fn face_stress(&self) -> Vec<(usize, [f64; 6])> {
        let mut out = Vec::with_capacity(self.stress.len());
        let mut i = 0;
        while i < self.stress.len() {
            let e = self.stress[i].0;
            let mut j = i;
            while j < self.stress.len() && self.stress[j].0 == e {
                j += 1;
            }
            let pts = &self.stress[i..j];
            if pts.len().is_multiple_of(8) {
                for layer in pts.chunks(8) {
                    for k in 0..4 {
                        let (lo, hi) = (layer[k].2, layer[k + 4].2);
                        let mut a = [0.0; 6];
                        let mut b = [0.0; 6];
                        for c in 0..6 {
                            let mean = 0.5 * (lo[c] + hi[c]);
                            let half = 0.5 * (hi[c] - lo[c]) * 3f64.sqrt();
                            a[c] = mean - half;
                            b[c] = mean + half;
                        }
                        out.push((e, a));
                        out.push((e, b));
                    }
                }
            } else {
                out.extend(pts.iter().map(|p| (e, p.2)));
            }
            i = j;
        }
        out
    }
}

pub fn von_mises(s: &[f64; 6]) -> f64 {
    let [xx, yy, zz, xy, xz, yz] = *s;
    (0.5 * ((xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2))
        + 3.0 * (xy * xy + xz * xz + yz * yz))
        .sqrt()
}

impl Model {
    /// CalculiX input deck. Node and element numbers are the mesh's
    /// indices plus one.
    pub fn to_inp(&self) -> String {
        let m = &self.mesh;
        let mut s = String::from("** RocketCooker shell model\n*NODE, NSET=NALL\n");
        for (i, p) in m.nodes.iter().enumerate() {
            let _ = writeln!(s, "{},{:.12e},{:.12e},{:.12e}", i + 1, p[0], p[1], p[2]);
        }
        s.push_str("*ELEMENT, TYPE=S8R, ELSET=EALL\n");
        for (i, e) in m.elements.iter().enumerate() {
            let _ = write!(s, "{}", i + 1);
            for n in e {
                let _ = write!(s, ",{}", n + 1);
            }
            s.push('\n');
        }
        for (name, nodes) in &m.node_sets {
            let _ = writeln!(s, "*NSET, NSET=N{}", name.to_uppercase());
            for c in nodes.chunks(12) {
                let line: Vec<String> = c.iter().map(|n| (n + 1).to_string()).collect();
                let _ = writeln!(s, "{}", line.join(","));
            }
        }
        for mat in &self.materials {
            let _ = writeln!(s, "*MATERIAL, NAME={}", mat.name.to_uppercase());
            match mat.elastic {
                Elastic::Isotropic { e, nu } => {
                    let _ = writeln!(s, "*ELASTIC\n{e:.8e},{nu}");
                }
                Elastic::Lamina {
                    e1,
                    e2,
                    nu12,
                    g12,
                    g13,
                    g23,
                } => {
                    // Transversely isotropic about the fibre: E3 = E2,
                    // ν13 = ν12, ν23 = E2 / 2 G23 − 1.
                    let nu23 = e2 / (2.0 * g23) - 1.0;
                    let line = format!(
                        "{e1:.8e},{e2:.8e},{e2:.8e},{nu12},{nu12},{nu23},{g12:.8e},{g13:.8e}\n{g23:.8e}"
                    );
                    let _ = writeln!(s, "*ELASTIC, TYPE=ENGINEERING CONSTANTS\n{line}");
                }
            }
            let _ = writeln!(s, "*DENSITY\n{}", mat.density);
            if let Some(a) = mat.expansion {
                let _ = writeln!(
                    s,
                    "*EXPANSION, ZERO={}\n{a:.8e}",
                    self.initial_temperature.unwrap_or(293.15)
                );
            }
            if let Some(k) = mat.conductivity {
                let _ = writeln!(s, "*CONDUCTIVITY\n{k}");
            }
            if let Some(c) = mat.specific_heat {
                let _ = writeln!(s, "*SPECIFIC HEAT\n{c}");
            }
        }
        // Element groups that share a frame, each with one orientation per
        // ply angle (turned about the shell normal) and its own section.
        let groups = self.frame_groups();
        for (g, (fibre, normal, elems)) in groups.iter().enumerate() {
            if groups.len() > 1 || self.orientation.is_some() {
                let _ = writeln!(s, "*ELSET, ELSET=G{g}");
                for c in elems.chunks(12) {
                    let line: Vec<String> = c.iter().map(|e| (e + 1).to_string()).collect();
                    let _ = writeln!(s, "{}", line.join(","));
                }
            }
            let set = if groups.len() > 1 || self.orientation.is_some() {
                format!("G{g}")
            } else {
                "EALL".to_string()
            };
            let ori = |p: &Ply| -> String {
                if self.orientation.is_some() {
                    format!("G{g}A{}", ply_ori(p.angle))
                } else {
                    String::new()
                }
            };
            if self.orientation.is_some() {
                let a = *fibre;
                let n = *normal;
                let b = [
                    n[1] * a[2] - n[2] * a[1],
                    n[2] * a[0] - n[0] * a[2],
                    n[0] * a[1] - n[1] * a[0],
                ];
                let mut seen: Vec<String> = Vec::new();
                for p in &self.plies {
                    let name = ori(p);
                    if seen.contains(&name) {
                        continue;
                    }
                    seen.push(name.clone());
                    let _ = writeln!(
                        s,
                        "*ORIENTATION, NAME={name}\n{:.10},{:.10},{:.10},{:.10},{:.10},{:.10}\n3,{}",
                        a[0], a[1], a[2], b[0], b[1], b[2], p.angle
                    );
                }
            }
            if self.plies.len() == 1 {
                let p = &self.plies[0];
                let o = ori(p);
                let o = if o.is_empty() {
                    o
                } else {
                    format!(", ORIENTATION={o}")
                };
                let _ = writeln!(
                    s,
                    "*SHELL SECTION, ELSET={set}, MATERIAL={}{o}\n{:.8e}",
                    p.material.to_uppercase(),
                    p.thickness
                );
            } else {
                let _ = writeln!(s, "*SHELL SECTION, ELSET={set}, COMPOSITE");
                for p in &self.plies {
                    let _ = writeln!(
                        s,
                        "{:.8e},,{},{}",
                        p.thickness,
                        p.material.to_uppercase(),
                        ori(p)
                    );
                }
            }
        }
        if let Some(t0) = self.initial_temperature {
            let _ = writeln!(s, "*INITIAL CONDITIONS, TYPE=TEMPERATURE\nNALL,{t0}");
        }
        // Supports go in the model data so buckling and modal steps see them.
        for l in &self.loads {
            if let Load::Fix { set, first, last } = l {
                let _ = writeln!(s, "*BOUNDARY\nN{},{first},{last}", set.to_uppercase());
            }
        }
        s.push_str("*STEP\n");
        match self.analysis {
            Analysis::Static => s.push_str("*STATIC\n"),
            Analysis::Buckle(n) => {
                let _ = writeln!(s, "*BUCKLE\n{n}");
            }
            Analysis::Frequency(n) => {
                let _ = writeln!(s, "*FREQUENCY\n{n}");
            }
        }
        for l in &self.loads {
            match l {
                Load::Fix { .. } => {}
                Load::NodeForce { set, dof, value } => {
                    let _ = writeln!(s, "*CLOAD\nN{},{dof},{value:.10e}", set.to_uppercase());
                }
                Load::Force { node, dof, value } => {
                    let _ = writeln!(s, "*CLOAD\n{},{dof},{value:.10e}", node + 1);
                }
                Load::Pressure(p) => {
                    // CalculiX's S8R pressure acts along the normal.
                    let _ = writeln!(s, "*DLOAD\nEALL,P,{:.10e}", -p);
                }
                Load::ElementPressures(p) => {
                    s.push_str("*DLOAD\n");
                    for (e, p) in p.iter().enumerate() {
                        let _ = writeln!(s, "{},P,{:.10e}", e + 1, -p);
                    }
                }
                Load::Temperature(t) => {
                    let _ = writeln!(s, "*TEMPERATURE\nNALL,{t}");
                }
                Load::NodeTemperatures(t) => {
                    s.push_str("*TEMPERATURE\n");
                    for (i, v) in t.iter().enumerate() {
                        let _ = writeln!(s, "{},{v}", i + 1);
                    }
                }
                Load::NodeTemperatureGradients(t) => {
                    s.push_str("*TEMPERATURE\n");
                    for (i, (v, g)) in t.iter().enumerate() {
                        let _ = writeln!(s, "{},{v},{g}", i + 1);
                    }
                }
            }
        }
        if matches!(self.analysis, Analysis::Static) {
            s.push_str("*NODE PRINT, NSET=NALL\nU\n*EL PRINT, ELSET=EALL\nS\n");
        } else {
            s.push_str("*NODE PRINT, NSET=NALL\nU\n");
        }
        s.push_str("*END STEP\n");
        s
    }

    /// Elements grouped by ply frame: 0° direction and normal. Flat
    /// orientations give one group; tubes one group per column round the
    /// axis (elements of a structured tube share a frame along it).
    fn frame_groups(&self) -> Vec<([f64; 3], [f64; 3], Vec<usize>)> {
        let all: Vec<usize> = (0..self.mesh.elements.len()).collect();
        match self.orientation {
            None => vec![([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], all)],
            Some(Orientation::Flat { fibre, normal }) => vec![(fibre, normal, all)],
            Some(Orientation::Axial) => {
                let mut groups: Vec<([f64; 3], [f64; 3], Vec<usize>)> = Vec::new();
                for e in all {
                    let n = self.mesh.element_normal(e);
                    // 0° along the axis, projected into the element plane.
                    let d = n[0];
                    let mut a = [1.0 - d * n[0], -d * n[1], -d * n[2]];
                    let la = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
                    a.iter_mut().for_each(|x| *x /= la);
                    let key = |v: &[f64; 3]| v.map(|x| (x * 1e6).round());
                    match groups
                        .iter_mut()
                        .find(|g| key(&g.0) == key(&a) && key(&g.1) == key(&n))
                    {
                        Some(g) => g.2.push(e),
                        None => groups.push((a, n, vec![e])),
                    }
                }
                groups
            }
        }
    }

    /// Writes the deck to a fresh folder, runs CalculiX and reads results.
    pub fn solve(&self) -> Result<Results, String> {
        let exe = solver().ok_or(
            "CalculiX (ccx) not found: install it (e.g. `apt install calculix-ccx`, \
             or from calculix.de) or set NR_CCX to its path",
        )?;
        let dir = scratch_dir()?;
        let inp = dir.join("model.inp");
        std::fs::write(&inp, self.to_inp()).map_err(|e| e.to_string())?;
        let out = Command::new(&exe)
            .arg("-i")
            .arg("model")
            .current_dir(&dir)
            .env("OMP_NUM_THREADS", "1")
            .output()
            .map_err(|e| format!("running {}: {e}", exe.display()))?;
        let dat = std::fs::read_to_string(dir.join("model.dat")).unwrap_or_default();
        let log = String::from_utf8_lossy(&out.stdout).to_string();
        if !out.status.success() || log.contains("*ERROR") {
            let msg = log
                .lines()
                .chain(String::from_utf8_lossy(&out.stderr).lines())
                .filter(|l| l.contains("ERROR"))
                .take(5)
                .collect::<Vec<_>>()
                .join("; ");
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("CalculiX failed: {msg}"));
        }
        let r = parse_dat(&dat, self.mesh.nodes.len(), &self.analysis);
        let _ = std::fs::remove_dir_all(&dir);
        r
    }
}

fn ply_ori(angle: f64) -> String {
    format!("{}", (angle * 1000.0).round() as i64).replace('-', "M")
}

/// The `ccx` to run, if any.
pub fn solver() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("NR_CCX") {
        return Some(PathBuf::from(p));
    }
    let names = ["ccx", "ccx_2.22", "ccx_2.21", "ccx.exe"];
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

fn scratch_dir() -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "rocketcooker-ccx-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// Reads CalculiX's `.dat` printout.
pub fn parse_dat(dat: &str, n_nodes: usize, analysis: &Analysis) -> Result<Results, String> {
    let mut r = Results {
        displacement: vec![[0.0; 3]; n_nodes],
        ..Default::default()
    };
    let mut block = "";
    let mut eig_table = false;
    let modal = !matches!(analysis, Analysis::Static);
    for line in dat.lines() {
        let t = line.trim();
        if t.starts_with("displacements") {
            // Modal and buckling decks print one block per mode.
            if modal {
                r.modes.push(vec![[0.0; 3]; n_nodes]);
            }
            block = "u";
            continue;
        }
        if t.starts_with("stresses") {
            block = "s";
            continue;
        }
        if t.contains("E I G E N V A L U E   O U T P U T")
            || t.starts_with("B U C K L I N G   F A C T O R")
        {
            eig_table = true;
            block = "";
            continue;
        }
        if t.is_empty() {
            continue;
        }
        let f: Vec<&str> = t.split_whitespace().collect();
        let nums: Vec<f64> = f.iter().filter_map(|x| x.parse::<f64>().ok()).collect();
        if eig_table {
            let row = f.first().is_some_and(|x| x.parse::<usize>().is_ok());
            match analysis {
                // MODE NO, EIGENVALUE, OMEGA (rad/time), OMEGA (cycles/time), imag
                Analysis::Frequency(n) if row && nums.len() >= 5 && r.eigenvalues.len() < *n => {
                    r.eigenvalues.push(nums[3]);
                }
                // MODE NO, BUCKLING FACTOR
                Analysis::Buckle(n) if row && nums.len() == 2 && r.eigenvalues.len() < *n => {
                    r.eigenvalues.push(nums[1]);
                }
                _ => {}
            }
            if t.starts_with("P A R T") || t.starts_with("S T E P") {
                eig_table = false;
            }
        }
        match block {
            "u" if f.len() == 4 && nums.len() == 4 => {
                let i = nums[0] as usize;
                if (1..=n_nodes).contains(&i) {
                    let u = [nums[1], nums[2], nums[3]];
                    match r.modes.last_mut() {
                        Some(m) => m[i - 1] = u,
                        None => r.displacement[i - 1] = u,
                    }
                }
            }
            "s" if f.len() >= 8 && nums.len() >= 8 => {
                r.stress.push((
                    nums[0] as usize - 1,
                    nums[1] as usize,
                    [nums[2], nums[3], nums[4], nums[5], nums[6], nums[7]],
                ));
            }
            _ => {}
        }
    }
    if let Some(m) = r.modes.first() {
        r.displacement = m.clone();
    }
    if matches!(analysis, Analysis::Static) && r.stress.is_empty() {
        return Err("CalculiX wrote no stresses".into());
    }
    if !matches!(analysis, Analysis::Static) && r.eigenvalues.is_empty() {
        return Err("CalculiX wrote no eigenvalues".into());
    }
    Ok(r)
}

/// Whether CalculiX can be run here (tests skip FE benchmarks otherwise).
pub fn available() -> bool {
    solver().is_some_and(|p| Path::new(&p).exists())
}
