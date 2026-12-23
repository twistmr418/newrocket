//! Transient 1D conduction through a layered wall.
//!
//! The outer face takes convective heating h (T_r − T) and radiates to the
//! surroundings; the inner face is adiabatic (no heat leaves into the
//! rocket's interior), which makes inner temperatures conservative. Solved
//! with an implicit finite-volume scheme, unconditionally stable, with
//! radiation linearised about the previous step.

use crate::constants::STEFAN_BOLTZMANN;

/// One layer of the wall, outermost first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Thickness, m.
    pub thickness: f64,
    /// Thermal conductivity, W/(m·K).
    pub conductivity: f64,
    /// Density, kg/m³.
    pub density: f64,
    /// Specific heat, J/(kg·K).
    pub specific_heat: f64,
}

/// Value halfway along evenly spaced cell-centre values.
pub(crate) fn halfway(cells: &[f64]) -> f64 {
    let n = cells.len();
    if n.is_multiple_of(2) {
        0.5 * (cells[n / 2 - 1] + cells[n / 2])
    } else {
        cells[n / 2]
    }
}

/// Wall state: node temperatures through the thickness, outer face first.
#[derive(Debug, Clone)]
pub struct Wall {
    /// Cell thickness, m.
    dx: Vec<f64>,
    /// Cell heat capacity per unit area, J/(m²·K).
    cap: Vec<f64>,
    /// Conductance between cell i and i+1 per unit area, W/(m²·K).
    cond: Vec<f64>,
    /// Conductance from the outer surface to the first cell centre.
    surface_cond: f64,
    pub emissivity: f64,
    /// Cell-centre temperatures, K.
    pub temperature: Vec<f64>,
    /// Scratch for the tridiagonal solve (kept to avoid allocating per step).
    scratch: Vec<[f64; 4]>,
}

impl Wall {
    /// Build a wall with about `cells_per_layer` cells in each layer, all at
    /// `initial` K.
    pub fn new(layers: &[Layer], emissivity: f64, cells_per_layer: usize, initial: f64) -> Self {
        assert!(!layers.is_empty() && cells_per_layer > 0);
        let mut dx = Vec::new();
        let mut k = Vec::new();
        let mut cap = Vec::new();
        for l in layers {
            assert!(
                l.thickness > 0.0
                    && l.conductivity > 0.0
                    && l.density > 0.0
                    && l.specific_heat > 0.0,
                "invalid layer {l:?}"
            );
            let d = l.thickness / cells_per_layer as f64;
            for _ in 0..cells_per_layer {
                dx.push(d);
                k.push(l.conductivity);
                cap.push(l.density * l.specific_heat * d);
            }
        }
        let cond = (0..dx.len().saturating_sub(1))
            .map(|i| 1.0 / (0.5 * dx[i] / k[i] + 0.5 * dx[i + 1] / k[i + 1]))
            .collect();
        let surface_cond = k[0] / (0.5 * dx[0]);
        let n = dx.len();
        Wall {
            dx,
            cap,
            cond,
            surface_cond,
            emissivity,
            temperature: vec![initial; n],
            scratch: vec![[0.0; 4]; n],
        }
    }

    /// Outer-surface temperature, K, from the first cell and the last surface flux.
    pub fn surface_temperature(&self, h: f64, t_recovery: f64) -> f64 {
        // Steady split of the convective flux across the half cell.
        let t1 = self.temperature[0];
        (self.surface_cond * t1 + h * t_recovery) / (self.surface_cond + h)
    }

    /// Inner-face (back) temperature, K.
    pub fn inner_temperature(&self) -> f64 {
        *self.temperature.last().expect("non-empty")
    }

    /// Temperature halfway through the wall, K.
    pub fn mid_temperature(&self) -> f64 {
        halfway(&self.temperature)
    }

    /// Total thickness, m.
    pub fn thickness(&self) -> f64 {
        self.dx.iter().sum()
    }

    /// Advance by `dt` seconds with heat transfer coefficient `h` driving
    /// towards `t_recovery`, radiating to `t_ambient`.
    pub fn step(&mut self, dt: f64, h: f64, t_recovery: f64, t_ambient: f64) {
        let n = self.temperature.len();
        // Surface boundary: convection in series with the half-cell
        // conductance, plus linearised radiation from the first cell.
        let h_eff = if h > 0.0 {
            1.0 / (1.0 / h + 1.0 / self.surface_cond)
        } else {
            0.0
        };
        let t0 = self.temperature[0];
        let h_rad = 4.0 * self.emissivity * STEFAN_BOLTZMANN * t0.powi(3);
        let q_rad_lin =
            self.emissivity * STEFAN_BOLTZMANN * (t0.powi(4) - t_ambient.powi(4)) - h_rad * t0;
        // Tridiagonal system a_i T_{i-1} + b_i T_i + c_i T_{i+1} = d_i,
        // rows [a, b, c, d] in the scratch buffer.
        let rows = &mut self.scratch;
        for (i, row) in rows.iter_mut().enumerate().take(n) {
            let m = self.cap[i] / dt;
            let mut r = [0.0, m, 0.0, m * self.temperature[i]];
            if i > 0 {
                r[0] = -self.cond[i - 1];
                r[1] += self.cond[i - 1];
            }
            if i + 1 < n {
                r[2] = -self.cond[i];
                r[1] += self.cond[i];
            }
            *row = r;
        }
        rows[0][1] += h_eff + h_rad;
        rows[0][3] += h_eff * t_recovery - q_rad_lin;
        // Thomas algorithm.
        for i in 1..n {
            let w = rows[i][0] / rows[i - 1][1];
            rows[i][1] -= w * rows[i - 1][2];
            rows[i][3] -= w * rows[i - 1][3];
        }
        let t = &mut self.temperature;
        t[n - 1] = rows[n - 1][3] / rows[n - 1][1];
        for i in (0..n - 1).rev() {
            t[i] = (rows[i][3] - rows[i][2] * t[i + 1]) / rows[i][1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aluminium(thickness: f64) -> Layer {
        Layer {
            thickness,
            conductivity: 152.0,
            density: 2700.0,
            specific_heat: 897.0,
        }
    }

    #[test]
    fn thin_metal_wall_matches_lumped_solution() {
        let mut w = Wall::new(&[aluminium(0.0015)], 0.0, 4, 290.0);
        for _ in 0..2000 {
            w.step(0.01, 120.0, 520.0, 290.0);
        }
        let cap: f64 = 2700.0 * 897.0 * 0.0015;
        let exact = 520.0 + (290.0 - 520.0) * (-120.0 * 20.0 / cap).exp();
        assert!(
            (w.inner_temperature() - exact).abs() < 0.3,
            "{} vs {exact}",
            w.inner_temperature()
        );
    }

    #[test]
    fn energy_is_conserved_without_heating() {
        let layers = [
            aluminium(0.001),
            Layer {
                thickness: 0.002,
                conductivity: 0.3,
                density: 1200.0,
                specific_heat: 1100.0,
            },
        ];
        let mut w = Wall::new(&layers, 0.0, 10, 300.0);
        w.temperature[0] = 400.0;
        let energy = |w: &Wall| {
            w.temperature
                .iter()
                .zip(&w.cap)
                .map(|(t, c)| t * c)
                .sum::<f64>()
        };
        let e0 = energy(&w);
        for _ in 0..1000 {
            w.step(0.01, 0.0, 300.0, 300.0);
        }
        assert!((energy(&w) - e0).abs() / e0 < 1e-9);
    }
}
