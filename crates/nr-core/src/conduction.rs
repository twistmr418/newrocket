//! Transient 3D conduction in a fin: chordwise, spanwise and through the
//! thickness, so heat taken in at the leading edge spreads back along the
//! chord and down to the root bond line, which 1D through-thickness walls
//! cannot show.
//!
//! The fin is a trapezoid (root chord, tip chord, leading-edge sweep,
//! span) of one material, cut into `nx` × `ny` × `nz` cells (chord, span,
//! thickness) on a grid that follows the taper. Chordwise cells grow from
//! the leading edge (edges at (i/nx)^`stretch` of the chord), where the
//! gradients are steepest. Both faces take
//! convective heating and radiate; the leading edge takes stagnation
//! heating over its rounded area (π t / 2 per unit span). Root, tip and
//! trailing edge are adiabatic: no heat leaves into the body tube, which
//! makes root temperatures conservative. Backward Euler in time; each step
//! is solved by Gauss–Seidel over columns with an exact tridiagonal solve
//! through the thickness.

#![allow(clippy::needless_range_loop)]

use crate::constants::STEFAN_BOLTZMANN;

/// Fin geometry and material.
#[derive(Debug, Clone, PartialEq)]
pub struct FinBody {
    pub root_chord: f64,
    pub tip_chord: f64,
    /// Leading-edge sweep distance, root to tip, m.
    pub sweep: f64,
    pub span: f64,
    pub thickness: f64,
    pub conductivity: f64,
    pub density: f64,
    pub specific_heat: f64,
    pub emissivity: f64,
}

/// Heat transfer coefficient (W/m²K) and recovery temperature (K).
pub type Film = (f64, f64);

pub struct FinConduction {
    pub body: FinBody,
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    /// Chordwise cell edges as chord fractions, nx + 1 of them.
    pub edges: Vec<f64>,
    /// Cell temperatures, K, index `(j * nx + i) * nz + k`.
    pub temperature: Vec<f64>,
    /// Films of the last step, for face temperatures.
    face_films: Vec<Film>,
    edge_films: Vec<Film>,
}

impl FinConduction {
    /// Uniform chordwise cells.
    pub fn new(body: FinBody, nx: usize, ny: usize, nz: usize, initial: f64) -> Self {
        Self::stretched(body, nx, ny, nz, 1.0, initial)
    }

    /// Chordwise cells growing from the leading edge.
    pub fn stretched(
        body: FinBody,
        nx: usize,
        ny: usize,
        nz: usize,
        stretch: f64,
        initial: f64,
    ) -> Self {
        assert!(nx >= 1 && ny >= 1 && nz >= 2 && stretch >= 1.0);
        Self {
            body,
            nx,
            ny,
            nz,
            edges: (0..=nx)
                .map(|i| (i as f64 / nx as f64).powf(stretch))
                .collect(),
            temperature: vec![initial; nx * ny * nz],
            face_films: vec![(0.0, initial); nx * ny],
            edge_films: vec![(0.0, initial); ny],
        }
    }

    pub fn index(&self, i: usize, j: usize, k: usize) -> usize {
        (j * self.nx + i) * self.nz + k
    }

    /// Span fraction of row `j`'s centre.
    pub fn eta(&self, j: usize) -> f64 {
        (j as f64 + 0.5) / self.ny as f64
    }

    /// Chord at span fraction `eta`.
    pub fn chord(&self, eta: f64) -> f64 {
        self.body.root_chord + (self.body.tip_chord - self.body.root_chord) * eta
    }

    /// Distance of cell `(i, j)`'s centre from the leading edge, m.
    pub fn run_length(&self, i: usize, j: usize) -> f64 {
        self.chord(self.eta(j)) * self.chord_fraction(i)
    }

    /// Width of cell column `i` in row `j`, m.
    fn width(&self, i: usize, j: usize) -> f64 {
        self.chord(self.eta(j)) * (self.edges[i + 1] - self.edges[i])
    }

