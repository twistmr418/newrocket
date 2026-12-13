# OpenRocket cross-code references

| Path | What it is |
| --- | --- |
| `examples/*.ork` | The 16 example designs shipped with OpenRocket 26.11.beta.01 (GPLv3, © OpenRocket contributors), each with stored flight data |
| `positions.csv` | Absolute position and length of every part in those files, as computed by OpenRocket itself |
| `flights/dual-parachute-*.csv` | The first stored flight of "Dual parachute deployment", exported by OpenRocket's CSV exporter in SI and imperial units |
| `DumpPositionsTest.java` | The JUnit test that produced the two items above |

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
