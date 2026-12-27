"""Example plugin: a club's own launch rules, checked after RocketCooker's.

Run it with:  nr check rocket.ork --plugin examples/plugins/club_rules.py
or copy it into the app's plugins folder (Settings shows where).

Needs the RocketCooker Python module (pip install rocketcooker, or maturin develop
in crates/nr-py). The rules below are an example; change them to yours.
"""

from rocketcooker import plugin

MIN_RAIL_EXIT_SPEED = 15.0  # m/s
MAX_LANDING_SPEED = 7.0  # m/s, under the main parachute
MAX_FIN_SKIN = 80.0  # °C, for painted fins


def check(ctx):
    ctx.note("club rules: rail exit at least %.0f m/s, landing at most %.0f m/s, fins under %.0f °C"
             % (MIN_RAIL_EXIT_SPEED, MAX_LANDING_SPEED, MAX_FIN_SKIN))

    rail = ctx.results.get("rail")
    nose = ctx.parts_of("nosecone")
    if rail and nose:
        v = rail["exit_speed"]
        status = "pass" if v >= MIN_RAIL_EXIT_SPEED else "fail"
        yield plugin.Check(nose[0], "Club rail exit speed", status,
                           "leaves the rail at %.1f m/s; the club asks for %.0f m/s" % (v, MIN_RAIL_EXIT_SPEED))

    landings = (ctx.results.get("recovery") or {}).get("landings") or []
    chutes = ctx.parts_of("parachute")
    if landings and chutes:
        worst = max(landings, key=lambda l: l["velocity"])
        status = "pass" if worst["velocity"] <= MAX_LANDING_SPEED else "fail"
        yield plugin.Check(chutes[-1], "Club landing speed", status,
                           "%s lands at %.1f m/s; the club allows %.0f m/s"
                           % (worst["branch"], worst["velocity"], MAX_LANDING_SPEED))

    for fins in ctx.parts_of("trapezoidfinset", "ellipticalfinset", "freeformfinset"):
        r = ctx.result(fins)
        if not r or r.get("peak_surface_temperature") is None:
            continue
        t = r["peak_surface_temperature"] - 273.15
        status = "pass" if t <= MAX_FIN_SKIN else "marginal"
        yield plugin.Check(fins, "Paint temperature", status,
                           "fin skin peaks at %.0f °C; the paint is rated to %.0f °C" % (t, MAX_FIN_SKIN))


plugin.run(check)