    /// Chord fraction of cell column `i`'s centre.
    pub fn chord_fraction(&self, i: usize) -> f64 {
        0.5 * (self.edges[i] + self.edges[i + 1])
    }

    /// Face (surface) temperature of column `(i, j)`: the outer cell's
    /// temperature carried to the face through the half cell, against the
    /// last step's film (radiation left out, which errs hot).
    pub fn surface_temperature(&self, i: usize, j: usize) -> f64 {
        let t = self.temperature[self.index(i, j, self.nz - 1)];
        let g = self.body.conductivity / (self.body.thickness / self.nz as f64 / 2.0);
        let (h, tr) = self.face_films[j * self.nx + i];
        (g * t + h * tr) / (g + h)
    }

    /// Leading-edge face temperature of row `j`, the same way.
    pub fn edge_temperature(&self, j: usize) -> f64 {
        let nz = self.nz;
        let t = (0..nz)
            .map(|k| self.temperature[self.index(0, j, k)])
            .sum::<f64>()
            / nz as f64;
        let g = self.body.conductivity / (self.width(0, j) / 2.0);
        let (h, tr) = self.edge_films[j];
        (g * t + h * tr) / (g + h)
    }

    /// Mid-plane temperature of column `(i, j)`.
    pub fn mid_temperature(&self, i: usize, j: usize) -> f64 {
        let k = self.nz / 2;
        if self.nz.is_multiple_of(2) {
            0.5 * (self.temperature[self.index(i, j, k - 1)]
                + self.temperature[self.index(i, j, k)])
        } else {
            self.temperature[self.index(i, j, k)]
        }
    }

