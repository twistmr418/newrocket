# Wings flown to flutter

Between 1947 and 1950 NACA flew wings on rocket models at Wallops Island and
sped them up until they fluttered or broke. The reports give each wing's
size, stiffness, frequencies and the speed at which it went.
[`wings.csv`](wings.csv) holds nine of them, and
`crates/nr-core/tests/nasa_flutter_flights.rs` runs the flutter checks on
them.

| Report | Wings | What happened |
| --- | --- | --- |
| [RM L7J08](https://ntrs.nasa.gov/citations/19930085828) | FR-1-A, 45° swept | failed |
| [RM L8C24](https://ntrs.nasa.gov/citations/19930085356) | FR-1-B, 45° swept | both wings fluttered |
| [RM L8I30](https://ntrs.nasa.gov/citations/19930085467) | FR-1-C and D, unswept | C: one fluttered, one survived; D: failed with the whole rocket pitching |
| [RM L7J20](https://ntrs.nasa.gov/citations/19930085750) | FR-2, unswept | both failed |
| [RM L50I29](https://ntrs.nasa.gov/citations/19930086454) | models D and E | wings bent while the rocket pitched, then broke |

## What the comparison showed

**The default formula read √2 too high for streamlined fins.** The hobby
formula (Apogee *Peak of Flight* 291) comes from Martin's chart, NACA
[RM L51J30](https://ntrs.nasa.gov/citations/19930086797). Martin uses an
effective shear modulus, 6 J/(c t³) times the material's, which is 1 for a
thin aerofoil and 2 for a flat plate. The hobby constant has the plate's 2
in it. Bennett reported the same factor in 2023. Flat fins are unaffected.
For `airfoil` fins RocketCooker now leaves the 2 out.

| Wing | Fluttered at | Formula before | Formula now |
| --- | --- | --- | --- |
| FR-1-B left | 226 m/s | 435 m/s | 307 m/s |
| FR-1-B right | 223 m/s | 461 m/s | 326 m/s |
| FR-1-C left | 316 m/s | 550 m/s | 389 m/s |
| FR-1-C right | survived 337 m/s | 634 m/s | 448 m/s |

Before, all four would have passed the required ratio of 1.5. Now none does.
The formula is still 23–46 % above the measured speeds of the three that
fluttered, so the ratio of 1.5 is needed. This is not an independent proof of the
formula, because Martin's chart was drawn with wings of this kind.

**Nothing checked for fins bending while the rocket pitches.** The new check
`fin and body flutter` (`crates/nr-core/src/body_freedom.rs`) follows the
theory in RM L50I29, extended to tapered fins and corrected for finite span
and compressibility.

| | Report's calculation | RocketCooker | Measured |
| --- | --- | --- | --- |
| Model D, body free, v/(b ω) | 9.6 | 8.97 | |
| Model D, body held | 22.5 | 22.5 | |
| Model D, flutter speed | 158 m/s | 159 m/s | 204 m/s |
| Model E, flutter speed | 133 m/s | 144 m/s | 177 m/s |

The calculated speeds are 19–22 % below the measured ones, on the safe side.
The theory is for subsonic flow; above Mach 0.9 its compressibility factor is
held constant.

**The finite-element flutter method** (`--fea`) puts all seven
bending-torsion wings between 3 % above and 29 % below the speed they
reached, so it flags them all.

## Values that are not read directly from the reports

- FR-1-A: air density, pressure and temperature are standard-atmosphere
  values for about 2,000 ft.
- Swept wings: the length along the leading edge (37.1 in) is worked out from
  the exposed area.
- Model E: pressure and temperature are standard values near sea level.
