//! Finite-element analysis of rocket parts: structured shell meshes solved
//! with CalculiX, for stress, buckling and vibration where the closed-form
//! checks in [`crate::structures`] are too coarse (laminates, cut-outs,
//! uneven heating, fins of any planform).

pub mod ccx;
pub mod mesh;
