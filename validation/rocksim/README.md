# RockSim reference files

The `.rkt` files are OpenRocket's own RockSim import test files (GPLv3, from
`core/src/test/resources` of github.com/openrocket/openrocket). Each
`<name>.or26.ork` is the same file imported by OpenRocket 26 (commit
e91a3a29) and saved as a `.ork`: `crates/nr-core/tests/rocksim.rs` checks
that RocketCooker reads every part where OpenRocket puts it, with the mass
OpenRocket gives it.

Known differences, kept on purpose:

- Launch lugs: OpenRocket gives a lug with no stated wall a 1 mm wall; we
  use the RockSim inner diameter.
- Tube fins: OpenRocket allows at most 8 tubes.
- Freeform fins on transitions: within 15 % of OpenRocket's mass.
- Motors: OpenRocket 26 drops the motors of RockSim simulations; we bring
  them in as flight configurations (with the only motor mount when the file's
  mount serial number is stale, as in `rocksimTestRocket1.rkt`).
