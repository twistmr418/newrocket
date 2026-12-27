import io
import json

import pytest

from rocketcooker import plugin


CTX = {
    "api": 1,
    "design": {"name": "t", "parts": [
        {"index": 0, "name": "Nose cone", "kind": "nosecone"},
        {"index": 1, "name": "Fins", "kind": "trapezoidfinset"},
    ], "geometry": {}},
    "results": {"report": {"parts": [{"component": 1, "peak_surface_temperature": 340.0, "checks": []}]}},
}


def call(fn):
    out = io.StringIO()
    plugin.run(fn, stdin=io.StringIO(json.dumps(CTX)), stdout=out)
    return json.loads(out.getvalue())


def test_checks_and_notes_round_trip():
    def check(ctx):
        ctx.note("club rule 4.2")
        for f in ctx.parts_of("trapezoidfinset"):
            hot = ctx.result(f)["peak_surface_temperature"] - 273.15
            yield plugin.Check(f, "Paint", "marginal" if hot > 60 else "pass", "%.0f C" % hot)
        yield {"part": "Nose cone", "name": "Tip", "status": "pass"}

    got = call(check)
    assert got["notes"] == ["club rule 4.2"]
    assert got["checks"][0] == {"part": 1, "name": "Paint", "status": "marginal", "detail": "67 C"}
    assert got["checks"][1]["part"] == "Nose cone"


def test_bad_status_is_refused():
    with pytest.raises(ValueError):
        plugin.Check(0, "x", "great")


def test_plugin_errors_exit_non_zero():
    def check(ctx):
        raise RuntimeError("boom")

    with pytest.raises(SystemExit) as e:
        call(check)
    assert e.value.code == 1


def test_import_forms():
    import rocketcooker.plugin as p2
    assert p2 is plugin
