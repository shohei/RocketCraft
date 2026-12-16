//! Isentropic nozzle with divergence, throat-aspect and skin losses.
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nozzle {
    pub throat: f64,
    pub exit: f64,
    pub efficiency: f64,
    pub div_angle: f64,
    pub conv_angle: f64,
    pub throat_length: f64,
    pub slag_coeff: f64,
    pub erosion_coeff: f64,
}

impl Default for Nozzle {
    fn default() -> Self {
        Nozzle {
            throat: 0.01,
            exit: 0.025,
            efficiency: 0.9,
            div_angle: 15.0,
            conv_angle: 45.0,
            throat_length: 0.003,
            slag_coeff: 0.0,
            erosion_coeff: 0.0,
        }
    }
}

pub fn circle_area(d: f64) -> f64 {
    PI * d * d / 4.0
}

/// Throat/exit area ratio that produces the exit/chamber pressure ratio `p`.
fn area_ratio(k: f64, p: f64) -> f64 {
    ((k + 1.0) / 2.0).powf(1.0 / (k - 1.0))
        * p.powf(1.0 / k)
        * ((k + 1.0) / (k - 1.0) * (1.0 - p.powf((k - 1.0) / k))).max(0.0).sqrt()
}

impl Nozzle {
    pub fn throat_area(&self, d_throat: f64) -> f64 {
        circle_area(self.throat + d_throat)
    }

    /// Supersonic-branch exit pressure. The area ratio rises monotonically from 0
    /// at vacuum to 1 at the critical pressure ratio, so bisection always converges.
    pub fn exit_pressure(&self, k: f64, chamber: f64) -> f64 {
        let target = (self.throat / self.exit).powi(2);
        let (mut lo, mut hi) = (0.0, (2.0 / (k + 1.0)).powf(k / (k - 1.0)));
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if area_ratio(k, mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi) * chamber
    }

    pub fn ideal_cf(&self, pc: f64, pa: f64, k: f64, d_throat: f64, pe: f64) -> f64 {
        if pc == 0.0 {
            return 0.0;
        }
        let momentum = (2.0 * k * k / (k - 1.0)
            * (2.0 / (k + 1.0)).powf((k + 1.0) / (k - 1.0))
            * (1.0 - (pe / pc).powf((k - 1.0) / k)))
            .max(0.0)
            .sqrt();
        momentum + (pe - pa) * circle_area(self.exit) / (self.throat_area(d_throat) * pc)
    }

    pub fn adjusted_cf(&self, pc: f64, pa: f64, k: f64, d_throat: f64, pe: f64) -> f64 {
        let divergence = (1.0 + self.div_angle.to_radians().cos()) / 2.0;
        let aspect = self.throat_length / (self.throat + d_throat);
        let throat = if aspect > 0.45 { 0.95 } else { 0.99 - 0.0333 * aspect };
        let skin = 0.99;
        divergence * throat * self.efficiency * (skin * self.ideal_cf(pc, pa, k, d_throat, pe) + 1.0 - skin)
    }
}
