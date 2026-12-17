# Comparison with flown rockets

`nr check` gives engineering estimates. This page compares its verdicts and
numbers with rockets that actually flew. Each case uses public files, which
are linked below and not copied into this repository.

The roadmap asks for three flown rockets before Phase 2. Two are done so
far. Public designs that come with real flight records are rare. Most team
repositories either keep their `.ork` files in Git LFS, or give no flight
outcome.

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

## What these cases changed in the code

- `nr check --flight` accepts OpenRocket CSV exports.
- Files from OpenRocket 23.09 and older now load their flight data. Those versions store English column names instead of keys.
- C_Nα is derived from C_N / α when a file doesn't store it, so bending loads work for older files. It agrees with stored C_Nα within 15 % on the examples.

## Still wanted

- A supersonic flight with a design file and a known outcome. The heating model itself is now checked against two NASA free-flight tests with measured skin temperatures, to Mach 5.2 ([validation/flight_heating](../validation/flight_heating/README.md)), so what is still wanted is a whole hobby or university rocket: design, flight log and what happened to it.
- A rocket that failed in flight (fin flutter, zipper, crushed coupler), to check that `nr check` flags it.
