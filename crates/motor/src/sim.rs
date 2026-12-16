//! Quasi-steady burn simulation.
use crate::nozzle::circle_area;
use crate::{Motor, Propellant, ATM, G0, GAS_CONSTANT};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub level: Level,
    pub text: String,
    pub location: String,
}

impl Alert {
    pub fn new(level: Level, text: impl Into<String>, location: impl Into<String>) -> Self {
        Alert { level, text: text.into(), location: location.into() }
    }
}

/// Time history of one burn. Per-grain channels are indexed `[step][grain]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MotorResult {
    pub alerts: Vec<Alert>,
    pub success: bool,
    pub time: Vec<f64>,
    pub kn: Vec<f64>,
    pub pressure: Vec<f64>,
    pub force: Vec<f64>,
    pub volume_loading: Vec<f64>,
    pub exit_pressure: Vec<f64>,
    pub d_throat: Vec<f64>,
    pub mass: Vec<Vec<f64>>,
    pub mass_flow: Vec<Vec<f64>>,
    pub mass_flux: Vec<Vec<f64>>,
    pub regression: Vec<Vec<f64>>,
    pub web: Vec<Vec<f64>>,
    pub mach: Vec<Vec<f64>>,
    pub port_ratio: Option<f64>,
}

fn peak(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

impl MotorResult {
    pub fn burn_time(&self) -> f64 {
        self.time.last().copied().unwrap_or(0.0)
    }
    pub fn impulse(&self) -> f64 {
        self.time.windows(2).zip(&self.force[1.min(self.force.len())..]).map(|(t, f)| f * (t[1] - t[0])).sum()
    }
    pub fn average_thrust(&self) -> f64 {
        self.force.iter().sum::<f64>() / self.force.len().max(1) as f64
    }
    pub fn peak_thrust(&self) -> f64 {
        peak(&self.force)
    }
    pub fn peak_pressure(&self) -> f64 {
        peak(&self.pressure)
    }
    pub fn average_pressure(&self) -> f64 {
        self.pressure.iter().sum::<f64>() / self.pressure.len().max(1) as f64
    }
    pub fn peak_kn(&self) -> f64 {
        peak(&self.kn)
    }
    pub fn peak_mass_flux(&self) -> f64 {
        self.mass_flux.iter().map(|v| peak(v)).fold(0.0, f64::max)
    }
    pub fn peak_mach(&self) -> f64 {
        self.mach.iter().map(|v| peak(v)).fold(0.0, f64::max)
    }
    pub fn propellant_mass(&self) -> f64 {
        self.mass.first().map_or(0.0, |m| m.iter().sum())
    }
    pub fn isp(&self) -> f64 {
        let m = self.propellant_mass();
        if m > 0.0 { self.impulse() / (m * G0) } else { 0.0 }
    }
    /// NAR/TRA style letter and average thrust, e.g. `K512`.
    pub fn designation(&self) -> String {
        let i = self.impulse();
        if i < 1.25 {
            return "N/A".into();
        }
        let mut order = (i / 1.25).log2().floor() as u32 + 1;
        let mut letters = String::new();
        while order > 0 {
            order -= 1;
            letters.insert(0, (b'A' + (order % 26) as u8) as char);
            order /= 26;
        }
        format!("{letters}{:.0}", self.average_thrust())
    }
    pub fn has_errors(&self) -> bool {
        self.alerts.iter().any(|a| a.level == Level::Error)
    }

    pub fn csv(&self) -> String {
        let grains = self.mass.first().map_or(0, Vec::len);
        let mut s = String::from("Time(s),Kn,Chamber Pressure(Pa),Thrust(N),Volume Loading(%),Nozzle Exit Pressure(Pa),Change in Throat Diameter(m)");
        let per: [(&str, &Vec<Vec<f64>>); 6] = [
            ("Propellant Mass|kg", &self.mass),
            ("Mass Flow|kg/s", &self.mass_flow),
            ("Mass Flux|kg/(m^2*s)", &self.mass_flux),
            ("Regression Depth|m", &self.regression),
            ("Web|m", &self.web),
            ("Core Mach Number|", &self.mach),
        ];
        for (n, _) in &per {
            let (name, unit) = n.split_once('|').unwrap();
            for g in 1..=grains {
                s += &format!(",{name}(G{g}{}{unit})", if unit.is_empty() { "" } else { ";" });
            }
        }
        s.push('\n');
        for i in 0..self.time.len() {
            s += &format!(
                "{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{:.8}",
                self.time[i], self.kn[i], self.pressure[i], self.force[i],
                self.volume_loading[i], self.exit_pressure[i], self.d_throat[i]
            );
            for (_, ch) in &per {
                for v in &ch[i] {
                    s += &format!(",{v:.6}");
                }
            }
            s.push('\n');
        }
        s
    }
}

/// Core Mach number from the compressible mass-flux relation (subsonic branch).
fn core_mach(prop: &Propellant, pc: f64, flux: f64) -> f64 {
    if pc <= ATM {
        return 0.0;
    }
    let t = prop.tab(pc);
    let scale = pc * (t.k * t.m / (GAS_CONSTANT * t.t)).sqrt();
    let f = |m: f64| scale * m * (1.0 + (t.k - 1.0) / 2.0 * m * m).powf(-(t.k + 1.0) / (2.0 * (t.k - 1.0)));
    if flux >= f(1.0) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if f(mid) < flux { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

pub fn simulate(motor: &Motor) -> MotorResult {
    let mut r = MotorResult::default();
    let cfg = &motor.config;
    let noz = &motor.nozzle;
    let error = |t: &str, l: &str| Alert::new(Level::Error, t, l);

    if motor.grains.is_empty() {
        r.alerts.push(error("Add at least one propellant grain", "Motor"));
    }
    for (i, g) in motor.grains.iter().enumerate() {
        if i > 0 && g.shape == crate::Shape::EndBurner {
            r.alerts.push(error("An end burner must be the forward-most grain", &format!("Grain {}", i + 1)));
        }
        r.alerts.extend(g.check().into_iter().map(|a| Alert { location: format!("Grain {}", i + 1), ..a }));
    }
    if noz.throat <= 0.0 {
        r.alerts.push(error("Throat diameter must be greater than 0", "Nozzle"));
    }
    if noz.exit < noz.throat {
        r.alerts.push(error("Exit must not be smaller than the throat", "Nozzle"));
    }
    if noz.efficiency <= 0.0 {
        r.alerts.push(error("Efficiency must be greater than 0", "Nozzle"));
    }
    match &motor.propellant {
        None => r.alerts.push(error("Choose a propellant", "Motor")),
        Some(p) => {
            if p.tabs.is_empty() || p.density <= 0.0 {
                r.alerts.push(error("Propellant needs a density and at least one pressure range", "Propellant"));
            }
            for (i, a) in p.tabs.iter().enumerate() {
                if a.max_pressure <= a.min_pressure {
                    r.alerts.push(error(&format!("Pressure range {} is empty or reversed", i + 1), "Propellant"));
                }
                for (j, b) in p.tabs.iter().enumerate() {
                    if i != j && b.min_pressure < a.max_pressure && a.max_pressure < b.max_pressure {
                        r.alerts.push(error(&format!("Pressure ranges {} and {} overlap", i + 1, j + 1), "Propellant"));
                    }
                }
            }
        }
    }
    if !(cfg.timestep > 0.0) {
        r.alerts.push(error("Time step must be greater than 0", "Settings"));
    }
    if r.has_errors() {
        return r;
    }
    let prop = motor.propellant.as_ref().unwrap();
    let mut grains = Vec::new();
    for (i, g) in motor.grains.iter().enumerate() {
        match g.prepare(cfg.map_dim) {
            Ok(p) => grains.push(p),
            Err(e) => r.alerts.push(error(&e, &format!("Grain {}", i + 1))),
        }
    }
    if r.has_errors() {
        return r;
    }

    let n = grains.len();
    let dt = cfg.timestep;
    let rho = prop.density;
    let volume: f64 = motor.grains.iter().map(|g| g.bounding_volume()).sum();
    let mut reg = vec![0.0; n];
    let kn_at = |reg: &[f64], d_throat: f64| {
        grains
            .iter()
            .zip(reg)
            .filter(|(g, &x)| g.web_left(x) > cfg.burnout_web)
            .map(|(g, &x)| g.surface_area(x))
            .sum::<f64>()
            / noz.throat_area(d_throat)
    };
    let loading = |reg: &[f64]| {
        100.0 * grains.iter().zip(reg).map(|(g, &x)| g.volume(x)).sum::<f64>() / volume
    };

    let kn0 = kn_at(&reg, 0.0);
    r.time.push(0.0);
    r.kn.push(kn0);
    r.pressure.push(prop.pressure_from_kn(kn0));
    r.force.push(0.0);
    r.mass.push(grains.iter().map(|g| g.volume(0.0) * rho).collect());
    r.volume_loading.push(loading(&reg));
    for ch in [&mut r.mass_flow, &mut r.mass_flux, &mut r.regression, &mut r.mach] {
        ch.push(vec![0.0; n]);
    }
    r.web.push(grains.iter().map(|g| g.web_left(0.0)).collect());
    r.exit_pressure.push(0.0);
    r.d_throat.push(0.0);

    r.port_ratio = grains[n - 1].port_area(0.0).map(|a| a / circle_area(noz.throat));
    if let Some(ratio) = r.port_ratio.filter(|x| *x < cfg.min_port_throat) {
        r.alerts.push(Alert::new(
            Level::Warning,
            format!("Initial port/throat ratio {ratio:.3} is below {:.3}", cfg.min_port_throat),
            "Nozzle",
        ));
    }

    let mut peak_force: f64 = 0.0;
    const MAX_STEPS: usize = 2_000_000;
    while r.time.len() < MAX_STEPS
        && (r.time.len() == 1 || *r.force.last().unwrap() > cfg.burnout_thrust * 0.01 * peak_force)
    {
        let pc = *r.pressure.last().unwrap();
        let last_mass = r.mass.last().unwrap().clone();
        let (mut mass, mut flow, mut flux, mut web) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let mut total_flow = 0.0;
        for (i, g) in grains.iter().enumerate() {
            if g.web_left(reg[i]) > cfg.burnout_web {
                let step = dt * prop.burn_rate(pc);
                flux[i] = g.peak_mass_flux(total_flow, dt, reg[i], step, rho);
                mass[i] = g.volume(reg[i]) * rho;
                total_flow += (last_mass[i] - mass[i]) / dt;
                reg[i] += step;
                web[i] = g.web_left(reg[i]);
            }
            flow[i] = total_flow;
        }
        let d_throat = *r.d_throat.last().unwrap();
        let kn = kn_at(&reg, d_throat);
        let pressure = if kn > 0.0 { prop.pressure_from_kn(kn) } else { 0.0 };
        let k = prop.tab(pressure).k;
        let exit = noz.exit_pressure(k, pressure);
        let cf = noz.adjusted_cf(pressure, cfg.ambient_pressure, k, d_throat, exit);
        let force = (cf * noz.throat_area(d_throat) * pressure).max(0.0);
        peak_force = peak_force.max(force);

        r.mach.push(flux.iter().map(|f| core_mach(prop, pressure, *f)).collect());
        r.regression.push(reg.clone());
        r.web.push(web);
        r.volume_loading.push(loading(&reg));
        r.mass.push(mass);
        r.mass_flow.push(flow);
        r.mass_flux.push(flux);
        r.kn.push(kn);
        r.pressure.push(pressure);
        r.exit_pressure.push(exit);
        r.force.push(force);
        r.time.push(r.time.last().unwrap() + dt);
        let slag = if pressure > 0.0 { noz.slag_coeff / pressure } else { 0.0 };
        r.d_throat.push(d_throat + 2.0 * dt * (pressure * noz.erosion_coeff - slag));
    }
    r.success = true;

    let mut warn = |cond: bool, text: &str, loc: &str| {
        if cond {
            r.alerts.push(Alert::new(Level::Warning, text, loc));
        }
    };
    let (flux, pmax, mach) = (
        r.mass_flux.iter().map(|v| peak(v)).fold(0.0, f64::max),
        peak(&r.pressure),
        r.mach.iter().map(|v| peak(v)).fold(0.0, f64::max),
    );
    let separated = r.exit_pressure.iter().filter(|p| **p < cfg.ambient_pressure * cfg.sep_pressure_ratio).count();
    warn(flux > cfg.max_mass_flux, "Peak mass flux is above the configured limit", "Motor");
    warn(pmax > cfg.max_pressure, "Peak pressure is above the configured limit", "Motor");
    warn(mach >= 1.0, "Core flow chokes (Mach 1 reached in a grain)", "Motor");
    warn(mach < 1.0 && mach > cfg.max_mach, "Core Mach number is above the configured limit", "Motor");
    warn(
        separated as f64 / r.exit_pressure.len() as f64 > cfg.flow_separation_warn,
        "Low exit pressure: nozzle flow may separate",
        "Nozzle",
    );
    warn(
        r.pressure.iter().any(|p| *p > 0.0 && !prop.covers(*p)),
        "Chamber pressure left the propellant's characterised range",
        "Propellant",
    );
    if r.average_thrust() < cfg.burnout_thrust {
        r.alerts.push(error("The motor produced no thrust; check Kn, pressure and expansion ratio", "Motor"));
    }
    r
}
