//! Wind turbulence: OpenRocket's pink-noise gusts.
//!
//! OpenRocket (`PinkNoiseWindModel`) draws Gaussian numbers from Java's
//! `Random`, filters them into pink noise (spectrum 1/f^α with α = 5/3,
//! Kolmogorov's value for wind, two poles), takes one value every 0.05 s,
//! interpolates linearly between them and scales by the wind's standard
//! deviation (turbulence intensity × mean speed) over the noise's own
//! standard deviation, 2.252. The gust is added to the wind speed along
//! the wind's direction.
//!
//! The generator is ported exactly, `java.util.Random` included, so a seed
//! gives OpenRocket's own gust sequence. OpenRocket picks a new random seed
//! for each simulation and does not store it; we use a fixed seed so a
//! flight is the same every time it is flown, and Monte Carlo runs vary it.

/// `java.util.Random`: the 48-bit linear congruential generator and its
/// polar-method Gaussian.
pub struct JavaRandom {
    seed: u64,
    next_gaussian: Option<f64>,
}

const MULT: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: i64) -> JavaRandom {
        JavaRandom {
            seed: (seed as u64 ^ MULT) & MASK,
            next_gaussian: None,
        }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULT).wrapping_add(0xB)) & MASK;
        (self.seed >> (48 - bits)) as i64 as i32
    }

    pub fn next_double(&mut self) -> f64 {
        let hi = (self.next(26) as i64) << 27;
        let lo = self.next(27) as i64;
        (hi + lo) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.next_gaussian.take() {
            return g;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let m = (-2.0 * s.ln() / s).sqrt();
                self.next_gaussian = Some(v2 * m);
                return v1 * m;
            }
        }
    }
}

/// OpenRocket's `PinkNoise`: an IIR filter on white Gaussian noise.
pub struct PinkNoise {
    multipliers: Vec<f64>,
    values: Vec<f64>,
    rnd: JavaRandom,
}

impl PinkNoise {
    pub fn new(alpha: f64, poles: usize, rnd: JavaRandom) -> PinkNoise {
        let mut multipliers = Vec::with_capacity(poles);
        let mut a = 1.0;
        for i in 0..poles {
            a = (i as f64 - alpha / 2.0) * a / (i as f64 + 1.0);
            multipliers.push(a);
        }
        let mut p = PinkNoise {
            multipliers,
            values: vec![0.0; poles],
            rnd,
        };
        // Fill the history, as OpenRocket does.
        for _ in 0..5 * poles {
            p.next_value();
        }
        p
    }

    pub fn next_value(&mut self) -> f64 {
        let mut x = self.rnd.next_gaussian();
        for (m, v) in self.multipliers.iter().zip(&self.values) {
            x -= m * v;
        }
        self.values.rotate_right(1);
        self.values[0] = x;
        x
    }
}

/// Seconds between gust samples.
pub const DELTA_T: f64 = 0.05;
/// Standard deviation of the pink noise itself (OpenRocket's constant).
const STDDEV: f64 = 2.252;
/// OpenRocket xors every wind seed with this.
const SEED_RANDOMIZATION: i32 = 0x7343_AA03;

/// A gust sequence: unit-variance values every [`DELTA_T`] seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Gusts {
    values: Vec<f64>,
}

impl Gusts {
    /// The gusts OpenRocket's average-wind model draws with `seed`, for
    /// `duration` seconds.
    pub fn new(seed: i32, duration: f64) -> Gusts {
        let mut noise = PinkNoise::new(
            5.0 / 3.0,
            2,
            JavaRandom::new((seed ^ SEED_RANDOMIZATION) as i64),
        );
        let n = (duration.max(0.0) / DELTA_T).ceil() as usize + 2;
        Gusts {
            values: (0..n).map(|_| noise.next_value() / STDDEV).collect(),
        }
    }

    /// The gust at time `t` (s), in standard deviations of the wind.
    pub fn at(&self, t: f64) -> f64 {
        if self.values.is_empty() {
            return 0.0;
        }
        let x = (t.max(0.0) / DELTA_T).min((self.values.len() - 1) as f64);
        let k = (x.floor() as usize).min(self.values.len().saturating_sub(2));
        let a = x - k as f64;
        let next = self.values.get(k + 1).copied().unwrap_or(self.values[k]);
        self.values[k] * (1.0 - a) + next * a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_java() {
        // new java.util.Random(42): nextInt() = -1170105035, nextDouble()
        // after a fresh seed = 0.7275636800328681, nextGaussian() =
        // 1.1419053154730547 (Java's documented generator).
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next(32), -1170105035);
        let mut r = JavaRandom::new(42);
        assert!((r.next_double() - 0.7275636800328681).abs() < 1e-16);
        let mut r = JavaRandom::new(42);
        assert!((r.next_gaussian() - 1.1419053154730547).abs() < 1e-15);
    }

    #[test]
    fn gusts_have_unit_spread_and_vary_slowly() {
        let g = Gusts::new(0, 2000.0);
        let n = g.values.len() as f64;
        let mean = g.values.iter().sum::<f64>() / n;
        let sd = (g.values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
        // OpenRocket's 2.252 makes the spread about one standard deviation.
        assert!((sd - 1.0).abs() < 0.25, "sd {sd}");
        // Interpolated between samples.
        let mid = g.at(0.025);
        assert!((mid - (g.values[0] + g.values[1]) / 2.0).abs() < 1e-12);
        assert_eq!(Gusts::new(7, 10.0), Gusts::new(7, 10.0));
        assert_ne!(Gusts::new(7, 10.0), Gusts::new(8, 10.0));
    }
}
