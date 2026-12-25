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

- Elevated-temperature curves so far: 6061-T6 and 7075-T6 aluminium (NASA Materials Data Handbooks) and the 3M DP420 adhesive; composites use the Chamis fit with the resin Tg.
- G10/FR-4: the in-plane shear modulus is that of a close relative (E-765/7781 woven glass-epoxy, NCAMP), to 82 °C. The expansion coefficient is only at room temperature. [docs/coupon-tests.md](../docs/coupon-tests.md) has a strip-torsion test for your own sheet.
- WEST SYSTEM: modulus units not printed for some entries (psi assumed, noted per value).
- Still needed: nylon strength, more structural adhesives (JB Weld and Proline 4500 publish no lap-shear figures we can cite), high-temperature epoxies such as Cotronics (their data sheets do not pair values with labels).
- Hot strength of 3D-printed PETG and ABS: tensile strength and modulus to 76.7 °C from printed bars tested hot (Sehhat et al. 2022). PLA: to 50 °C (Pelin et al. 2023). Polycarbonate: strength to 71 °C from the fit to US Army tests on Makrolon (ARL-TR-5899), stiffness to 82 °C from the Lexan design guide.
- Hot strength: wood follows the USDA Wood Handbook table 5-15 to 50 °C and the same straight line on to 100 °C, which the handbook's text supports. Paper and paperboard: compressive strength and stiffness to 168 °C, scaled by the loss Linvill and Östlund (2014) measured on kraft paper, read from their graphs. Rocket tubes are glued and wound, so the oven bend test in [docs/coupon-tests.md](../docs/coupon-tests.md) is still worth doing on your own tube.
- Phenolic: to 93 °C, scaled by NACA tests on phenolic laminates (TN 1550 and TN 1054).
- Hardwood and plywood: the shear modulus is the low end of the class (basswood, Wood Handbook). Birch plywood is stiffer.
- Composites with a hand-layup epoxy lose all strength in the Chamis fit at the resin's Tg. One supersonic rocket that survived would fail this check with either library resin; see [docs/validation-flights.md](../docs/validation-flights.md).
- MDF: bending strength and stiffness only; no shear modulus, conductivity or specific heat.
- 7075-T6 specific heat: Wikipedia's 714.8 J/(kg·K) is used because the NASA handbook gives a value (963) only at 100 °C; the lower value makes heating conservative.
- Lines are rated by the seller (Kevlar, Spectra, nylon, elastic) or by MIL-C-5651; OpenRocket's own stock cord materials ("Elastic cord (round 2mm, 1/16 in)", "Kevlar thread 800") have no rating anyone publishes, so they stay NO DATA until you assign a rated entry.
- Eye bolts are rated at their working load limit (a fifth of breaking), so their checks are conservative. Adhesive shear strengths are lap shear on aluminium; paper tubes tear before the glue does.
