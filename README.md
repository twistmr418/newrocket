# newrocket (working name)

An open-source rocket flight simulator that tells you whether each part of
your rocket will survive the flight: skin temperatures, stresses, fin
flutter and a margin of safety for every part in its chosen material, at
the temperature it actually reaches.

It is a successor to [OpenRocket](https://github.com/openrocket/openrocket),
licensed GPLv3 so OpenRocket's proven code can be reused, and it will import
`.ork` designs.

**Status: Phase 1 in progress.** Reads OpenRocket designs and flights; the
physics core has its first models, each checked against reference cases.
The per-part safety report and viewer are next. See the [roadmap](docs/roadmap.md).

## What is here

| Path | Contents |
| --- | --- |
| `crates/nr-core` | Rust physics core: US Standard Atmosphere 1976, aerothermal heating (recovery temperature, flat-plate and cone heating with Eckert reference temperature, stagnation point, thin-skin wall response), tube stress and shell buckling, fin flutter, margin-of-safety verdicts, materials database loader |
| `crates/nr-core` (io) | Reads OpenRocket `.ork` designs (ZIP, gzip or XML; all part positions verified against OpenRocket) with their stored flights, and OpenRocket CSV flight exports in any units |
| `crates/nr-cli` | `nr inspect design.ork`: parts, sizes, materials and stored flights |
| `crates/nr-py` | Python bindings (`import newrocket`) built with maturin |
| `materials/library` | Materials database, one TOML file per material, every value sourced |
| `validation/cases` | Reference cases run by `cargo test` |
| `validation/hand_calcs` | Independent Python hand calculations behind the hand-calculation cases |
| `docs` | Architecture and roadmap |

## Build and test

```sh
cargo test                         # core unit tests, all reference cases, all materials

# Python bindings
python -m venv .venv && . .venv/bin/activate
pip install maturin pytest
(cd crates/nr-py && maturin develop)
python -m pytest python/tests
```

```python
import newrocket as nr
nr.recovery_temperature(288.15, mach=2.0)          # 493.8 K
nr.material_property("materials/library", "west-105-205", "tensile_strength", 360.0)
# ValueError: no data at 360 K: room-temperature data is never used for a hot part
```

## Rules of the project

1. SI units everywhere inside the code.
2. Every physics model ships with at least one reference case in
   `validation/cases`, from a published source, an analytic solution or an
   independent hand calculation.
3. Every material value names its source. Property values are never
   extrapolated beyond their stated temperature range.
4. A safety verdict is an engineering estimate, not a certification.

## Licence

GPL-3.0-or-later. See [LICENSE](LICENSE).
