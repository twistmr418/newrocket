# Roadmap

| Phase | Weeks | Goal | Gate to next phase |
| --- | --- | --- | --- |
| 0. Foundations | 1-3 | Repository, CI, materials format, validation suite | Licence chosen, reference cases running in CI |
| 1. MVP: Will it survive? | 4-13 | Import .ork and OpenRocket flight CSV; heating; loads and beam stress; flutter; buckling; materials v1; safety report; 3D heat and margin map | Verdicts match hand calculations and 3 flown rockets |
| 2. Own flight core | 14-30 | Rust 6-DOF with variable mass, layered aerodynamics, adaptive integrator, Monte Carlo, Python API, flight-log import | Apogee within 2 % of OpenRocket on 20 reference designs |
| 3. FEA and composites | 31-44 | Gmsh + CalculiX thermo-mechanical and buckling, ply failure, modal flutter, 2D/3D conduction | FEA within 5 % of closed-form benchmarks |
| 4. Full app 1.0 | 45-60 | Designer, .ork round trip, plugins, community materials database, installers | Release |

Durations assume about two developers working half-time.

## Phase 0 checklist

- [x] GPLv3 licence
- [x] Rust workspace with physics core and Python bindings
- [x] CI: format, lint, tests, Python bindings
- [x] Materials database format, loader, validation, 4 sourced seed materials
- [x] Validation suite: 10 reference cases (published, analytic, hand calculation)
- [ ] Push to GitHub and turn on CI
- [ ] OpenRocket cross-code harness (run OpenRocket headless on reference designs)
- [ ] Grow materials library (see materials/README.md gaps)

## Phase 1 first tasks

1. `.ork` reader: unzip, parse the XML component tree into the design model (geometry, materials, fin planforms, wall thicknesses).
2. OpenRocket flight CSV reader: time, altitude, velocity, Mach, angle of attack, accelerations.
3. Station model: split each component's surface into stations with running length from its leading edge.
4. 1D layered-wall transient conduction (finite differences) for composites.
5. Load-case extraction and shear/moment diagrams.
6. Per-part safety report (JSON first, then PDF) and a minimal Three.js viewer.
