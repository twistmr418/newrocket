//! Physics core of the rocket simulator.
//!
//! All quantities are SI: metres, seconds, kilograms, kelvin, pascals, watts.
//! Every public model has at least one reference case in `validation/cases`.

pub mod aero;
pub mod aerothermal;
pub mod analysis;
pub mod atmosphere;
pub mod control;
pub mod datasheet;
pub mod design;
pub mod designfile;
pub mod drag;
pub mod fea;
pub mod fields;
pub mod flightcsv;
pub mod flightlog;
pub mod flutter;
pub mod heating;
pub mod laminate;
pub mod loads;
pub mod materials;
pub mod montecarlo;
pub mod motor;
pub mod motordb;
pub mod naca1307;
pub mod nosefit;
pub mod optimize;
pub mod ork;
pub mod orkbuild;
pub mod orkedit;
pub mod plugin;
pub mod rail;
pub mod recovery;
pub mod report;
pub mod rocksim;
pub mod safety;
pub mod separation;
pub mod shapes;
pub mod shock;
pub mod sim;
pub mod stability;
pub mod stepexport;
pub mod strength;
pub mod structures;
pub mod templates;
pub mod thermal;
pub mod turbulence;
pub mod validation;

/// Physical constants used across modules.
pub mod body_freedom;
pub mod check;
pub mod conduction;
pub mod presets;
pub mod viewer;
pub mod constants {
    /// Specific gas constant of dry air, J/(kg·K) (US Standard Atmosphere 1976).
    pub const R_AIR: f64 = 287.052_87;
    /// Ratio of specific heats for air.
    pub const GAMMA_AIR: f64 = 1.4;
    /// Specific heat of air at constant pressure, J/(kg·K).
    pub const CP_AIR: f64 = 1004.685;
    /// Standard gravity, m/s².
    pub const G0: f64 = 9.806_65;
    /// Stefan–Boltzmann constant, W/(m²·K⁴).
    pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;
    /// Effective Earth radius used for geopotential altitude, m.
    pub const EARTH_RADIUS: f64 = 6_356_766.0;
}
