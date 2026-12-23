# newrocket (working name)

An open-source rocket flight simulator that tells you whether each part of
your rocket will survive the flight: skin temperatures, stresses, fin
flutter and a margin of safety for every part in its chosen material, at
the temperature it actually reaches.

It is a successor to [OpenRocket](https://github.com/openrocket/openrocket),
licensed GPLv3 so OpenRocket's proven code can be reused, and it will import
`.ork` designs.

**Status: Phase 1 working end to end.** Give it an OpenRocket design with a
stored flight and it heats every part along that flight, works out the loads,
checks stress, buckling, fin bending and flutter, and gives each part a
verdict, with a 3D viewer. It also reports the rail-exit speed and
rail-button loads, each parachute's opening load (checked against the tube,
shock cord, shroud lines and bulkhead), and each section's landing speed
and energy. Paper, plywood, balsa, fibreglass, phenolic,
PLA, PETG and polystyrene have conservative strength data; cardboard fins
and hot wood or paper parts still show NO DATA for stresses. See the [roadmap](docs/roadmap.md).

## Try it

```sh
cargo build --release
./target/release/nr check my_rocket.ork --html my_rocket.html
```

`nr check` uses the flights stored in the file (by default the one with the
highest Mach number; `--sim N` picks another). Flights OpenRocket left
without data, or a design with no simulations at all, are flown by
newrocket's own simulator, which matches OpenRocket's apogee within 2 % on
all its example designs; `--simulate` flies every flight that way. Or
export a flight from OpenRocket as CSV (Simulation → Export data, all
variables) and pass it with `--flight flight.csv`. Useful options:

| Option | Meaning |
| --- | --- |
| `--motors motors.db` | thrust curves for motors the file names but doesn't carry (OpenRocket 23.09 and older files): `.eng` or `.rse` files, folders of them, or OpenRocket's `motors.db`; repeatable. `NR_MOTORS` works too, and OpenRocket's own database is used when installed |
| `--assign "Fin set=g10-fr4"` | use a library material for one part (repeatable); for a rated shock cord or eye bolt, for example `--assign "Shock cord=fruity-kevlar-1-4-2200"` or `--assign "Eye bolt=eye-bolt-forged-1-4"` |
| `--adhesive west-105-205`, `--resin west-105-205` | check fin bonds and composite laminates against this epoxy's Tg, and bulkhead glue joints against its shear strength; the resin's Tg also sets how much strength and stiffness hot composite parts keep |
| `--fea` | also model each body tube and fin set with the CalculiX finite-element solver (`ccx`, free; on Debian/Ubuntu `apt install calculix-ccx`, or set `NR_CCX`): tube stress and buckling, fin modes, modal flutter along the flight and fin root stress |
| `--conduction` | heat each fin as one 3D body and each nose cone as one axisymmetric body, so heat from leading edges and the nose tip spreads along the part and towards joints such as the fin root bond line (slower; the default treats each station as a 1D wall) |
| `--gust 9` | design crosswind gust for bending loads, m/s |
| `--fs 1.5` | factor of safety on stresses |
| `--opening-shock 1.5` | peak parachute opening force over the steady drag at the deployment speed (a design assumption: reefed or slow-filling canopies are lower, fast-opening ones higher) |
| `--transition-re 5e5` | laminar flow until this Reynolds number (default: turbulent everywhere) |
| `--json out.json` | full results |
| `--html out.html` | 3D view coloured by peak temperature, temperature over the flight, structural margin or verdict; one file, works offline |

The exit code is 3 when any part fails, so it can gate a build.

### Flight logs

```sh
./target/release/nr log my_rocket.ork altimeter.csv
./target/release/nr check my_rocket.ork --log altimeter.csv
```

`nr log` reads an altimeter's CSV export and sets the logged apogee, time
to apogee, climb speed, descent speeds and flight time next to the
simulation. It then finds the drag factor that makes the simulated
apogee match the log, and the parachute-drag factor that matches the
descent speed. `nr check --log` checks every part along that fitted
flight. The reader finds the time and height or altitude columns by name,
with units from the header (feet, metres, G, ms, and so on). That covers
AltOS (EasyMini, TeleMetrum, EasyMega), Featherweight, Eggtimer,
PerfectFlite, Jolly Logic and most home-built loggers. It skips repeated
rows, takes the pad level from before launch, and back-dates lift-off for
loggers that start recording late.

### Dispersion

```sh
./target/release/nr disperse my_rocket.ork --runs 500 --csv runs.csv
```

flies the first stored simulation (`--sim N` for another) many times with
wind, launcher and model uncertainties, the way OpenRocket 26's landing
dispersion does, and reports the spread of apogee, speed, acceleration,
flight time and landing speed, and each body's landing ellipse and the
radius holding 50 % and 95 % of its landings. Settings saved in the file by
OpenRocket 26 are used; otherwise a typical club launch is assumed
(listed in the output). Change any with
`--vary wind_speed=normal:2` (m/s, radians, metres, seconds, or fractions
for multipliers such as `thrust=log_normal:0.03`).

## What is here

