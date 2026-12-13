//! Margin-of-safety and temperature-limit checks that produce part verdicts.

/// Overall verdict for one check or one part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Pass,
    /// Passes only with no factor of safety (FS = 1).
    Marginal,
    Fail,
}

/// Margin of safety MS = allowable / (FS · applied) − 1.
pub fn margin_of_safety(allowable: f64, applied: f64, factor_of_safety: f64) -> f64 {
    if applied <= 0.0 {
        return f64::INFINITY;
    }
    allowable / (factor_of_safety * applied) - 1.0
}

/// Verdict for a load check with a required factor of safety.
pub fn load_verdict(allowable: f64, applied: f64, factor_of_safety: f64) -> Verdict {
    if margin_of_safety(allowable, applied, factor_of_safety) >= 0.0 {
        Verdict::Pass
    } else if margin_of_safety(allowable, applied, 1.0) >= 0.0 {
        Verdict::Marginal
    } else {
        Verdict::Fail
    }
}

/// Default margin below glass transition for resins and composites, K
/// (Tg_wet − 50 °F, a common composites design practice).
pub const TG_MARGIN_K: f64 = 27.78;

/// Verdict for a peak temperature against a glass transition temperature.
/// Pass below Tg − margin, Marginal between, Fail at or above Tg.
pub fn tg_verdict(peak_temperature: f64, glass_transition: f64, margin: f64) -> Verdict {
    if peak_temperature < glass_transition - margin {
        Verdict::Pass
    } else if peak_temperature < glass_transition {
        Verdict::Marginal
    } else {
        Verdict::Fail
    }
}

/// Verdict for flutter: ratio of flutter speed to flight speed against the
/// required ratio (default 1.5).
pub fn flutter_verdict(flutter_speed: f64, flight_speed: f64, required_ratio: f64) -> Verdict {
    load_verdict(flutter_speed, flight_speed, required_ratio)
}

/// Fraction of a matrix-dominated composite property left at temperature
/// `t`, from Chamis's hygrothermal degradation fit (NASA TM-83320, 1983,
/// figure 10): P/P0 = √((Tgw − T) / (Tgd − T0)). `tg_wet` is the glass
/// transition of the resin as it is (equal to `tg_dry` for a dry resin),
/// `t0` the temperature of the reference value. Zero at or above Tgw; one
/// at or below T0. Any consistent temperature unit works.
pub fn chamis_retention(tg_wet: f64, t: f64, tg_dry: f64, t0: f64) -> f64 {
    if t <= t0 {
        return 1.0;
    }
    if t >= tg_wet || tg_dry <= t0 {
        return 0.0;
    }
    ((tg_wet - t) / (tg_dry - t0)).sqrt().min(1.0)
}

/// Worst of several verdicts.
pub fn worst(verdicts: impl IntoIterator<Item = Verdict>) -> Verdict {
    verdicts.into_iter().max().unwrap_or(Verdict::Pass)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_bands() {
        assert_eq!(load_verdict(150.0, 100.0, 1.5), Verdict::Pass);
        assert_eq!(load_verdict(120.0, 100.0, 1.5), Verdict::Marginal);
        assert_eq!(load_verdict(90.0, 100.0, 1.5), Verdict::Fail);
        assert_eq!(worst([Verdict::Pass, Verdict::Marginal]), Verdict::Marginal);
    }
}
