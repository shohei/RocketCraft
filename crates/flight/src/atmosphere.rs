//! Standard atmosphere, gravity and wind.
use crate::math::V3;

const R: f64 = 287.053;
const G: f64 = 9.80665;
const LAYERS: [(f64, f64); 8] = [
    (0.0, 288.15),
    (11_000.0, 216.65),
    (20_000.0, 216.65),
    (32_000.0, 228.65),
    (47_000.0, 270.65),
    (51_000.0, 270.65),
    (71_000.0, 214.65),
    (84_852.0, 186.95),
];

#[derive(Clone, Copy, Debug)]
pub struct Air {
    pub temperature: f64,
    pub pressure: f64,
}

impl Air {
    pub fn density(&self) -> f64 {
        self.pressure / (R * self.temperature)
    }
    /// Linearised as in OpenRocket, so Mach numbers are comparable.
    pub fn sound_speed(&self) -> f64 {
        165.77 + 0.606 * self.temperature
    }
    pub fn kinematic_viscosity(&self) -> f64 {
        (3.7291e-6 + 4.9944e-8 * self.temperature) / self.density()
    }
}

fn geopotential(h: f64) -> f64 {
    const E: f64 = 6_356_766.0;
    E * h / (E + h)
}

/// Pressure after climbing from `h0` to `h` in a layer with a linear temperature profile.
fn climb(p0: f64, t0: f64, t: f64, dh: f64) -> f64 {
    if dh == 0.0 {
        return p0;
    }
    let rate = (t - t0) / dh;
    if rate.abs() > 1e-6 {
        p0 * (t / t0).powf(-G / (rate * R))
    } else {
        p0 * (-G * dh / (R * t0)).exp()
    }
}

#[derive(Clone, Debug)]
pub struct Atmosphere {
    layers: Vec<(f64, f64, f64)>,
}

impl Atmosphere {
    /// ISA profile adjusted to a measured temperature and pressure at `altitude`.
    pub fn new(altitude: f64, temperature: f64, pressure: f64) -> Self {
        let h = geopotential(altitude.max(0.0)).min(10_000.0);
        let rate = (LAYERS[1].1 - temperature) / (LAYERS[1].0 - h);
        let t0 = temperature - rate * h;
        let p0 = pressure * pressure / climb(pressure, t0, temperature, h);
        let mut layers = vec![(0.0, t0, p0)];
        for &(lh, lt) in &LAYERS[1..] {
            let (ph, pt, pp) = *layers.last().unwrap();
            layers.push((lh, lt, climb(pp, pt, lt, lh - ph)));
        }
        Atmosphere { layers }
    }

    pub fn at(&self, altitude: f64) -> Air {
        let h = geopotential(altitude).clamp(0.0, LAYERS[7].0);
        let i = self.layers.partition_point(|l| l.0 <= h).clamp(1, 7) - 1;
        let (h0, t0, p0) = self.layers[i];
        let (h1, t1, _) = self.layers[i + 1];
        let t = t0 + (t1 - t0) * (h - h0) / (h1 - h0);
        Air { temperature: t, pressure: climb(p0, t0, t, h - h0) }
    }
}

/// WGS84 surface gravity with inverse-square falloff.
pub fn gravity(latitude_deg: f64, altitude: f64) -> f64 {
    let s2 = latitude_deg.to_radians().sin().powi(2);
    let g0 = 9.7803267714 * (1.0 + 0.00193185138639 * s2) / (1.0 - 0.00669437999013 * s2).sqrt();
    g0 * (6_371_000.0 / (6_371_000.0 + altitude)).powi(2)
}

/// Small deterministic generator, so a seed always reproduces a flight.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn uniform(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn gauss(&mut self) -> f64 {
        (-2.0 * (1.0 - self.uniform()).ln()).sqrt() * (2.0 * std::f64::consts::PI * self.uniform()).cos()
    }
}

/// Average wind plus turbulence with a Kolmogorov-like f^(-5/3) spectrum.
#[derive(Clone, Debug)]
pub struct Wind {
    average: f64,
    deviation: f64,
    toward: V3,
    samples: Vec<f64>,
}

const WIND_STEP: f64 = 0.05;

impl Wind {
    pub fn new(average: f64, deviation: f64, direction_rad: f64, seed: u64) -> Self {
        const A1: f64 = -5.0 / 6.0;
        const A2: f64 = A1 * (1.0 - 5.0 / 6.0) / 2.0;
        let mut rng = Rng::new(seed);
        let n = 16_384;
        let (mut x1, mut x2) = (0.0, 0.0);
        let mut samples: Vec<f64> = (0..n + 1000)
            .map(|_| {
                let x = rng.gauss() - A1 * x1 - A2 * x2;
                x2 = x1;
                x1 = x;
                x
            })
            .skip(1000)
            .collect();
        let rms = (samples.iter().map(|s| s * s).sum::<f64>() / n as f64).sqrt();
        samples.iter_mut().for_each(|s| *s /= rms);
        Wind { average, deviation, toward: V3(direction_rad.sin(), direction_rad.cos(), 0.0), samples }
    }
    pub fn at(&self, t: f64) -> V3 {
        let x = t.max(0.0) / WIND_STEP;
        let (i, f, n) = (x as usize, x.fract(), self.samples.len());
        let s = self.samples[i % n] * (1.0 - f) + self.samples[(i + 1) % n] * f;
        self.toward * (self.average + self.deviation * s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isa_reference_points() {
        let a = Atmosphere::new(0.0, 288.15, 101_325.0);
        assert!((a.at(0.0).density() - 1.225).abs() < 1e-3);
        let p = a.at(11_019.0); // 11 km geopotential
        assert!((p.pressure - 22_632.0).abs() < 20.0 && (p.temperature - 216.65).abs() < 0.05);
        let s = Atmosphere::new(1400.0, 290.0, 86_000.0).at(1400.0);
        assert!((s.pressure - 86_000.0).abs() < 1.0 && (s.temperature - 290.0).abs() < 1e-6);
    }
}
