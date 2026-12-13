# OpenRocket cross-code references

| Path | What it is |
| --- | --- |
| `examples/*.ork` | The 16 example designs shipped with OpenRocket 26.11.beta.01 (GPLv3, © OpenRocket contributors), each with stored flight data |
| `positions.csv` | Absolute position and length of every part in those files, as computed by OpenRocket itself |
| `flights/dual-parachute-*.csv` | The first stored flight of "Dual parachute deployment", exported by OpenRocket's CSV exporter in SI and imperial units |
| `DumpPositionsTest.java` | The JUnit test that produced the two items above |
| `or2309/*.ork` | The same examples re-simulated with the OpenRocket 23.09 release, for checking our aerodynamics against the classic Barrowman method (newer OpenRocket uses a different fin–body interference model). Examples that 23.09 could not run are missing |
| `DumpMass.java`, `structure_mass_2309.csv` | Structure mass, CG and inertias OpenRocket 23.09 computes for each `or2309` design (all stages, no motors). The files round stored masses to the gram, too coarse for small rockets |
| `DumpMotors.java` | Writes every motor a design uses, as OpenRocket loaded it from its built-in database, to `<digest>.rse`. The `or2309` files carry these curves in their `thrustcurves/` folder, since OpenRocket 23.09's motor data differs slightly from what newer versions embed |
| `RunSims.java` | Headless runner that re-simulates every simulation in a `.ork` with a released OpenRocket jar and saves the flight data |

`cargo test` checks that our `.ork` reader places all 311 parts within
1 µm of OpenRocket, that every example's stored flight reads back with an
apogee matching OpenRocket's summary, and that the CSV reader turns both
exports back into the values stored in the `.ork` file.

## Regenerating

```sh
git clone --depth 1 https://github.com/openrocket/openrocket.git
mkdir -p openrocket/core/src/test/java/dump
cp DumpPositionsTest.java openrocket/core/src/test/java/dump/
cd openrocket && ./gradlew :core:test --tests dump.DumpPositionsTest
# writes /tmp/or_positions.csv, /tmp/or_flight_si.csv, /tmp/or_flight_imperial.csv
```

OpenRocket reports a canted fin set's location after rotating it about its
mid-chord, x + c/2 (1 − cos δ); the test applies that shift before
comparing, since the mounting position is what structural analysis needs.

To regenerate `or2309/`:

```sh
# OpenRocket-23.09.jar from the 23.09 release on github.com/openrocket/openrocket/releases
javac -cp OpenRocket-23.09.jar RunSims.java
java -Djava.awt.headless=true -cp OpenRocket-23.09.jar:. RunSims in.ork out.ork
javac -cp OpenRocket-23.09.jar DumpMotors.java
java -Djava.awt.headless=true -cp OpenRocket-23.09.jar:. DumpMotors out.ork motors/
javac -cp OpenRocket-23.09.jar DumpMass.java
# then add motors/*.rse to out.ork's zip under thrustcurves/
(echo design,mass_kg,cg_m,longitudinal_inertia_kgm2,rotational_inertia_kgm2
 java -Djava.awt.headless=true -cp OpenRocket-23.09.jar:. DumpMass or2309/*.ork | grep '^[A-Za-z0-9].*,') > structure_mass_2309.csv
```

OpenRocket 23.09 files store C_N but not C_Nα, so the reader derives C_Nα
as C_N/α and the aerodynamics test compares only at angles of 2–10°, where
that ratio is clean. For one- and two-fin sets the lift depends on which
roll direction the wind comes from, which the file does not store, so the
test checks that OpenRocket's value lies within our range over roll angle.

To regenerate `edited_mass_2309.csv` (checks that OpenRocket opens files
our `.ork` editor saves):

```sh
for f in 3D_printable_nose_cone_and_fins ARC_payload_rocket Chute_release Deployable_payload; do
  cargo run -p nr-core --example orkedit_demo -- or2309/$f.ork /tmp/$f.ork
done
java -Djava.awt.headless=true -cp OpenRocket-23.09.jar:. DumpMass /tmp/*.ork
```
