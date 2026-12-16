//! Propellant described by one or more pressure ranges (Saint-Robert burn law).
use crate::GAS_CONSTANT;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub min_pressure: f64,
    pub max_pressure: f64,
    pub a: f64,
    pub n: f64,
    /// Specific heat ratio.
    pub k: f64,
    /// Combustion temperature, K.
    pub t: f64,
    /// Exhaust molar mass, g/mol.
    pub m: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Propellant {
    pub name: String,
    pub density: f64,
    pub tabs: Vec<Tab>,
}

impl Propellant {
    /// Generic starting formulas. Characterise your own propellant before relying on them.
    pub fn library() -> Vec<Propellant> {
        let single = |name: &str, density, a, n, k, t, m| Propellant {
            name: name.into(),
            density,
            tabs: vec![Tab { min_pressure: 0.0, max_pressure: 1.0342e7, a, n, k, t, m }],
        };
        vec![
            single("APCP (generic)", 1680.0, 3.517e-5, 0.3273, 1.21, 2800.0, 23.67),
            single("KNSB (generic)", 1750.0, 1.0e-4, 0.25, 1.136, 1600.0, 39.9),
            single("KNDX (generic)", 1785.0, 1.2e-4, 0.25, 1.131, 1710.0, 42.39),
        ]
    }

    /// The tab covering `p`, or the one whose bounds are nearest.
    pub fn tab(&self, p: f64) -> &Tab {
        if let Some(t) = self.tabs.iter().find(|t| t.min_pressure < p && p < t.max_pressure) {
            return t;
        }
        let gap = |t: &Tab| (p - t.min_pressure).abs().min((p - t.max_pressure).abs());
        self.tabs.iter().min_by(|a, b| gap(a).total_cmp(&gap(b))).expect("propellant has a tab")
    }

    pub fn burn_rate(&self, p: f64) -> f64 {
        let t = self.tab(p);
        t.a * p.powf(t.n)
    }

    /// Steady-state chamber pressure at a given Kn.
    pub fn pressure_from_kn(&self, kn: f64) -> f64 {
        let lowest = self.tabs.iter().map(|t| t.min_pressure).fold(f64::INFINITY, f64::min);
        let highest = self.tabs.iter().map(|t| t.max_pressure).fold(0.0, f64::max);
        let mut best = (f64::INFINITY, 0.0);
        for t in &self.tabs {
            let flow = (t.k / (GAS_CONSTANT / t.m * t.t)
                * (2.0 / (t.k + 1.0)).powf((t.k + 1.0) / (t.k - 1.0)))
            .sqrt();
            let p = (kn * self.density * t.a / flow).powf(1.0 / (1.0 - t.n));
            let above = t.min_pressure < p || t.min_pressure == lowest;
            let below = p < t.max_pressure || t.max_pressure == highest;
            if above && below {
                return p;
            }
            let err = (t.min_pressure - p).abs().min((p - t.max_pressure).abs());
            if err < best.0 {
                best = (err, p);
            }
        }
        best.1
    }

    pub fn covers(&self, p: f64) -> bool {
        self.tabs.iter().any(|t| t.min_pressure < p && p < t.max_pressure)
    }
}
