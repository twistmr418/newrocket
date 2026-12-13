# Validation suite

Every file in `cases/` is a reference case that `cargo test` runs:

```toml
id = "flutter-g10-3mm"
model = "structures.flutter_speed"   # model names are listed in crates/nr-core/src/validation.rs
description = "..."
reference = "where the expected values come from"
reference_kind = "hand-calculation"  # published | analytic | hand-calculation | flight-data | cross-code

[inputs]
root_chord_m = 0.15                  # SI, unit in the name

[expected]
flutter_speed_m_s = { value = 389.3671, rel_tol = 1e-5 }   # rel_tol and/or abs_tol required
```

Hand-calculation cases are computed in `hand_calcs/hand_calcs.py`, written
separately from the Rust code so one mistake is not copied into both.

## Current coverage

| Model | Cases | Kind |
| --- | --- | --- |
| US Standard Atmosphere 1976 | sea level, 11, 20, 30 km | published table |
| Recovery temperature | Mach 2 turbulent, Mach 3 laminar | hand calculation |
| Thin-skin wall heating | aluminium skin, 20 s | analytic |
| Fin flutter | 3 mm fin at 3 km | hand calculation |
| Tube stress and SP-8007 buckling | 54 mm tube | hand calculation |
| Margin of safety | basic | hand calculation |

## Next cases (Phase 1)

- Flat-plate and cone heating against published NASA/NACA wind-tunnel or flight heating data.
- Flutter against documented fin failures and NACA TN 4197 test points.
- OpenRocket cross-code cases: run OpenRocket (separate process) on a library of
  reference designs and store apogee, max velocity and Mach history as
  `cross-code` cases. Allowed under the GPL whatever is linked.
- Flight-data cases from user flights with known outcomes (survived, fin
  flutter, softened fillets).