| Path | Contents |
| --- | --- |
| `crates/nr-core` | Rust physics core: US Standard Atmosphere 1976, aerothermal heating (recovery temperature, flat-plate and cone heating with Eckert reference temperature, stagnation point, thin-skin wall response), tube stress and shell buckling, fin flutter, margin-of-safety verdicts, materials database loader |
| `crates/nr-core` (io) | Reads OpenRocket `.ork` designs (ZIP, gzip or XML; all part positions verified against OpenRocket) with their stored flights, and OpenRocket CSV flight exports in any units |
| `crates/nr-core` (checks) | Per-part mass and CG, flight loads (axial and bending along the airframe), airframe stress, shell buckling, fin root bending, fin flutter, per-part report |
| `crates/nr-cli` | `nr inspect design.ork`: parts, sizes, materials and stored flights. `nr check design.ork`: per-part verdicts and the 3D viewer. `nr disperse design.ork`: Monte Carlo flights and landing ellipses. `nr log design.ork log.csv`: altimeter log against the simulation |
| `app` | Desktop app (Tauri): open a `.ork`, pick a flight and materials, run the check and explore the 3D heat, stress and verdict maps |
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

d = nr.load("my_rocket.ork")
d.parts                                   # name, kind, stage, position, mass, material
d.lift(mach=0.8, aoa_deg=4)               # (C_Nα per rad, CP from the nose tip in m)
d.drag(mach=0.8, altitude=1000)["total"]  # zero-angle drag coefficient
flights = d.simulate(wind_speed=5, rod_angle=3)   # rocket first, then dropped stages
f = flights[0]
f.apogee, f.max_mach, f.landing_point     # m, -, (east, north) m
f["altitude"]                             # any OpenRocket column, SI units
pandas.DataFrame(f.data)                  # every column at once
r = d.disperse(runs=500, vary={"wind_speed": ("normal", 2.0)})
r["apogee"]["p95"], r["landings"][0]["radius_95"]
c = d.compare_log("altimeter.csv")        # logged vs simulated, fitted factors
c["drag_factor"], c["fitted"]["apogee"]
```

`simulate` takes the first stored simulation's launch settings (or
`sim=` index or name) and keyword changes: `rod_length` (m), `rod_angle`
and `rod_direction` (degrees), `wind_speed` (m/s), `wind_direction`
(degrees, where it blows from), `launch_altitude` (m), `latitude`
(degrees), `time_step`, `max_time` (s), `config` (motor configuration id),
`interference` (`"naca1307"` or `"barrowman"`), and `thrust_factor`,
`drag_factor`, `mass_factor`, `cg_shift` (m) for what-if studies.

### Desktop app

![Heat view after a check on the Mach 1.13 example](docs/images/app-check.png)

Open a `.ork`, change parts, dimensions and materials (saved back into the
`.ork`, everything else in the file untouched), run the check, and look at
the rocket in 3D: the model on its pad, a cut-away of what is inside, and
heat, stress and verdict maps. **Flight** replays the simulation in 3D with
seven cameras, the plume, the smoke trail, the canopies opening, and the skin
heating up as it flies. Pictures and films can be saved. What is solved and
what is only drawn, the tools and their keys: [docs/3d-view.md](docs/3d-view.md).

![Flight replay under the main parachute](docs/images/app-flight.png)

Beside the replay, plots of altitude, speed, Mach, acceleration and the
hottest skin follow the flight; click one to jump there. **Compare with a
flight log** reads an altimeter CSV, draws it over the altitude plot and
fits the drag and parachute factors that match it.

![Flight plots with a log overlay](docs/images/app-plots.png)

**Landings** flies the design 100 times with the Monte Carlo spreads from
the file (or typical club-launch spreads, said so on screen) and maps where
it comes down.

![Monte Carlo landing map](docs/images/app-landings.png)

**Materials** (or press M) shows every material in the library with each
value's source, basis and the temperatures it holds for. Add your own, or
start from a bundled one, and they are saved as TOML files in the app's
data folder, checked by the same rules as `materials/`. Export one to share
it, or import one someone sent you.

![Materials library](docs/images/app-materials.png)

**Design files.** Besides `.ork`, newrocket reads and writes its own
`.nr.toml`: the design as plain text, one block per part, parents named by
id, so it sits well in Git and a change shows as a small diff. Flight data
is not stored; checks fly the design again. `nr convert rocket.ork
rocket.nr.toml` writes one, as does **Save as** in the app; every command
and the app open either. Parts of a `.nr.toml` are edited in a text editor
(the app checks it but edits `.ork` files only).
**Plugins** are Python scripts that add your own checks, such as club
rules, after the built-in ones: `nr check rocket.ork --plugin my_rules.py`,
or drop them in the app's plugins folder. See [docs/plugins.md](docs/plugins.md).

Needs Node.js 22 and, on Linux, the WebKitGTK 4.1 development packages
(`libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf`).

```sh
cd app
npm ci
npx tauri dev                      # run from the checkout (hot reload)
npx tauri build                    # installer for this platform in target/release/bundle
```

Installers for Windows (`.msi`, `.exe`), macOS (`.dmg`) and Linux (`.deb`,
`.rpm`, `.AppImage`) are built by the `release` workflow: push a tag such
as `v0.2.0` for a draft release, or run the workflow by hand for the files
alone. They are not code-signed yet, so Windows and macOS warn on first
launch. FE stress checks need CalculiX (`ccx`) on the PATH.

`nr-app rocket.ork` opens a design straight away. The app bundles the
materials library; `NR_MATERIALS` points it at another one.

`app/scripts/preview.cjs` runs the front end in Chromium with a mocked
backend, for screenshots and UI checks without building the app (see the
comment at its top).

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
