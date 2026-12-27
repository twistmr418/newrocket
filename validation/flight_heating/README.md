# Skin heating against NASA free-flight tests

Two rocket-propelled models flown by NASA Langley at Wallops Island, with
skin temperatures measured by thermocouples, are used to check RocketCooker's
heating model at supersonic speed. `crates/nr-core/tests/nasa_flight_heating.rs`
drives the same correlations `nr check` uses along the measured trajectory
and compares the simulated skin temperature with the measured one.

Both reports are US government works on the NASA Technical Reports Server.
Their figures were digitised for this repository (scripts not kept; every
point was checked by overlaying it on the scan). The CSV headers give the
source figure and the reading error.

## Cases

| Case | Flight | Surface | Skin | Stations |
| --- | --- | --- | --- | --- |
| [NASA TN D-888](https://ntrs.nasa.gov/citations/19980235513) (Rumsey and Lee, 1961) | Three stages, Mach 0.8 → 5.2 in 9 s, 4–13 km | 15° (total angle) sharp cone, polished | Inconel, 0.027 in | 6.5 in from the tip (laminar throughout) and 29 in (transitional, then turbulent) |
| [NASA Memo 12-15-58L](https://ntrs.nasa.gov/citations/19980232232) (Stephens, 1959) | Two stages, Mach 2.04 → 1.55 → 2.22, about 2 km | Unswept wing (a fin) with a 5 % circular-arc section, 20 in chord | 2024-T3 aluminium, 0.064 in | 5, 10 and 15 in behind the leading edge (turbulent) |

Model inputs:

- Edge conditions: Taylor–Maccoll on the cone (`shock::tangent_cone`), and
  shock–expansion on the wing (`shock::tangent_wedge` at the leading edge,
  then `shock::expand` round the arc), as in both reports.
- Free stream: TN D-888 gives Mach and altitude, so the US Standard
  Atmosphere 1976 is used (the report used the day's measured atmosphere,
  which it does not tabulate). The wing report gives Mach, stagnation
  temperature and dynamic pressure, from which static temperature and
  pressure follow exactly.
- Heating: Eckert reference-temperature flat plate (`aerothermal::flat_plate`),
  with the cone factor on the cone (`aerothermal::sharp_cone`), in the
  boundary-layer state the report measured.
- Skin: thin wall (`aerothermal::ThinSkin`). Inconel: 8,470 kg/m³ (Special
  Metals, alloy 600) and the specific-heat curve of NACA RM L55A14a figure 5;
  emissivity 0.3 as in the report. 2024-T3: 2,770 kg/m³ and 875 J/(kg·K) at
  20 °C (ASM Handbook vol. 2); no radiation, as in the report.
- Each run starts from the measured skin temperature when the data start
  (15 s for the cone, 3.25 s for the wing, where its trajectory figure
  begins).

## Results

Temperature rise over the measured period, simulated against measured:

| Station | Measured rise | Simulated rise | Largest error along the flight |
| --- | --- | --- | --- |
| Cone 6.5 in, laminar | 201 K | 220 K (+9 %) | 12 % of the rise |
| Cone 6.5 in, turbulent (the `nr check` default) | 201 K | 522 K (+160 %) | conservative by design |
| Cone 29 in, turbulent | 457 K | 470 K (+3 %) | 10 % of the rise |
| Wing 5 in, turbulent | 107 K | 120 K (+12 %) | 13 % of the rise |
| Wing 10 in, turbulent | 103 K | 119 K (+16 %) | 16 % of the rise |
| Wing 15 in, turbulent | 98 K | 113 K (+15 %) | 15 % of the rise |

The test asserts the rise within 25 % and every point within 25 % of the
rise, and on the wing that the model is not below the measurement.

What this shows:

- With the right boundary-layer state, the correlations follow both flights
  within the reading and input uncertainty, at Mach 1.5 to 5.
- On the wing the model runs 12–16 % hot. The report found the same against
  Van Driest's turbulent theory ("somewhat lower" measured heat transfer),
  and using the 20 °C specific heat of 2024 for the whole flight adds a few
  per cent (aluminium's specific heat rises with temperature).
- Assuming turbulent flow everywhere, as `nr check` does by default,
  over-predicts a laminar surface by a lot. That is the intended
  conservative choice; `transition_reynolds` gives a closer answer when the
  user accepts the risk.

What it does not cover: fin leading edges and nose tips (stagnation
heating), conduction into internal structure, angle of attack, and
composite or plastic skins. The wing's leading edge and web thermocouples in
the same report are candidates for a stagnation and conduction case.
