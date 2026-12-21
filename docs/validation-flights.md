# Comparison with flown rockets

`nr check` gives engineering estimates. This page compares its verdicts and
numbers with rockets that actually flew. Each case uses public files, which
are linked below and not copied into this repository.

Four rockets are done. Two are university high-power rockets, and one of
those went supersonic and broke up. Public designs that come with real flight
records are rare. Most team repositories either keep their `.ork` files in
Git LFS, or give no flight outcome.

Verdicts for the first two were recorded before 21 December 2026. Since then
PASS needs every check to be made, so parts without material data now show
NO DATA, and Lynk-V1's fins show MARGINAL in the newer fin and body flutter
check.

## 1. Green Eggs: Estes C11-5, low power

- Source: [boulaetans/numericalrocketry](https://github.com/boulaetans/numericalrocketry) (MIT).
- Data: OpenRocket design, OpenRocket CSV export, EasyMini barometric log.
- Outcome: flew to about 114 m (12 % above the simulations) and came down on its parachute; the author reports no failure.
- Run: `nr check data/green_eggs_openrocket_design.ork --flight data/green_eggs_openrocket_flight.csv`

| | nr check | Measured |
| --- | --- | --- |
| Overall verdict | PASS. NO DATA only for Mylar, polyethylene and rubber-band parts, which have no library data | Survived |
| Peak stress, paper body tube | 0.26 MPa, 5 % of allowable at FS 1.5 | No damage |
| Landing speed | 4.4 m/s | 1.8–4.2 m/s descent (log) |

## 2. Lynk-V1: 3D-printed PETG/PLA, F-class

- Source: [Sxtvrn/Lynk-V1](https://github.com/Sxtvrn/Lynk-V1).
- Data: OpenRocket design (saved without flight data), two flight logs.
- Outcome: flew twice. "The recovery system worked as intended."
- Run: the `.ork` was re-simulated with OpenRocket 23.09. The stored configurations don't include the flown TSP F35, whose curve is a separate `.eng` file the design doesn't reference. The closest configuration used here is Simulation 10, with a 274 m apogee. The OpenRocket F35 run quoted by the author reached 252–264 m.

| | nr check | Measured |
| --- | --- | --- |
| Overall verdict | PASS. NO DATA for PETG rail guides and the shroud lines | Survived both flights |
| PLA fin root stress | 1.33 MPa, 2 % | No damage |
| Landing speed | 10.1 m/s | 8–10 m/s mean descent |

## 3. Hermes II: EPFL, supersonic, broke up

- Source: [EPFLRocketTeam/SupersonicTestRocket](https://github.com/EPFLRocketTeam/SupersonicTestRocket) (no licence stated, so nothing is copied here).
- Data: OpenRocket design (`open_rocket/Hermes 2/v4…`), altimeter, accelerometer and nose pitot-tube logs from Cernier, 9 October 2021.
- Outcome: passed Mach 1 at 0.8 s. The altimeter and the team's own logger both stopped about 1.35 s after launch, just after burnout, with the static pressure jumping. The repository doesn't say why. That both stopped together, and that the team's analysis script works out the force pulling the nose cone off, suggest a break-up. This is our reading, not the team's statement.
- Run: `nr check v4_cernier_changing_lengths.ork --simulate --sim 0` (AeroTech I600R)

| | nr check | Measured |
| --- | --- | --- |
| Peak Mach | 1.22 | about 1.15, from the pitot pressure with the normal-shock (Rayleigh) formula |
| Overall verdict | NO DATA: phenolic tubes above 40 °C, fin shear stiffness, PLA nose heating | Lost |

The team found that their motor burned longer and weaker than its published
curve, which explains part of the speed difference.

What this case showed: the app said **PASS** for this rocket, although it had
no data for the hot tubes or the MDF fins. That is fixed.

The nose cone's pull-off is now checked too. With the 69 g nose cone in the
design file, its own drag (12 N at the hardest slowing, 9 % of the rocket's)
keeps it on. The team's script assumes a front of 250 to 300 g and 7 % of the
drag; with 275 g the same sum gives a pull of about 21 N, more than twice the
weight behind the joint, which the app would flag. So the answer hangs on what
was really mounted on the nose cone, and the design file doesn't settle it.

## 4. Notre Dame Rocket Team 2020, L1395

- Source: design rebuilt by [RocketMaxxing](https://github.com/TheCheng2005/RocketMaxxing) (`docs/examples/ndrt-2020`), flight log from [RocketPy](https://github.com/RocketPy-Team/RocketPy) (MIT), 23 February 2020.
- Outcome: flew to 1,320 m by its barometric log.

| | nr check | Measured |
| --- | --- | --- |
| Apogee | 1,423 m (8 % high) | 1,320 m |
| Fins | MARGINAL, flutter ratio 1.33 against 1.5 | No damage reported |

The run uses the design file's own launch conditions, not the day's wind.

## What these cases changed in the code

- `nr check --flight` accepts OpenRocket CSV exports.
- Files from OpenRocket 23.09 and older now load their flight data. Those versions store English column names instead of keys.
- C_Nα is derived from C_N / α when a file doesn't store it, so bending loads work for older files. It agrees with stored C_Nα within 15 % on the examples.

- PASS needs every check to be made (Hermes II).
- An automatic nose cone or transition radius follows the next part when nothing ahead sets it. Hermes II's nose was read with zero radius.
- Motor files are matched across spellings (`4895L1395-P` and `L1395-BS`, `CTI` and `Cesaroni Technology`), and files that start with a byte-order mark load.

## Wings that failed

NACA's rocket-flown flutter tests are in
[validation/flutter_flights](../validation/flutter_flights/README.md).

## Still wanted

- A hobby or university rocket whose failure has a documented cause (fin flutter, zipper, crushed coupler), with its design file, to check that `nr check` names that cause.
