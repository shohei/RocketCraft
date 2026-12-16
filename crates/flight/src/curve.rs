//! Motor thrust curves: the bridge between a simulated motor and a flight.
use rc_motor::{Motor, MotorResult, ATM};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThrustCurve {
    pub name: String,
    pub manufacturer: String,
    pub diameter: f64,
    pub length: f64,
    pub time: Vec<f64>,
    pub thrust: Vec<f64>,
    /// Total motor mass at each time.
    pub mass: Vec<f64>,
    /// Centre of mass from the forward end at each time.
    pub cg: Vec<f64>,
    /// 0 when unknown; then no altitude correction is applied.
    pub exit_diameter: f64,
    /// Ambient pressure the thrust was computed or measured at.
    pub reference_pressure: f64,
    /// Hardware diameter, length and nozzle came from a RocketCraft motor design.
    pub from_design: bool,
}

impl ThrustCurve {
    /// Turn a simulated burn directly into a flight motor. Mass flow, centre-of-mass
    /// travel and nozzle exit area carry over, which an `.eng` file cannot express.
    pub fn from_design(m: &Motor, r: &MotorResult) -> Result<Self, String> {
        if !r.success || r.has_errors() || r.time.len() < 3 {
            return Err("The motor simulation has errors, so it cannot fly yet".into());
        }
        let hw = &m.hardware;
        let centres: Vec<f64> = m
            .grains
            .iter()
            .scan(hw.forward_offset, |x, g| {
                let c = *x + g.length / 2.0;
                *x += g.length;
                Some(c)
            })
            .collect();
        let (mut mass, mut cg) = (Vec::new(), Vec::new());
        for step in &r.mass {
            let prop: f64 = step.iter().sum();
            let moment: f64 = step.iter().zip(&centres).map(|(m, x)| m * x).sum();
            let total = prop + hw.mass;
            mass.push(total);
            cg.push(if total > 0.0 {
                ((moment + hw.mass * hw.case_length / 2.0) / total).clamp(0.0, hw.case_length)
            } else {
                hw.case_length / 2.0
            });
        }
        let mut c = ThrustCurve {
            name: r.designation(),
            manufacturer: m.name.clone(),
            diameter: hw.case_diameter,
            length: hw.case_length,
            time: r.time.clone(),
            thrust: r.force.clone(),
            mass,
            cg,
            exit_diameter: m.nozzle.exit,
            reference_pressure: m.config.ambient_pressure,
            from_design: true,
        };
        // Full pressure exists from the first step; avoid a false ramp from zero thrust.
        c.thrust[0] = c.thrust[1];
        let end = *c.time.last().unwrap();
        if *c.thrust.last().unwrap() > 0.0 {
            c.time.push(end + 0.001);
            c.thrust.push(0.0);
            c.mass.push(hw.mass);
            c.cg.push(hw.case_length / 2.0);
        }
        Ok(c)
    }

    fn sample(&self, ch: &[f64], t: f64) -> f64 {
        let i = self.time.partition_point(|x| *x <= t);
        if i == 0 {
            return ch[0];
        }
        if i == self.time.len() {
            return ch[i - 1];
        }
        let f = (t - self.time[i - 1]) / (self.time[i] - self.time[i - 1]);
        ch[i - 1] + (ch[i] - ch[i - 1]) * f
    }
    pub fn thrust_at(&self, t: f64) -> f64 {
        if t < 0.0 || t > self.burn_time() { 0.0 } else { self.sample(&self.thrust, t) }
    }
    pub fn mass_at(&self, t: f64) -> f64 {
        self.sample(&self.mass, t)
    }
    pub fn cg_at(&self, t: f64) -> f64 {
        self.sample(&self.cg, t)
    }
    pub fn burn_time(&self) -> f64 {
        *self.time.last().unwrap()
    }
    pub fn impulse(&self) -> f64 {
        self.time.windows(2).zip(self.thrust.windows(2)).map(|(t, f)| (t[1] - t[0]) * (f[0] + f[1]) / 2.0).sum()
    }
    pub fn peak(&self) -> f64 {
        self.thrust.iter().copied().fold(0.0, f64::max)
    }
    pub fn average(&self) -> f64 {
        self.impulse() / self.burn_time()
    }
    pub fn propellant_mass(&self) -> f64 {
        self.mass[0] - self.mass[self.mass.len() - 1]
    }