    /// Advance by `dt`. `face(i, j, t_wall)` gives the film on both faces of
    /// column `(i, j)`; `edge(j, t_wall)` the film on the leading edge of
    /// row `j`; radiation goes to `t_ambient`.
    pub fn step(
        &mut self,
        dt: f64,
        face: &dyn Fn(usize, usize, f64) -> Film,
        edge: &dyn Fn(usize, f64) -> Film,
        t_ambient: f64,
    ) {
        let (nx, ny, nz) = (self.nx, self.ny, self.nz);
        let b = &self.body;
        let k = b.conductivity;
        let dz = b.thickness / nz as f64;
        let dy = b.span / ny as f64;
        let rho_c = b.density * b.specific_heat;
        let eps = b.emissivity;
        let old = self.temperature.clone();
        // Per-column geometry and films (evaluated at the start of the step).
        // Cell widths, row-major.
        let dx: Vec<f64> = (0..ny)
            .flat_map(|j| (0..nx).map(move |i| (i, j)))
            .map(|(i, j)| self.width(i, j))
            .collect();
        let mut film_face = vec![(0.0, 0.0); nx * ny];
        let mut film_edge = vec![(0.0, 0.0); ny];
        for j in 0..ny {
            for i in 0..nx {
                film_face[j * nx + i] = face(i, j, old[self.index(i, j, nz - 1)]);
            }
            let t_le = (0..nz).map(|kk| old[self.index(0, j, kk)]).sum::<f64>() / nz as f64;
            film_edge[j] = edge(j, t_le);
        }
        self.face_films.clone_from(&film_face);
        self.edge_films.clone_from(&film_edge);
        // Linearised radiation about the old temperature: q = h_r T − c.
        let rad = |t: f64| {
            let h_r = 4.0 * eps * STEFAN_BOLTZMANN * t.powi(3);
            let q0 = eps * STEFAN_BOLTZMANN * (t.powi(4) - t_ambient.powi(4)) - h_r * t;
            (h_r, q0)
        };
        let t = &mut self.temperature;
        let idx = |i: usize, j: usize, kk: usize| (j * nx + i) * nz + kk;
        for _sweep in 0..400 {
            let mut change: f64 = 0.0;
            for j in 0..ny {
                for i in 0..nx {
                    let ax = dy * dz; // chordwise face area
                    let w = dx[j * nx + i];
                    let az = w * dy; // through-thickness face area
                    let vol = w * dy * dz;
                    let cap = rho_c * vol / dt;
                    // In-plane conductances to neighbours.
                    let gx = |o: usize| k * ax / (0.5 * (w + dx[j * nx + o]));
                    let mut nbr: Vec<(f64, usize, usize)> = Vec::with_capacity(4);
                    if i > 0 {
                        nbr.push((gx(i - 1), i - 1, j));
                    }
                    if i + 1 < nx {
                        nbr.push((gx(i + 1), i + 1, j));
                    }
                    for jn in [j.wrapping_sub(1), j + 1] {
                        if jn < ny {
                            // Same chord fraction in the neighbouring row,
                            // through the mean of the two cells' widths.
                            let wn = dx[jn * nx + i];
                            nbr.push((k * 0.5 * (w + wn) * dz / dy, i, jn));
                        }
                    }
                    // Tridiagonal through the thickness.
                    let gz = k * az / dz;
                    let mut aa = vec![0.0; nz];
                    let mut bb = vec![0.0; nz];
                    let mut cc = vec![0.0; nz];
                    let mut dd = vec![0.0; nz];
                    for kk in 0..nz {
                        bb[kk] = cap;
                        dd[kk] = cap * old[idx(i, j, kk)];
                        for &(g, ii, jj) in &nbr {
                            bb[kk] += g;
                            dd[kk] += g * t[idx(ii, jj, kk)];
                        }
                        if kk > 0 {
                            aa[kk] = -gz;
                            bb[kk] += gz;
                        }
                        if kk + 1 < nz {
                            cc[kk] = -gz;
                            bb[kk] += gz;
                        }
                    }
                    // Both faces: film in series with the half cell, plus
                    // radiation.
                    let (h, tr) = film_face[j * nx + i];
                    let h_eff = if h > 0.0 {
                        1.0 / (1.0 / h + dz / (2.0 * k))
                    } else {
                        0.0
                    };
                    for kk in [0, nz - 1] {
                        let (h_r, q0) = rad(old[idx(i, j, kk)]);
                        bb[kk] += (h_eff + h_r) * az;
                        dd[kk] += (h_eff * tr - q0) * az;
                    }
                    // Leading edge: rounded, area π t / 2 per unit span,
                    // shared over the column's cells.
                    if i == 0 {
                        let (h, tr) = film_edge[j];
                        let a_le = std::f64::consts::PI * b.thickness / 2.0 * dy / nz as f64;
                        let h_eff = if h > 0.0 {
                            1.0 / (1.0 / h + w / (2.0 * k))
                        } else {
                            0.0
                        };
                        for kk in 0..nz {
                            let (h_r, q0) = rad(old[idx(i, j, kk)]);
                            bb[kk] += (h_eff + h_r) * a_le;
                            dd[kk] += (h_eff * tr - q0) * a_le;
                        }
                    }
                    for kk in 1..nz {
                        let w = aa[kk] / bb[kk - 1];
                        bb[kk] -= w * cc[kk - 1];
                        dd[kk] -= w * dd[kk - 1];
                    }
                    let mut new = vec![0.0; nz];
                    new[nz - 1] = dd[nz - 1] / bb[nz - 1];
                    for kk in (0..nz - 1).rev() {
                        new[kk] = (dd[kk] - cc[kk] * new[kk + 1]) / bb[kk];
                    }
                    for kk in 0..nz {
                        let p = idx(i, j, kk);
                        change = change.max((new[kk] - t[p]).abs());
                        t[p] = new[kk];
                    }
                }
            }
            if change < 1e-5 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn erfc(x: f64) -> f64 {
        // Abramowitz and Stegun 7.1.26, |error| < 1.5e-7.
        let t = 1.0 / (1.0 + 0.3275911 * x);
        let p = t
            * (0.254829592
                + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
        p * (-x * x).exp()
    }

    /// Constant flux into the leading edge of a long, uniform, insulated
    /// plate: the semi-infinite solid's solution (Carslaw and Jaeger §2.9).
    #[test]
    fn leading_edge_flux_spreads_like_semi_infinite_solid() {
        let body = FinBody {
            root_chord: 0.4,
            tip_chord: 0.4,
            sweep: 0.0,
            span: 0.02,
            thickness: 0.002,
            conductivity: 200.0,
            density: 2700.0,
            specific_heat: 900.0,
            emissivity: 0.0,
        };
        let (t0, q) = (300.0, 2.0e5);
        for stretch in [1.0, 1.6] {
            let mut f = FinConduction::stretched(body.clone(), 200, 1, 2, stretch, t0);
            // A huge film to a very hot gas approximates a fixed flux q at the
            // edge face (area π t/2 per unit span): h (Tr − T) ≈ h Tr.
            let a_le = std::f64::consts::PI * body.thickness / 2.0;
            let h = 1.0e3;
            let flux_per_span = q * body.thickness; // as if through the flat edge t
            let tr = |tw: f64| tw + flux_per_span / (h * a_le);
            let time = 2.0;
            let dt = 0.01;
            for _ in 0..(time / dt) as usize {
                let t_le = f.temperature[0];
                let r = tr(t_le);
                f.step(dt, &|_, _, _| (0.0, t0), &|_, _| (h, r), t0);
            }
            let alpha = body.conductivity / (body.density * body.specific_heat);
            let s = 2.0 * (alpha * time).sqrt();
            for xs in [0.0, 0.01, 0.03] {
                let i = (0..f.nx)
                    .min_by(|&a, &b| {
                        (f.run_length(a, 0) - xs)
                            .abs()
                            .total_cmp(&(f.run_length(b, 0) - xs).abs())
                    })
                    .unwrap();
                let x = f.run_length(i, 0);
                let exact = t0
                    + 2.0 * q / body.conductivity
                        * (alpha * time / std::f64::consts::PI).sqrt()
                        * (-(x * x) / (s * s)).exp()
                    - q * x / body.conductivity * erfc(x / s);
                let got = f.mid_temperature(i, 0);
                assert!(
                    (got - exact).abs() < 0.03 * (exact - t0) + 0.05,
                    "stretch {stretch}, x {x}: {got} vs {exact}"
                );
            }
        }
    }

    /// With the same film on both faces and no edge heating, every column
    /// matches the 1D wall model (half the thickness, adiabatic mid-plane).
    #[test]
    fn uniform_faces_match_1d_wall() {
        use crate::thermal::{Layer, Wall};
        let body = FinBody {
            root_chord: 0.1,
            tip_chord: 0.06,
            sweep: 0.03,
            span: 0.08,
            thickness: 0.003,
            conductivity: 0.3,
            density: 1850.0,
            specific_heat: 1000.0,
            emissivity: 0.85,
        };
        let mut f = FinConduction::new(body.clone(), 6, 4, 12, 290.0);
        let mut w = Wall::new(
            &[Layer {
                thickness: body.thickness / 2.0,
                conductivity: body.conductivity,
                density: body.density,
                specific_heat: body.specific_heat,
            }],
            body.emissivity,
            6,
            290.0,
        );
        let (h, tr) = (300.0, 600.0);
        for _ in 0..500 {
            f.step(0.02, &|_, _, _| (h, tr), &|_, _| (0.0, 290.0), 290.0);
            w.step(0.02, h, tr, 290.0);
        }
        // An interior column, far from the (unheated) leading edge.
        let got = f.temperature[f.index(4, 2, 11)];
        let want = w.temperature[0];
        assert!((got - want).abs() < 1.0, "{got} vs {want}");
        let mid = f.mid_temperature(4, 2);
        assert!(
            (mid - w.inner_temperature()).abs() < 1.0,
            "{mid} vs {}",
            w.inner_temperature()
        );
    }
}
