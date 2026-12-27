import math
import pathlib

import pytest
import rocketcooker as nr

EXAMPLES = pathlib.Path(__file__).resolve().parents[2] / "validation" / "openrocket" / "examples"


def design(name):
    return nr.load(str(EXAMPLES / f"{name}.ork"))


def test_design_overview():
    d = design("A simple model rocket")
    assert d.name
    assert len(d.simulations) >= 1
    parts = d.parts
    assert any(p["kind"] == "nosecone" for p in parts)
    assert all(p["mass"] >= 0 for p in parts)
    cna, cp = d.lift(0.3, 2.0)
    assert cna > 2 and 0 < cp < d.length
    assert d.drag(0.3)["total"] > 0.2
    # OpenRocket 26's lift model gives more fin lift than 23.09's.
    assert cna > d.lift(0.3, 2.0, interference="barrowman")[0]


def test_simulate():
    d = design("A simple model rocket")
    (f,) = d.simulate(0)
    # Agreement with OpenRocket is checked by the Rust tests; here, sanity.
    assert 30 < f.apogee < 80
    assert f.max_mach < 0.2 and f.landing_speed and f.landing_speed > 1
    assert f.event_time("apogee") > 1
    assert len(f["altitude"]) == len(f) == len(f.data["time"])
    assert "mach_number" in f.columns
    with pytest.raises(KeyError):
        f["nope"]


def test_options_change_the_flight():
    d = design("A simple model rocket")
    base = d.simulate(wind_speed=0)[0]
    windy = d.simulate(wind_speed=6)[0]
    assert math.hypot(*windy.landing_point) > math.hypot(*base.landing_point) + 5
    assert d.simulate(thrust_factor=1.1)[0].apogee > base.apogee * 1.05
    with pytest.raises(ValueError):
        d.simulate(warp_speed=9)


def test_stages_fly_separately():
    flights = design("Parallel booster staging").simulate()
    assert len(flights) == 2
    assert flights[0].apogee > flights[1].apogee


def test_disperse():
    d = design("A simple model rocket")
    r = d.disperse(runs=30, seed=3, vary={"wind_speed": ("uniform", 2.0)})
    assert r["failed"] == 0 and r["assumed_spreads"]
    assert r["uncertainties"]["wind_speed"] == ("uniform", 2.0)
    a = r["apogee"]
    assert a["n"] == 30 and a["min"] <= a["p50"] <= a["max"] and a["sd"] > 0
    (land,) = r["landings"]
    assert land["n"] == 30 and land["radius_95"] >= land["radius_50"]
    assert len(r["all_runs"]) == 30
    assert r == d.disperse(runs=30, seed=3, vary={"wind_speed": ("uniform", 2.0)})
    with pytest.raises(ValueError):
        d.disperse(vary={"cg_axial": ("log_normal", 0.1)})


def test_motor_files_fill_missing_curves(tmp_path):
    # An OpenRocket 23.09-style file names its motor but carries no curve.
    import zipfile

    src = EXAMPLES / "A simple model rocket.ork"
    with zipfile.ZipFile(src) as z:
        names = z.namelist()
        xml = z.read("rocket.ork").decode()
        eng = [n for n in names if n.endswith((".eng", ".rse"))]
        curves = {n: z.read(n) for n in eng}
    if not curves:
        pytest.skip("example carries no separate curve files")
    stripped = tmp_path / "bare.ork"
    with zipfile.ZipFile(stripped, "w") as z:
        z.writestr("rocket.ork", xml)
    motors = tmp_path / "motors"
    motors.mkdir()
    for n, b in curves.items():
        (motors / pathlib.Path(n).name).write_bytes(b)
    with pytest.raises(ValueError):
        nr.load(str(stripped), motors=[str(tmp_path / "empty")]).simulate()
    d = nr.load(str(stripped), motors=[str(motors)])
    assert any("thrust curve from" in w for w in d.warnings)
    assert d.simulate()[0].apogee == pytest.approx(design("A simple model rocket").simulate()[0].apogee, rel=1e-6)


def test_compare_log(tmp_path):
    d = design("A simple model rocket")
    f = d.simulate(drag_factor=1.25)[0]
    t0 = f.event_time("launch") or 0.0
    rows = ["time (s),altitude (m)"]
    rows += [f"{t - t0:.3f},{h:.2f}" for t, h in zip(f["time"], f["altitude"])]
    p = tmp_path / "log.csv"
    p.write_text("\n".join(rows))
    c = d.compare_log(str(p))
    assert c["drag_factor"] == pytest.approx(1.25, abs=0.03)
    assert c["fitted"]["apogee"] == pytest.approx(c["logged"]["apogee"], rel=0.005)
    assert c["simulated"]["apogee"] > c["logged"]["apogee"]
