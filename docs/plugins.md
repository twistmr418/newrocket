# Plugins

A plugin is a Python script that adds your own checks to a survival check:
club or competition rules, a test you trust for your own build method, a
limit from a supplier's data sheet. Its checks appear beside the built-in
ones, on the part they are about, and count toward the part's verdict and
the overall verdict.

## Running plugins

Command line: name a script or a folder of scripts (every `.py` file in
it, in name order; files starting with `_` are skipped).

```sh
nr check rocket.ork --plugin examples/plugins/club_rules.py
nr check rocket.ork --plugin ~/my-plugins
```

App: put scripts in the app's `plugins` folder. Settings shows where it
is and which plugins it found, and has a switch to turn them off. They run
after every check.

RocketCooker runs each plugin with `python3` (`python` on Windows). Set
`NR_PYTHON` to use another interpreter, such as a virtual environment's.

A plugin that fails, takes more than 60 s, or writes something RocketCooker
can't read never stops the check. What went wrong is listed in the
report's warnings (and in a message in the app), and none of that
plugin's checks are added.

## Writing one

With the `rocketcooker` Python module installed, the helper does the reading
and writing:

```python
from rocketcooker import plugin

def check(ctx):
    for fins in ctx.parts_of("trapezoidfinset"):
        r = ctx.result(fins)
        hot = r["peak_surface_temperature"] - 273.15
        status = "pass" if hot <= 80 else "marginal"
        yield plugin.Check(fins, "Paint temperature", status, "peaks at %.0f °C" % hot)

plugin.run(check)
```

`examples/plugins/club_rules.py` is a full example: rail-exit speed,
landing speed and paint temperature against a club's rules.

The context (`ctx`) has:

| | |
|---|---|
| `ctx.parts` | every part: `index`, `name`, `kind` (OpenRocket's, such as `bodytube`, `nosecone`, `trapezoidfinset`, `parachute`), `parent`, `stage`, `x` and `length` (m, from the nose tip), `mass` (kg), `material`, `external` |
| `ctx.parts_of(*kinds)` | parts of those kinds |
| `ctx.part(name)` | the one part with that name |
| `ctx.result(part)` | the report's entry for the part: `peak_surface_temperature` (K), `peak_inner_temperature`, `peak_stress` (Pa), `utilisation`, `checks`, `status`, `library_id` |
| `ctx.report` | the whole report: `design`, `simulation`, `max_mach`, `assumptions`, `warnings`, `parts`, `status` |
| `ctx.results` | everything `nr check --json` writes: `report`, `recovery` (deployments and landings), `rail` (exit speed, side loads), `heating`, `load_envelope`, `loads_at_max_q` |
| `ctx.design["geometry"]` | each part's shape, as the 3D view draws it |
| `ctx.note(text)` | add a line to the report's assumptions |

Units are SI throughout: metres, kilograms, seconds, kelvin, pascals.

`plugin.Check(part, name, status, detail="", time=None)`: `part` is a part
from the context, its index, or its name (which must be unique); `status`
is `"pass"`, `"marginal"`, `"fail"` or `"no_data"`; `time` is the flight
time the check is about, in seconds. The check is shown as
`name (plugin file name)`.

## Without the helper

The helper is a convenience: any program that speaks the protocol works,
and a script that only uses `json` needs nothing installed.

RocketCooker writes one JSON document to the plugin's stdin:

```json
{ "api": 1,
  "design": { "name": "...", "parts": [ ... ], "geometry": { ... } },
  "results": { "report": { ... }, "recovery": { ... }, "rail": { ... }, ... } }
```

and reads one from its stdout:

```json
{ "checks": [ { "part": 7, "name": "Paint temperature", "status": "pass", "detail": "peaks at 24 °C" } ],
  "notes": [ "club rules 2026" ] }
```

A non-zero exit status means the plugin failed; the last line it wrote to
stderr is shown as the reason. The whole reply is checked before anything
is added, so one bad check adds nothing.
