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
| Fin flutter in flight | nine wings NACA flew to flutter or failure, 1947–1950, see [flutter_flights/](flutter_flights/README.md) | flight data |
| Tube stress and SP-8007 buckling | 54 mm tube | hand calculation |
| Margin of safety | basic | hand calculation |
| `.ork` reader: part positions and lengths | 311 parts in 16 OpenRocket examples | cross-code (OpenRocket) |
| `.ork` reader: stored flight data | 16 examples | cross-code (OpenRocket summary) |
| CSV flight reader, SI and imperial | 1 flight, 10 columns | cross-code (OpenRocket exporter) |
| Layered-wall conduction | semi-infinite slab; thin metal wall; energy conservation | analytic |
| Stagnation heating (sphere, swept cylinder) | Mach 2 tip, Mach 3 leading edge | hand calculation |
| Composite hot-strength retention (Chamis fit) | NASA TM-83320 worked example, P/P0 = 0.543 | published |
| Part masses and CGs | 278 parts in 16 OpenRocket examples: 97 % within 5 %, total within 2 % | cross-code (OpenRocket) |
| Flight loads | every stored flight: tail carries exactly the thrust and no bending moment (free-body closure); modelled CP within 5 % of length of OpenRocket's in 80 % of flights | closure + cross-code |
| Skin heating in supersonic free flight | NASA TN D-888 cone to Mach 5.2 (laminar and turbulent stations) and NASA Memo 12-15-58L aluminium wing to Mach 2.22: temperature rise within 3–16 %, see [flight_heating/](flight_heating/README.md) | flight data |
| Heating along stored flights | every station of every OpenRocket example stays between the coldest air and the hottest total temperature; faster flight heats more | physical bounds |

## Next cases (Phase 1)

- Stagnation heating (nose tips, fin leading edges) against published NASA/NACA flight data. Flat-plate and cone heating are done ([flight_heating/](flight_heating/README.md)).
- Flutter against documented fin failures and NACA TN 4197 test points.
- Flight-data cases from user flights with known outcomes (survived, fin
  flutter, softened fillets).
