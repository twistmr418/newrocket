//! Structured quadratic shell meshes (CalculiX S8R: 8-node quadrilaterals)
//! for the shapes rockets are made of: tubes, cones and flat fins.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

/// Nodes and 8-node shell elements, with named node sets.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub nodes: Vec<[f64; 3]>,
    /// Corners counter-clockwise, then mid-side nodes (1-2, 2-3, 3-4, 4-1),
    /// zero-based node indices. The shell normal follows the corner order.
    pub elements: Vec<[usize; 8]>,
    pub node_sets: BTreeMap<String, Vec<usize>>,
}

impl Mesh {
    /// A grid of `nu` × `nv` elements over `f(u, v)`, u and v in [0, 1].
    /// With `wrap_u` the u = 1 edge is joined to u = 0 (a closed tube).
    /// Node sets: `u0`, `u1`, `v0`, `v1` along the four edges (no `u` sets
    /// when wrapped).
    pub fn grid(nu: usize, nv: usize, wrap_u: bool, f: impl Fn(f64, f64) -> [f64; 3]) -> Mesh {
        assert!(nu >= 1 && nv >= 1 && (!wrap_u || nu >= 3));
        let (gu, gv) = (2 * nu + usize::from(!wrap_u), 2 * nv + 1);
        let mut id = vec![usize::MAX; gu * gv];
        let mut m = Mesh::default();
        for j in 0..gv {
            for i in 0..gu {
                if i % 2 == 1 && j % 2 == 1 {
                    continue; // S8R has no centre node
                }
                id[j * gu + i] = m.nodes.len();
                m.nodes
                    .push(f(i as f64 / (2 * nu) as f64, j as f64 / (2 * nv) as f64));
            }
        }
        let at = |i: usize, j: usize| id[j * gu + (i % gu)];
        for ev in 0..nv {
            for eu in 0..nu {
                let (i, j) = (2 * eu, 2 * ev);
                m.elements.push([
                    at(i, j),
                    at(i + 2, j),
                    at(i + 2, j + 2),
                    at(i, j + 2),
                    at(i + 1, j),
                    at(i + 2, j + 1),
                    at(i + 1, j + 2),
                    at(i, j + 1),
                ]);
            }
        }
        let edge = |pick: &dyn Fn(usize, usize) -> bool| -> Vec<usize> {
            let mut v: Vec<usize> = (0..gv)
                .flat_map(|j| (0..gu).map(move |i| (i, j)))
                .filter(|&(i, j)| pick(i, j))
                .map(|(i, j)| id[j * gu + i])
                .filter(|&n| n != usize::MAX)
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        m.node_sets.insert("v0".into(), edge(&|_, j| j == 0));
        m.node_sets.insert("v1".into(), edge(&|_, j| j == gv - 1));
        if !wrap_u {
            m.node_sets.insert("u0".into(), edge(&|i, _| i == 0));
            m.node_sets.insert("u1".into(), edge(&|i, _| i == gu - 1));
        }
        m
    }

    /// A tube of radius `r` along x from 0 to `length`: `n_circ` elements
    /// round, `n_axial` along. Normals point outwards. Sets: `v0` (x = 0),
    /// `v1` (x = length).
    pub fn tube(r: f64, length: f64, n_circ: usize, n_axial: usize) -> Mesh {
        Mesh::frustum(r, r, length, n_circ, n_axial)
    }

    /// A cone frustum from radius `r0` at x = 0 to `r1` at x = `length`.
    pub fn frustum(r0: f64, r1: f64, length: f64, n_circ: usize, n_axial: usize) -> Mesh {
        // u runs round the axis, v along it; u × v points outwards.
        Mesh::grid(n_circ, n_axial, true, |u, v| {
            let (a, r) = (TAU * u, r0 + (r1 - r0) * v);
            [length * v, -r * a.sin(), r * a.cos()]
        })
    }

    /// A shell of revolution round the x axis, radius `r(x)` for x from
    /// `x0` to `x1`. Normals point outwards. Sets: `v0` (x = x0), `v1`
    /// (x = x1).
    pub fn revolution(
        r: impl Fn(f64) -> f64,
        x0: f64,
        x1: f64,
        n_circ: usize,
        n_axial: usize,
    ) -> Mesh {
        Mesh::grid(n_circ, n_axial, true, |u, v| {
            let x = x0 + (x1 - x0) * v;
            let (a, r) = (TAU * u, r(x));
            [x, -r * a.sin(), r * a.cos()]
        })
    }

    /// A trapezoid fin in the x–y plane: root along x from 0 to
    /// `root_chord` at y = 0, tip at y = `span` from `sweep` to
    /// `sweep + tip_chord`. Sets: `v0` (root), `v1` (tip), `u0` (leading
    /// edge), `u1` (trailing edge).
    pub fn trapezoid(
        root_chord: f64,
        tip_chord: f64,
        sweep: f64,
        span: f64,
        n_chord: usize,
        n_span: usize,
    ) -> Mesh {
        Mesh::grid(n_chord, n_span, false, |u, v| {
            let lead = sweep * v;
            let chord = root_chord + (tip_chord - root_chord) * v;
            [lead + chord * u, span * v, 0.0]
        })
    }

    pub fn set(&self, name: &str) -> &[usize] {
        self.node_sets.get(name).map_or(&[], |v| v.as_slice())
    }

    /// Unit normal of an element from its corner diagonals.
    pub fn element_normal(&self, e: usize) -> [f64; 3] {
        let n = |k: usize| self.nodes[self.elements[e][k]];
        let (a, b, c, d) = (n(0), n(1), n(2), n(3));
        let u = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let w = [d[0] - b[0], d[1] - b[1], d[2] - b[2]];
        let x = [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ];
        let l = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
        [x[0] / l, x[1] / l, x[2] / l]
    }

    /// Area of each element (from its corners, split in two triangles).
    pub fn element_area(&self, e: usize) -> f64 {
        let n = |k: usize| self.nodes[self.elements[e][k]];
        let tri = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let x = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            0.5 * (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt()
        };
        tri(n(0), n(1), n(2)) + tri(n(0), n(2), n(3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tube_has_closed_seam_and_right_area() {
        let (r, l) = (0.05, 0.4);
        let m = Mesh::tube(r, l, 16, 10);
        // Corner rows: 16 × 11 corner nodes + 16 × 11 mid-round + 16 × 10 mid-axial.
        assert_eq!(m.nodes.len(), 16 * 11 * 2 + 16 * 10);
        assert_eq!(m.elements.len(), 160);
        let area: f64 = (0..m.elements.len()).map(|e| m.element_area(e)).sum();
        // Flat facets: the polygon's perimeter, not the circle's.
        let poly = 16.0 * 2.0 * r * (std::f64::consts::PI / 16.0).sin() * l;
        assert!((area / poly - 1.0).abs() < 1e-9, "{area} vs {poly}");
        assert_eq!(m.set("v0").len(), 32);
        assert!(m.set("v0").iter().all(|&n| m.nodes[n][0].abs() < 1e-12));
    }

    #[test]
    fn trapezoid_area() {
        let m = Mesh::trapezoid(0.1, 0.05, 0.04, 0.08, 6, 5);
        let area: f64 = (0..m.elements.len()).map(|e| m.element_area(e)).sum();
        assert!((area - 0.5 * (0.1 + 0.05) * 0.08).abs() < 1e-12);
        assert_eq!(m.set("v0").len(), 13);
    }
}
