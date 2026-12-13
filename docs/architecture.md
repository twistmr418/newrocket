# Architecture

The full plan lives in the project doc "Plan: a better OpenRocket with
thermal and stress analysis". This file records what the code follows.

Pipeline, one pass per flight or Monte Carlo run:

```
design model -> aerodynamics -> 6-DOF flight -> aerothermal -> loads and stress -> safety checks -> maps and report
                                                     ^                ^                  ^
                                                     +------ materials database ---------+
```

| Layer | Choice | Status |
| --- | --- | --- |
| Physics core | Rust (`crates/nr-core`) | Atmosphere, aerothermal correlations, closed-form structures, safety, materials |
| Scripting API | Python via PyO3 + maturin (`crates/nr-py`) | First functions exposed |
| Meshing and FEA | Gmsh, CalculiX, FEniCSx (Phase 3) | Not started |
| Interface | TypeScript, React, Three.js in Tauri (Phase 4; viewer in Phase 1) | Not started |
| Project files | Zipped JSON with schema version; `.ork` import | Not started |

## Decisions

- Licence GPL-3.0-or-later (decided 13 Dec 2026). OpenRocket code may be ported; keep its copyright notices on ported files.
- Users: hobby and high-power flyers first, university supersonic teams in full scope.
- Core language: Rust; Phase 1 checker may be prototyped in Python.
- Units: SI inside the code; conversion only at the edges (file import, UI).
- Materials are never extrapolated beyond stated temperature ranges.
