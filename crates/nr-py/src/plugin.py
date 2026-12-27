"""Helpers for RocketCooker plugins.

A plugin is a Python script that RocketCooker runs after its own checks. Write
a function that takes the check's context and returns checks, then hand it
to ``run``::

    from rocketcooker import plugin

    def check(ctx):
        for fins in ctx.parts_of("trapezoidfinset"):
            yield plugin.Check(fins, "Root chord", "pass", "long enough")

    plugin.run(check)

The function may return or yield ``Check`` objects (or plain dicts with the
same keys) and may call ``ctx.note(text)`` to add a line to the report's
assumptions. See docs/plugins.md for everything in the context.
"""

import json
import sys
import traceback

API = 1
STATUSES = ("pass", "marginal", "fail", "no_data")


class Check:
    """One check on one part. ``part`` is a part dict from the context, a
    part's index, or a part's name (which must be unique)."""

    def __init__(self, part, name, status, detail="", time=None):
        if status not in STATUSES:
            raise ValueError("status must be one of %s, not %r" % (", ".join(STATUSES), status))
        self.part = part["index"] if isinstance(part, dict) else part
        self.name = name
        self.status = status
        self.detail = detail
        self.time = time

    def to_json(self):
        d = {"part": self.part, "name": self.name, "status": self.status, "detail": self.detail}
        if self.time is not None:
            d["time"] = self.time
        return d


class Context:
    """What RocketCooker hands a plugin: the design and the check's results."""

    def __init__(self, data):
        self.data = data
        self.api = data.get("api")
        self.design = data["design"]
        self.parts = self.design["parts"]
        self.results = data["results"]
        self.report = self.results["report"]
        self.notes = []

    def parts_of(self, *kinds):
        """Parts of the given OpenRocket kinds, such as "bodytube"."""
        return [p for p in self.parts if p["kind"] in kinds]

    def part(self, name):
        """The one part with this name."""
        hits = [p for p in self.parts if p["name"] == name]
        if len(hits) != 1:
            raise KeyError("%d parts are named %r" % (len(hits), name))
        return hits[0]

    def result(self, part):
        """The report's entry for a part (peak temperature, stress, checks), or None."""
        idx = part["index"] if isinstance(part, dict) else part
        for p in self.report["parts"]:
            if p["component"] == idx:
                return p
        return None

    def note(self, text):
        """Add a line to the report's assumptions."""
        self.notes.append(str(text))


def run(fn, stdin=None, stdout=None):
    """Read the context, call ``fn(ctx)`` and write its checks for RocketCooker."""
    stdin = stdin or sys.stdin
    stdout = stdout or sys.stdout
    ctx = Context(json.load(stdin))
    if ctx.api != API:
        sys.stderr.write("this plugin helper speaks API %d, RocketCooker sent %r\n" % (API, ctx.api))
        sys.exit(2)
    try:
        got = fn(ctx) or []
        checks = [c.to_json() if isinstance(c, Check) else dict(c) for c in got]
    except Exception:
        traceback.print_exc()
        sys.exit(1)
    json.dump({"checks": checks, "notes": ctx.notes}, stdout)
    stdout.write("\n")