    /// Mass history from impulse fraction, for formats that only give totals.
    pub(crate) fn masses_from_impulse(time: &[f64], thrust: &[f64], total: f64, prop: f64) -> Vec<f64> {
        let mut acc = vec![0.0];
        for i in 1..time.len() {
            acc.push(acc[i - 1] + (time[i] - time[i - 1]) * (thrust[i] + thrust[i - 1]) / 2.0);
        }
        let all = acc.last().copied().unwrap_or(0.0).max(1e-12);
        acc.iter().map(|a| total - prop * a / all).collect()
    }

    /// RASP `.eng`; returns every motor in the file.
    pub fn parse_eng(text: &str) -> Result<Vec<Self>, String> {
        let mut out = Vec::new();
        let mut lines = text.lines().map(str::trim).peekable();
        while let Some(line) = lines.next() {
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            let h: Vec<&str> = line.split_whitespace().collect();
            if h.len() < 6 {
                return Err(format!("Unexpected line in .eng file: {line}"));
            }
            let n = |i: usize| h[i].parse::<f64>().map_err(|_| format!("Bad number '{}' in .eng header", h[i]));
            let (d, l, prop, total) = (n(1)? / 1000.0, n(2)? / 1000.0, n(4)?, n(5)?);
            let (mut time, mut thrust) = (vec![0.0], vec![0.0]);
            while let Some(p) = lines.peek() {
                let mut v = p.split_whitespace().map(str::parse::<f64>);
                let (Some(Ok(t)), Some(Ok(f))) = (v.next(), v.next()) else { break };
                lines.next();
                if t > *time.last().unwrap() {
                    time.push(t);
                    thrust.push(f.max(0.0));
                } else if t == 0.0 {
                    thrust[0] = f.max(0.0);
                }
                if f == 0.0 && t > 0.0 {
                    break;
                }
            }
            if time.len() < 2 {
                return Err(format!("Motor {} has no thrust data", h[0]));
            }
            out.push(ThrustCurve {
                name: h[0].into(),
                manufacturer: h.get(6..).map(|m| m.join(" ")).unwrap_or_default(),
                diameter: d,
                length: l,
                mass: Self::masses_from_impulse(&time, &thrust, total, prop),
                cg: vec![l / 2.0; time.len()],
                time,
                thrust,
                exit_diameter: 0.0,
                reference_pressure: ATM,
                from_design: false,
            });
        }
        if out.is_empty() { Err("No motors found in the .eng file".into()) } else { Ok(out) }
    }

    /// RockSim `.rse`.
    pub fn parse_rse(text: &str) -> Result<Vec<Self>, String> {
        let doc = roxmltree::Document::parse(text).map_err(|e| format!("Not a readable .rse file: {e}"))?;
        let mut out = Vec::new();
        for e in doc.descendants().filter(|n| n.has_tag_name("engine")) {
            let a = |n: roxmltree::Node, k: &str| n.attribute(k).and_then(|v| v.trim().parse::<f64>().ok());
            let name = e.attribute("code").unwrap_or("motor").to_string();
            let l = a(e, "len").unwrap_or(0.0) / 1000.0;
            let (mut time, mut thrust, mut mass, mut cg) = (vec![], vec![], vec![], vec![]);
            for p in e.descendants().filter(|n| n.has_tag_name("eng-data")) {
                let t = a(p, "t").ok_or("A .rse point has no time")?;
                if time.last().is_some_and(|x| t <= *x) {
                    continue;
                }
                time.push(t);
                thrust.push(a(p, "f").unwrap_or(0.0).max(0.0));
                mass.push(a(p, "m").unwrap_or(f64::NAN) / 1000.0);
                cg.push((a(p, "cg").unwrap_or(l * 500.0) / 1000.0).clamp(0.0, l));
            }
            if time.len() < 2 {
                return Err(format!("Motor {name} has no thrust data"));
            }
            let recompute = e.attribute("auto-calc-mass") == Some("1") || mass.iter().any(|m| m.is_nan());
            if recompute {
                let (total, prop) = (a(e, "initWt").unwrap_or(0.0) / 1000.0, a(e, "propWt").unwrap_or(0.0) / 1000.0);
                mass = Self::masses_from_impulse(&time, &thrust, total, prop);
            }
            if e.attribute("auto-calc-cg") == Some("1") {
                cg = vec![l / 2.0; time.len()];
            }
            let exit = a(e, "exitDia").unwrap_or(0.0) / 1000.0;
            out.push(ThrustCurve {
                name,
                manufacturer: e.attribute("mfg").unwrap_or("").into(),
                diameter: a(e, "dia").unwrap_or(0.0) / 1000.0,
                length: l,
                time,
                thrust,
                mass,
                cg,
                exit_diameter: exit,
                reference_pressure: ATM,
                from_design: false,
            });
        }
        if out.is_empty() { Err("No motors found in the .rse file".into()) } else { Ok(out) }
    }

