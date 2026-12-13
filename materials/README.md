# Materials database format

One TOML file per material in `library/`, named `<id>.toml`. All values in
SI units; temperatures in kelvin. `cargo test` loads and validates every
file.

```toml
id = "west-105-205"            # must match the file name
name = "WEST SYSTEM 105/205 epoxy (fast)"
category = "resin"             # metal, composite, resin, plastic, wood, paper, adhesive, ...
description = "..."

[sources.west-tds]             # every value cites one of these keys
title = "..."
url = "https://..."
accessed = "2026-12-12"

[properties.tensile_strength]
unit = "Pa"                    # must match the unit list below
value = 5.4469e7               # a single value, valid from -40 °C to +40 °C ...
valid_range = [233.15, 313.15] # ... unless a valid_range is given
basis = "typical"              # typical | minimum | a-basis | b-basis | derived
source = "west-tds"
note = "7,900 psi, ASTM D638."

[properties.youngs_modulus]
unit = "Pa"
curve = [[293.15, 70e9], [473.15, 60e9]]   # or a temperature curve, linear between points
source = "..."

[limits.glass_transition]      # temperature limits, K
value = 334.26
source = "west-tds"
```

## Properties and units

| Property | Unit |
| --- | --- |
| density | kg/m^3 |
| specific_heat | J/(kg*K) |
| conductivity | W/(m*K) |
| emissivity | 1 |
| youngs_modulus, shear_modulus, flexural_modulus | Pa |
| tensile_strength, yield_strength, compressive_strength, flexural_strength, shear_strength | Pa |
| poisson_ratio, elongation | 1 |
| thermal_expansion | 1/K |

Limits: `glass_transition`, `glass_transition_onset`, `glass_transition_wet`,
`heat_deflection`, `max_service`, `melting`, `char_onset`.

## Why values are never extrapolated

A safety check asks for strength at the part's peak temperature. If the
database only has room-temperature data, the lookup fails and the check is
reported as "no data" rather than silently passing with cold-material
strength. Adding a temperature curve is how a material earns a verdict when
hot.

## Contributing data

Use manufacturer data sheets, NASA/NACA reports or your own coupon tests
(describe the test in `note`). Do not copy MMPDS or MatWeb tables; their
terms do not allow redistribution.

## Gaps in the seed library

- No elevated-temperature curves yet for any material.
- G10/FR-4: tensile modulus, shear modulus, conductivity and Tg not stated by the source.
- WEST SYSTEM: modulus units not printed for some entries (psi assumed, noted per value).
- Still needed: carbon/epoxy laminates, ABS, nylon, 7075-T6, more structural adhesives (e.g. JB Weld, Proline 4500), high-Tg epoxies (e.g. Aeropoxy, Cotronics).
- Lines are rated by the seller (Kevlar, Spectra, nylon, elastic) or by MIL-C-5651; OpenRocket's own stock cord materials ("Elastic cord (round 2mm, 1/16 in)", "Kevlar thread 800") have no rating anyone publishes, so they stay NO DATA until you assign a rated entry.
- Eye bolts are rated at their working load limit (a fifth of breaking), so their checks are conservative. Adhesive shear strengths are lap shear on aluminium; paper tubes tear before the glue does.
