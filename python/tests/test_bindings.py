import pathlib
import pytest
import rocketcooker as nr

LIB = str(pathlib.Path(__file__).resolve().parents[2] / "materials" / "library")


def test_sea_level():
    a = nr.standard_atmosphere(0.0)
    assert a["temperature"] == pytest.approx(288.15)
    assert a["pressure"] == pytest.approx(101325.0)


def test_recovery_temperature_mach2():
    assert nr.recovery_temperature(288.15, 2.0) == pytest.approx(493.80, abs=0.01)


def test_material_refuses_hot_lookup():
    assert nr.material_property(LIB, "west-105-205", "density", 293.15) == 1180.0
    with pytest.raises(ValueError):
        nr.material_property(LIB, "west-105-205", "tensile_strength", 360.0)