    /// Designation and manufacturer as written to files, where neither may be empty.
    pub fn labels(&self) -> (String, String) {
        let or = |s: &str, fallback: &str| if s.trim().is_empty() { fallback.into() } else { s.trim().to_string() };
        (or(&self.name, "Motor"), or(&self.manufacturer, "RocketCraft"))
    }

    /// RockSim `.rse` text with the full mass and centre-of-mass history.
    pub fn to_rse(&self) -> String {
        let (name, maker) = self.labels();
        let mut s = format!(
            "<engine-database>\n <engine-list>\n  <engine mfg=\"{}\" code=\"{}\" Type=\"reloadable\" dia=\"{}\" len=\"{}\" initWt=\"{}\" propWt=\"{}\" exitDia=\"{}\" delays=\"1000\" auto-calc-mass=\"0\" auto-calc-cg=\"0\">\n   <comments>Exported by RocketCraft</comments>\n   <data>\n",
            crate::ork_save::escape(&maker),
            crate::ork_save::escape(&name),
            self.diameter * 1000.0,
            self.length * 1000.0,
            self.mass[0] * 1000.0,
            self.propellant_mass() * 1000.0,
            self.exit_diameter * 1000.0,
        );
        for i in 0..self.time.len() {
            let (m, cg) = (self.mass[i] * 1000.0, self.cg[i] * 1000.0);
            s += &format!("    <eng-data t=\"{}\" f=\"{}\" m=\"{m}\" cg=\"{cg}\"/>\n", self.time[i], self.thrust[i]);
        }
        s + "   </data>\n  </engine>\n </engine-list>\n</engine-database>\n"
    }

    /// OpenRocket's fingerprint of a motor. Curves that came from an `.ork` file keep
    /// theirs as `key`; others get the one OpenRocket computes for their `.eng` file.
    pub fn digest(&self, key: &str) -> String {
        if key.len() == 32 && key.chars().all(|c| c.is_ascii_hexdigit()) {
            return key.into();
        }
        let eng = if self.from_design { Self::parse_eng(&self.to_eng()).ok() } else { None };
        let c = eng.as_ref().and_then(|v| v.first()).unwrap_or(self);
        let ends = [c.mass[0], c.mass[c.mass.len() - 1]];
        let mut data = Vec::new();
        for (kind, scale, values) in [(0, 1e3, &c.time[..]), (1, 1e4, &ends[..]), (5, 1e3, &c.thrust[..])] {
            let whole = |v: &f64| ((v + 1e-11) * scale + 1e-11).round() as i32;
            let ints = [kind, values.len() as i32].into_iter().chain(values.iter().map(whole));
            ints.for_each(|v| data.extend(v.to_be_bytes()));
        }
        format!("{:x}", md5::compute(data))
    }

    /// RASP `.eng` text, resampled so readers with a point limit accept it.
    pub fn to_eng(&self) -> String {
        let word = |s: String| s.split_whitespace().collect::<Vec<_>>().join("_");
        let (name, maker) = self.labels();
        let mut s = format!(
            "; Exported by RocketCraft\n{} {:.3} {:.3} P {:.6} {:.6} {}\n",
            word(name),
            self.diameter * 1000.0,
            self.length * 1000.0,
            self.propellant_mass(),
            self.mass[0],
            word(maker),
        );
        const POINTS: usize = 120;
        let end = self.burn_time();
        for i in 0..POINTS {
            let t = end * i as f64 / POINTS as f64;
            let first = if i == 0 { 0.001 } else { t };
            s += &format!("   {first:.4} {:.4}\n", self.thrust_at(t).max(0.01));
        }
        s + &format!("   {end:.4} 0.0\n;\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eng_round_trip() {
        let m = Motor::example();
        let c = ThrustCurve::from_design(&m, &rc_motor::simulate(&m)).unwrap();
        let b = &ThrustCurve::parse_eng(&c.to_eng()).unwrap()[0];
        assert!((b.impulse() / c.impulse() - 1.0).abs() < 0.01);
        assert!((b.propellant_mass() - c.propellant_mass()).abs() < 1e-5);
    }
}
