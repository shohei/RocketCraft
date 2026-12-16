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
    /// Aft port to throat area, or `None` when the aft grain has no port.
    pub port_ratio: Option<f64>,
    /// Thrust coefficient at the average pressure with the initial throat,
    /// without and with the nozzle losses.
    pub ideal_cf: f64,
    pub delivered_cf: f64,
}

fn peak(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

/// Class letter for a total impulse, followed by the average thrust.
pub fn designation(impulse: f64, average: f64) -> String {
    if impulse < 1.25 {
        return "N/A".into();
    }
    let mut order = (impulse / 1.25).log2().floor() as u32 + 1;
    let mut letters = String::new();
    while order > 0 {
        order -= 1;
        letters.insert(0, (b'A' + (order % 26) as u8) as char);
        order /= 26;
    }
    format!("{letters}{average:.0}")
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
    pub fn initial_kn(&self) -> f64 {
        self.kn.first().copied().unwrap_or(0.0)
    }
    /// Percent of the space inside the grains' outer diameter filled before the burn.
    pub fn initial_volume_loading(&self) -> f64 {
        self.volume_loading.first().copied().unwrap_or(0.0)
    }
    /// Index of the grain that sees the highest mass flux.
    pub fn peak_mass_flux_grain(&self) -> Option<usize> {
        let top = self.peak_mass_flux();
        self.mass_flux.iter().find_map(|v| v.iter().position(|f| *f == top && top > 0.0))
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
        designation(self.impulse(), self.average_thrust())
    }
    /// How far the impulse lies between the bottom (0) and top (1) of its letter class.
    pub fn class_fraction(&self) -> f64 {
        let i = self.impulse() / 1.25;
        if i < 1.0 { 0.0 } else { i / 2f64.powf(i.log2().floor()) - 1.0 }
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

/// A value next to its limit, with enough decimals to tell them apart.
fn versus(value: f64, limit: f64, decimals: usize) -> (String, String) {
    let at = |d: usize| (format!("{value:.d$}"), format!("{limit:.d$}"));
    (decimals..decimals + 6).map(at).find(|(v, l)| v != l).unwrap_or_else(|| at(decimals))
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
        let (v, l) = versus(ratio, cfg.min_port_throat, 2);
        r.alerts.push(Alert::new(
            Level::Warning,
            format!("Initial port/throat ratio is {v} (min {l})"),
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

    let pc = r.average_pressure();
    let k = prop.tab(pc).k;
    let pe = noz.exit_pressure(k, pc);
    r.ideal_cf = noz.ideal_cf(pc, cfg.ambient_pressure, k, 0.0, pe);
    r.delivered_cf = noz.adjusted_cf(pc, cfg.ambient_pressure, k, 0.0, pe);

    let (flux, pmax, mach) = (r.peak_mass_flux(), r.peak_pressure(), r.peak_mach());
    let flux_grain = r.peak_mass_flux_grain().map_or(String::new(), |g| format!(" in grain {}", g + 1));
    let mut warn = |cond: bool, text: String, loc: &str| {
        if cond {
            r.alerts.push(Alert::new(Level::Warning, text, loc));
        }
    };
    let separated = r.exit_pressure.iter().filter(|p| **p < cfg.ambient_pressure * cfg.sep_pressure_ratio).count();
    let (v, l) = versus(flux, cfg.max_mass_flux, 0);
    warn(flux > cfg.max_mass_flux, format!("Peak mass flux{flux_grain} is {v} kg/(m²·s) (max {l})"), "Motor");
    let (v, l) = versus(pmax / 1e6, cfg.max_pressure / 1e6, 2);
    warn(pmax > cfg.max_pressure, format!("Peak pressure is {v} MPa (max {l})"), "Motor");
    let (v, l) = versus(mach, cfg.max_mach, 2);
    warn(mach >= 1.0, format!("Core flow chokes: Mach 1 reached in a grain (max {l})"), "Motor");
    warn(mach < 1.0 && mach > cfg.max_mach, format!("Peak core Mach number is {v} (max {l})"), "Motor");
    let part = separated as f64 / r.exit_pressure.len() as f64;
    let (v, l) = versus(part * 100.0, cfg.flow_separation_warn * 100.0, 0);
    warn(
        part > cfg.flow_separation_warn,
        format!(
            "Nozzle flow may separate: exit pressure is below {:.1} kPa for {v}% of the burn (max {l}%)",
            cfg.ambient_pressure * cfg.sep_pressure_ratio / 1e3
        ),
        "Nozzle",
    );
    let outside: Vec<f64> = r.pressure.iter().copied().filter(|p| *p > 0.0 && !prop.covers(*p)).collect();
    if let Some(low) = outside.iter().copied().reduce(f64::min) {
        let from = prop.tabs.iter().map(|t| t.min_pressure).fold(f64::INFINITY, f64::min);
        let to = prop.tabs.iter().map(|t| t.max_pressure).fold(0.0, f64::max);
        let high = peak(&outside);
        let text = if high >= to {
            let (v, l) = versus(high / 1e6, to / 1e6, 2);
            format!("Chamber pressure reaches {v} MPa, above the propellant's characterised range (max {l})")
        } else if low <= from {
            let (v, l) = versus(low / 1e6, from / 1e6, 2);
            format!("Chamber pressure falls to {v} MPa, below the propellant's characterised range (min {l})")
        } else {
            format!("Chamber pressure of {:.2} MPa falls in a gap between the propellant's pressure ranges", high / 1e6)
        };
        warn(true, text, "Propellant");
    }
    if r.average_thrust() < cfg.burnout_thrust {
        r.alerts.push(error("The motor produced no thrust; check Kn, pressure and expansion ratio", "Motor"));
    }
    r
}
