# Comparison with flown rockets

`nr check` gives engineering estimates. This page compares its verdicts and
numbers with rockets that actually flew. Each case uses public files, which
are linked below and not copied into this repository.

Six rockets are done. Two of them went supersonic (one for its whole flight),
and two were lost in flight, both without a stated cause. Public designs that come with real flight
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
| Overall verdict | NO DATA: fin shear stiffness (MDF), PLA nose heating. The phenolic tubes pass, with 8 % of their strength used | Lost |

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

## 5. Stanford "Heart of Steel" 2017, N2900: supersonic, complete flight

- Source: [stanford-ssi/rockets-irec](https://github.com/stanford-ssi/rockets-irec) (no licence stated, so nothing is copied here).
- Data: OpenRocket design (`Trajectory_Sims/Open_Rocket/IREC_Current.ork`, Simulation 6), altimeter, GPS and accelerometer logs from Spaceport America, 22 June 2017.
- Outcome: flew to 10,048 m above the pad by GPS and was recovered.
- Run: as filed (standard day), and again with a 40 °C launch site. The day's temperature isn't recorded. 40 to 45 °C is what makes the pressure and GPS heights agree.

| | Standard day | 40 °C site | Measured |
| --- | --- | --- | --- |
| Apogee | 9,328 m | 9,428 m (6 % low) | 10,048 m (GPS) |
| Height a barometric altimeter would show | 9,328 m | 8,907 m (4 % low) | 9,270 m |
| Top speed | Mach 1.89 | 624 m/s, Mach 1.82 | 612–629 m/s, about Mach 1.8, from the accelerometer |

The mass as flown isn't documented, so the design file's 26.2 kg was used.

What this case showed:

- Altimeters assume a standard day. This one read 8 % low in the heat, and `nr log` compared that reading with true height. It now corrects for the launch-site temperature.
- Near Mach 1 the static ports are disturbed and the logged height runs backwards for a moment. That gave a false top speed of 901 m/s. The app now leaves the logged top speed blank when only a disturbed pressure reading could give it.
- **Strength verdicts look too strict for hot composites.** The design file names no resin, so the overall verdict is NO DATA. With either laminating epoxy in the library (WEST SYSTEM 105/206 or Aeropoxy PR2032) it is FAIL, because the skin passes the resin's softening temperature. The rocket survived. Either the team used a hotter resin, or the check is too cautious: it takes the whole wall at the temperature of its outer face, and here the inner face stayed 17 to 50 °C cooler. The team's files don't say which, so the check is unchanged.

## 6. Harvey Mudd Mini DX3: broke up at top speed

- Source: [DOFPro flight data archive](https://dofpro.org/RCK/fltdata/FlightData.html) (Creative Commons, licence version not stated, so nothing is copied here).
- Data: OpenRocket design and 1 kHz accelerometer, gyro and pressure logs for a 41 mm paper-tube rocket with plywood fins.
- Outcome: flew on F67, G77, G79 and H128W motors, then on a G138T, 10 April 2021: "rocket shredded at Max-Q". The page gives no cause.
- Run: `nr check StandardMiniDX3WAvionics.ork --simulate --sim N`, with the design file's own launch conditions.

| Motor | Top speed, nr check | Top speed, logged | Calculated flutter speed | Pull on the nose cone | Fins | Flight |
| --- | --- | --- | --- | --- | --- | --- |
| G79 | 204 m/s | 200 m/s | 263 m/s | 5.6 N | MARGINAL | Survived |
| G77 | 206 m/s | 219 m/s | 262 m/s | 6.5 N | MARGINAL | Survived |
| H128W | 310 m/s | 285 m/s | 242 m/s | 12.8 N | FAIL | Survived |
| G138T | 321 m/s | 312 m/s | 241 m/s | 16.9 N | FAIL | Broke up |

The G138T log stops 1.04 s after lift-off at 312 m/s, as the motor tails off.
The app puts the top speed at 1.0 s. So the app fails this rocket, ranks this
flight as the worst, and has the loss at the right moment.

What it doesn't show:

- The cause. The accelerometers show no growing vibration before the log stops, so they neither confirm flutter nor rule it out. The nose cone being pulled off is the other candidate: the pull peaks at the same moment.
- A sharp limit. The H128W flight went 18 % faster than the calculated flutter speed and survived. The library uses the low end for hardwood and plywood (0.51 GPa); with birch plywood's 0.62 GPa the flutter speed is about 10 % higher, still below what that flight reached. For these fins the flutter check is cautious.

This case also showed that plywood fins had no shear stiffness in the library,
so their flutter wasn't checked at all. It is now.

## What these cases changed in the code

- `nr check --flight` accepts OpenRocket CSV exports.
- Files from OpenRocket 23.09 and older now load their flight data. Those versions store English column names instead of keys.
- C_Nα is derived from C_N / α when a file doesn't store it, so bending loads work for older files. It agrees with stored C_Nα within 15 % on the examples.

- PASS needs every check to be made (Hermes II).
- An automatic nose cone or transition radius follows the next part when nothing ahead sets it. Hermes II's nose was read with zero radius.
- Motor files are matched across spellings (`4895L1395-P` and `L1395-BS`, `CTI` and `Cesaroni Technology`), and files that start with a byte-order mark load.
- Logged heights are corrected for a hot or cold launch site, and disturbed pressure near Mach 1 no longer gives a top speed (Stanford).
- Hardwood and plywood have a shear modulus, so plywood fins get a flutter verdict (Mini DX3).

## Wings that failed

NACA's rocket-flown flutter tests are in
[validation/flutter_flights](../validation/flutter_flights/README.md).

## Still wanted

- A hobby or university rocket whose failure has a documented cause (fin flutter, zipper, crushed coupler), with its design file, to check that `nr check` names that cause. Mini DX3 comes closest, but nobody recorded why it broke up.
- A supersonic composite rocket whose resin is known, to settle whether the hot-laminate check is too strict.
