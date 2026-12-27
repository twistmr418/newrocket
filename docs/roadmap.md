# Roadmap

| Phase | Weeks | Goal | Gate to next phase |
| --- | --- | --- | --- |
| 0. Foundations | 1-3 | Repository, CI, materials format, validation suite | Licence chosen, reference cases running in CI |
| 1. MVP: Will it survive? | 4-13 | Import .ork and OpenRocket flight CSV; heating; loads and beam stress; flutter; buckling; materials v1; safety report; 3D heat and margin map | Verdicts match hand calculations and 3 flown rockets |
| 2. Own flight core | 14-30 | Rust 6-DOF with variable mass, layered aerodynamics, adaptive integrator, Monte Carlo, Python API, flight-log import | Apogee within 2 % of OpenRocket on 20 reference designs |
| 3. FEA and composites | 31-44 | Gmsh + CalculiX thermo-mechanical and buckling, ply failure, modal flutter, 2D/3D conduction | FEA within 5 % of closed-form benchmarks |
| 4. Full app 1.0 | 45-60 | Designer, .ork round trip, plugins, community materials database, installers | Release |

Durations assume about two developers working half-time.

## Phase 0 checklist

- [x] GPLv3 licence
- [x] Rust workspace with physics core and Python bindings
- [x] CI: format, lint, tests, Python bindings
- [x] Materials database format, loader, validation, 4 sourced seed materials
- [x] Validation suite: 10 reference cases (published, analytic, hand calculation)
- [x] Push to GitHub and turn on CI
- [x] OpenRocket cross-code harness (OpenRocket's own JUnit run dumps positions and masses: `validation/openrocket/`)
- [ ] Grow materials library (see materials/README.md gaps)

## Phase 1 checklist

- [x] `.ork` reader: component tree, positions (311 parts match OpenRocket), materials, fin planforms, wall thicknesses, stored flights
- [x] OpenRocket flight CSV reader, any units
- [x] Per-part mass and CG (275 of 278 parts within 5 % of OpenRocket, total within 0.1 %)
- [x] Heating stations and 1D layered-wall transient conduction
- [x] Load cases: axial compression and bending moment along the airframe from lift-off to apogee, with design gust and inertial relief
- [x] Airframe stress, shell buckling, fin root bending, fin flutter
- [x] Per-part safety report (text and JSON) and a self-contained 3D heat and margin viewer (`nr check --html`)
- [x] Strength and stiffness data for paper tubes, plywood, balsa and fibreglass tubes (conservative lower bounds, sourced)
- [x] Strength data for PLA, PETG, polystyrene and paper phenolic
- [x] Strength data for cardboard fins (paperboard compression as the bending lower bound) and polycarbonate (Lexan 9034)
- [x] Hot strength of composites: room values scaled by Chamis's resin-softening fit (NASA TM-83320) using the resin's Tg, for strength, stiffness and flutter shear modulus
- [x] Hot strength of wood to 50 °C (USDA Wood Handbook table 5-15 middle trends: bending −20 %, compression −25 %, stiffness −7 % at 50 °C)
- [ ] Hot strength of paper and of wood above 50 °C (no source found; those parts still show NO DATA; oven bend test in [coupon-tests.md](coupon-tests.md))
- [x] Hot strength of printed PETG and ABS to 76.7 °C (printed bars tested hot, Sehhat et al. 2022)
- [x] Surface heating checked against NASA free-flight skin temperatures: TN D-888 cone to Mach 5.2 and Memo 12-15-58L aluminium wing to Mach 2.22, temperature rise within 3–16 % with the measured boundary-layer state ([validation/flight_heating](../validation/flight_heating/README.md))
- [x] Shock-layer edge conditions for surface heating above Mach 1: tangent-cone (exact Taylor–Maccoll, checked against NASA's NPARC 10° cone case) on noses and flares, Prandtl–Meyer on boat tails, nose-shock total-pressure loss on the body and fins
- [x] Angle-of-attack (windward) heating: above Mach 1 every surface is heated on its windward side, turned into the flow by the flight's angle of attack or the design crosswind (tangent cone on noses and the body, exact oblique-shock tangent wedge on fin faces). Shock–fin interaction: a warning when the nose shock crosses a fin's leading edge (interference heating itself is not modelled; NASA TN D-7139)
- [x] Deployment and landing loads: opening force of every parachute and streamer at its stored deployment (steady drag × opening-shock factor), tension in the tube it is packed in, peak deceleration, and landing speed and energy per section (deployment and ground-hit speeds match OpenRocket's summary within 5 %)
- [x] Shock cord, shroud line and bulkhead checks at deployment (rated lines from the library or the rating in the material name; bulkheads as centrally loaded plates, Roark)
- [x] Breaking loads for common rocketry cords from sellers' published ratings (Kevlar, Spectra, tubular nylon, elastic, MIL-C-5651 cord), forged eye bolts (working load limit), and bulkhead glue joints in shear with `--adhesive` (3M DP420, Loctite E-120HP)
- [x] Launch-rail loads: side load on each rail button or lug while on the rail (rail-angle weight share plus crosswind normal force, two-support statics), rail-exit speed (matches OpenRocket within 5 %) and angle of attack at exit
- [x] Rail-button screw strength: #8-32 or 1/4-20 by button size, bending plus shear against SAE J429 Grade 1 minimums (also fixed: rail side loads read 0 N on OpenRocket files, which store no CP at zero angle of attack)
- [ ] Compare verdicts with 3 flown rockets (gate to Phase 2): 2 of 3 done, see [validation-flights.md](validation-flights.md)

## Phase 2 checklist

- [x] Normal force and centre of pressure per part (Barrowman, as OpenRocket 23.09 computes it): nose, transitions and body lift, trapezoid, elliptical and freeform fins with fin–fin and body–fin interference, tube fins (Ribner ring airfoil), pods and side boosters, tail cones, and the wind's roll direction for one- and two-fin sets. Matches OpenRocket 23.09 within 0.2 % on C_Nα and 1 mm on CP over 17 example flights (`validation/openrocket/or2309`)
- [x] Fin–body interference from NACA Report 1307 (Pitts, Nielsen and Kaattari), as OpenRocket 26 computes it: fin-in-body and body-in-fin lift with the body share on the afterbody, for trapezoid fins on a body tube, and the (1 + τ)² fallback elsewhere. Default model; matches OpenRocket 26's stored C_Nα within 0.5 % and CP within 1 mm on its example flights (`validation/openrocket/examples`), where the 23.09 model ran about 19 % low. `Interference::Barrowman` keeps the 23.09 behaviour
- [x] Zero-lift drag as OpenRocket 23.09 computes it: turbulent skin friction with roughness limit and compressibility, nose pressure drag from free-flight data (NASA TR R-100) for every nose shape, boat tails, steps, fin leading and trailing edges, launch lugs (pipe flow), rail buttons (boundary layer), tube fins, base drag, designer overrides, and the axial-drag rise at angle of attack. Friction, pressure, base and total drag each match OpenRocket 23.09 within 1 % on every example flight, up to Mach 1.15
- [x] Motor thrust curves (RockSim `.rse`, RASP `.eng`) with mass and centre of mass over time, read from the `.ork` archive; motor mounts, clusters, pods, per-configuration motors, ignition, separation and deployment events. Thrust and loaded motor mass match OpenRocket 23.09 within 1 % on 35 example flights
- [x] 6-DOF flight (`sim.rs`): OpenRocket's RK4 rigid-body stepper with its adaptive time step, step-averaged thrust, pitch and yaw damping, launch rail, wind, WGS84 gravity; event engine for ignition, burnout, ejection, serial and side-booster separation, parachute and streamer deployment (ejection, apogee, altitude, delay), tumble and ground hit; point-mass descent. Structure mass matches OpenRocket's own mass calculation to 0.1 %, CG to 1 mm, pitch inertia to 2 %
- [x] Apogee within 2 % of OpenRocket on every example design: 16 designs, 50 flights against OpenRocket 26 and 38 against 23.09, most within 0.5 %; peak speed within 2 %; landing speed within 10 % (`tests/sim_examples.rs`, differences listed there)
- [x] `nr check` simulates designs that have no stored flight (or every flight with `--simulate`); separated stages and side boosters are flown to the ground as their own bodies, so their recovery, landing and loads are checked too
- [x] Monte Carlo dispersion (`montecarlo.rs`, `nr disperse`): OpenRocket 26's 13 uncertainty parameters (wind, air density, launcher angle and aim, mass and CG, drag, normal force, thrust, ignition and deployment delays, recovery drag) with normal, uniform and log-normal spreads, one random stream each; reads OpenRocket's saved `<landingdispersion>` settings; statistics, covariance landing ellipses and containment radii per body; runs on all CPUs. Our random numbers differ from OpenRocket's, so individual runs differ while the statistics agree in distribution
- [x] Python API for the simulator: `rocketcooker.load()` gives a `Design` with parts, lift, drag, `simulate()` (one `Flight` per body, every OpenRocket column, events, landing point) and `disperse()` (Monte Carlo statistics, landing ellipses and every run); simulations release the GIL
- [x] Flight-log import (`flightlog.rs`, `nr log`, `nr check --log`, `Design.compare_log`): altimeter CSV exports recognised by column name and unit; repeated rows dropped, pad level and late-start lift-off handled; apogee, time to apogee, climb speed, drogue and main descent and flight time compared with the simulation; drag and parachute-drag factors fitted (a simulated flight written as a log returns its factors within 3 %); checks run along the fitted flight. Checked by hand on the Green Eggs (EasyMini) and Lynk-V1 logs, which read as 115.7 m and 104.7 m apogee, as their authors report
- [x] Motor database (`motordb.rs`, `--motors`, `NR_MOTORS`, `load(motors=)`): thrust curves for designs that name motors without carrying them (OpenRocket 23.09 files and older), from `.eng`/`.rse` files, OpenRocket's SQLite `motors.db`, or OpenRocket's installed database; matched by designation or common name, maker and size, preferring the user's own files, then certified, manufacturer and user curves. Nothing is bundled, since most ThrustCurve.org curves carry no licence. Curves from files fly exactly like the same curves embedded in the design

Phase 2 gate met: apogee within 2 % of OpenRocket on all 16 OpenRocket 26 example designs and the 11 re-simulated with 23.09 (multi-stage within 3 %).

## Phase 3 checklist

CalculiX (`ccx`, GPL) is the solver: free, validated, and installable on every platform. Meshes are generated in Rust, so Gmsh is not needed for the shapes rockets are made of. Without CalculiX the closed-form checks still run.

- [x] Shell models (`fea/`): structured 8-node shell meshes for tubes, cones and trapezoid fins; CalculiX input writer (isotropic and lamina materials, composite sections, supports, forces, pressure, temperatures; static, buckling and modal steps) and result reader. Six closed-form benchmarks all within 2.1 %: cantilever deflection and first frequency, pressurised tube hoop stress, restrained plate thermal stress, square cantilever plate frequency (Leissa), and axial buckling of a cylinder (classical, −0.3 %)
- [x] Composites: classical lamination theory, ply stresses and failure (maximum stress, Tsai-Wu, Hashin) at temperature, checked against CalculiX composite shells. CLT strains match CalculiX within 2 % on a [0/±45/90]s plate and wound tubes ([0], [90], [±30]s, axial and pressure); temperature via the Chamis fit.
- [x] Modal fin flutter: fin modes from the FE model, flutter speed from the coupled bending-torsion modes, compared with the NACA TN 4197 formula in use now. Fin modes from CalculiX (bending and torsion picked out and checked against Leissa), typical section at 75 % span, Theodorsen k-method below Mach 0.9 and piston theory above 1.2; a G10 test fin gives 268 m/s against 277 m/s from TN 4197.
- [x] Part checks in `nr check --fea`: each body tube, coupler, nose and fin set modelled with its flight loads and temperatures; FE stresses, buckling factors and frequencies in the report and the 3D viewer
  - [x] `nr check --fea`: body tubes (stress and linear buckling under the worst end load and moment; FE stress within 5 % of the closed form on the two-stage example) and fin sets (modes, modal flutter at every flight point, root stress), in the report
  - [x] FE stress maps in the 3D viewer (share of allowable ÷ FS per element)
  - [x] Thin-walled noses (load as surface pressure; checked against a cone under external pressure within 8 %, and FE shows the hoop stress the closed form misses, up to √3× its stress) and transitions (end loads). Material properties are taken at each part's peak temperature. Couplers, solid noses and tail cones are not modelled; thermal stresses come with 2D/3D conduction
- [x] 2D/3D heat conduction where 1D through-thickness is too coarse (fin roots, leading edges, nose tips)
  - [x] Fins (`--conduction`): one 3D finite-volume body per fin, cells clustered at the leading edge; checked against the semi-infinite solid under edge flux (within 3 %) and the 1D wall under face heating (within 1 K). On the supersonic example the faces agree with 1D within 3 K away from the edge, the leading edge heats through to 68 °C mid-plane where the 1D wall shows 36 °C, and the root bond line is reported
  - [x] Nose cones (`--conduction`): one axisymmetric body, rings along the profile (clustered at the tip) × cells through the wall, solid down to the axis where the wall reaches it; one banded solve per step. Heat put in at the tip is all accounted for (0.1 %), a thin cylinder follows the 1D wall within 2 K, and on the supersonic example the cone agrees with 1D within 3 K while the sharp tip heats through
  - [x] Thermal stress in the FE models (from these temperature fields; needs the material's expansion and strength at the part temperature, so most library materials still show NO DATA)

## Phase 4 checklist

The app is a Tauri window (system WebView, small installers) around the
same Rust core as `nr`, with its own Three.js scene (the HTML viewer that
`nr check --html` writes stays for sharing results).

- [x] App shell: open a `.ork` (dialog or command line), list its parts with their resolved library materials, pick a flight, FE models, conduction and factor of safety, run the check off the UI thread, show the 3D viewer and report. The check pipeline moved from the CLI into `nr_core::check`, so both run the same code
- [x] Designer: edit dimensions, materials and fin shapes in the app, with mass, CG, CP and stability updated on every edit, undo and redo, and re-check
- [x] 3D scene: the rocket on its pad (desert playa at midday), cut-away of the inside, heat, stress and verdict maps with a glow for hot skin, pick and outline parts
- [x] 3D flight replay: tracking or chase camera, plume, smoke trail, staging branches, drogue and main canopies, live readouts and skin heating along the flight
- [x] Own design file (`.nr.toml`, diff-friendly: one block per part, parents named by id, no flight data): `nr convert`, every command and the app read it; the app exports it with Save as
- [x] `.ork` round trip: save designs back to OpenRocket keeping everything we do not edit (edited files checked in OpenRocket 23.09)
- [x] Monte Carlo landing map in 3D: every landing, 1σ and 2σ ellipses and the 95 % circle per body
- [x] Flight plots beside the replay (altitude, speed, Mach, acceleration, hottest skin) with events, a synced cursor and click-to-seek; altimeter log overlay with the fitted drag and parachute factors
- [x] Community materials database: browse every material with its sources in the app; add, edit, import and export your own (saved as TOML in the app data folder, checked like `materials/` and never allowed to replace a bundled entry)
- [x] Plugins: Python scripts that add checks after the built-in ones (`nr check --plugin`, the app's plugins folder), with `rocketcooker.plugin` helpers; see `docs/plugins.md`
- [x] Installers for Windows, macOS (Apple silicon and Intel) and Linux built in CI on tagged releases (`.github/workflows/release.yml`, draft release; not code-signed yet)
