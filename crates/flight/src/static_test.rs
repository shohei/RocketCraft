//! Thrust recorded on a test stand, and how it compares with the simulated motor.
//!
//! The recording only contains thrust. Propellant mass, case and nozzle are those of
//! the design it belongs to, which turns it into a motor that can be flown.
use crate::curve::ThrustCurve;
use rc_motor::{Motor, MotorResult, G0};
use serde::{Deserialize, Serialize};

/// Recordings are averaged down to this many points: undo keeps copies of them.
const MAX_POINTS: usize = 2000;
/// Share of the peak thrust that marks the beginning and end of a burn (as NFPA 1125).
const BURNING: f64 = 0.05;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StaticTest {
    /// File the recording came from.
    pub source: String,
    /// As recorded: seconds, strictly increasing, and newtons.
    pub time: Vec<f64>,
    pub thrust: Vec<f64>,
    /// Part of the recording that is the burn. `start` becomes time zero.
    pub start: f64,
    pub end: f64,
    /// Reading of the unloaded stand, subtracted from every sample.
    pub zero: f64,
    /// Fly this curve instead of the simulated one.
    pub fly: bool,
}

/// Headline numbers of a thrust curve, by one definition for theory and measurement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    pub impulse: f64,
    /// Time from 5 % of the peak thrust to 5 % of the peak thrust.
    pub burn_time: f64,
    /// Mean thrust over the burn time.
    pub average: f64,
    pub peak: f64,
    pub peak_time: f64,
    pub isp: f64,
}

/// Integral of a sampled curve between two times.
fn integral(time: &[f64], y: &[f64], from: f64, to: f64) -> f64 {
    let mut sum = 0.0;
    for i in 1..time.len() {
        let (t0, t1) = (time[i - 1], time[i]);
        let (a, b) = (t0.max(from), t1.min(to));
        if b > a {
            let at = |t: f64| y[i - 1] + (y[i] - y[i - 1]) * (t - t0) / (t1 - t0);
            sum += (b - a) * (at(a) + at(b)) / 2.0;
        }
    }
    sum
}

impl Figures {
    /// `propellant` is the mass loaded, which both curves must share for a fair comparison.
    pub fn of(c: &ThrustCurve, propellant: f64) -> Figures {
        let (t, f) = (&c.time, &c.thrust);
        let top = (0..f.len()).max_by(|a, b| f[*a].total_cmp(&f[*b])).unwrap_or(0);
        let limit = BURNING * f[top];
        let on = f.iter().position(|v| *v >= limit).unwrap_or(0);
        let off = f.iter().rposition(|v| *v >= limit).unwrap_or(0);
        let cross = |a: usize, b: usize| t[a] + (t[b] - t[a]) * (limit - f[a]) / (f[b] - f[a]);
        let from = if on > 0 { cross(on - 1, on) } else { t[0] };
        let to = if off + 1 < t.len() { cross(off, off + 1) } else { t[off] };
        let burn_time = to - from;
        Figures {
            impulse: c.impulse(),
            burn_time,
            average: if burn_time > 0.0 { integral(t, f, from, to) / burn_time } else { 0.0 },
            peak: f[top],
            peak_time: t[top],
            isp: if propellant > 0.0 { c.impulse() / (propellant * G0) } else { 0.0 },
        }
    }
}

fn cells(line: &str, separator: Option<char>) -> Vec<String> {
    let clean = |s: &str| s.trim().trim_matches('"').trim().to_string();
    match separator {
        Some(c) => line.split(c).map(clean).collect(),
        None => line.split_whitespace().map(clean).collect(),
    }
}

/// The unit in a heading such as `Thrust (kgf)` or `time_ms`.
fn unit(heading: &str) -> Option<String> {
    let h = heading.to_lowercase();
    let h = h.replace('（', "(").replace('）', ")").replace('[', "(").replace(']', ")");
    if let Some((_, rest)) = h.split_once('(') {
        return Some(rest.split(')').next().unwrap_or("").trim().into());
    }
    let last = h.rsplit([' ', '_']).next()?.to_string();
    ["s", "ms", "us", "n", "kn", "kg", "kgf", "g", "gf", "lb", "lbf", "lbs"].contains(&last.as_str()).then_some(last)
}

impl StaticTest {
    /// Read a table of time and thrust. Columns and units come from the headings;
    /// without headings the first two columns are seconds and newtons.
    pub fn parse(text: &str, source: &str) -> Result<StaticTest, String> {
        let text = text.trim_start_matches('\u{feff}');
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let separator = [';', '\t', ','].into_iter().find(|c| lines.iter().filter(|l| l.contains(*c)).count() * 2 > lines.len());
        let number = |s: &String| {
            let s = if separator == Some(',') { s.clone() } else { s.replace(',', ".") };
            s.parse::<f64>().ok().filter(|v| v.is_finite())
        };
        let rows: Vec<Vec<String>> = lines.iter().map(|l| cells(l, separator)).collect();
        let first = rows
            .iter()
            .position(|r| r.iter().filter(|c| number(c).is_some()).count() >= 2)
            .ok_or("The file has no columns of numbers for time and thrust")?;
        let heads: &[String] = if first > 0 { &rows[first - 1] } else { &[] };
        let find = |words: &[&str], exact: &[&str]| {
            heads.iter().position(|h| {
                let h = h.to_lowercase();
                let bare = h.split(['(', '[', '（']).next().unwrap_or("").trim().to_string();
                words.iter().any(|w| h.contains(w)) || exact.contains(&bare.as_str())
            })
        };
        let numeric = |i: &usize| number(&rows[first][*i]).is_some();
        let all = || (0..rows[first].len()).filter(numeric);
        let force = find(&["thrust", "force", "load", "推力", "荷重"], &["f", "n", "newton"]);
        let time = find(&["time", "時間", "時刻", "経過"], &["t", "s", "sec", "seconds", "ms"]);
        let time = time.or_else(|| all().find(|i| Some(*i) != force)).ok_or("The file has no time column")?;
        let force = force.or_else(|| all().find(|i| *i != time)).ok_or("The file has no thrust column")?;

        let scale = |i: usize, known: &[(&str, f64)]| match heads.get(i).and_then(|h| unit(h)) {
            None => Ok(1.0),
            Some(u) => known.iter().find(|k| k.0 == u).map(|k| k.1).ok_or(format!("The unit '{u}' of '{}' is unknown", heads[i])),
        };
        let per_second = scale(time, &[
            ("s", 1.0), ("sec", 1.0), ("second", 1.0), ("seconds", 1.0), ("秒", 1.0), ("ms", 1e-3), ("msec", 1e-3), ("us", 1e-6), ("µs", 1e-6), ("μs", 1e-6),
        ])?;
        let newtons = scale(force, &[
            ("n", 1.0), ("newton", 1.0), ("newtons", 1.0), ("kn", 1e3), ("kgf", G0), ("kg", G0), ("gf", G0 / 1e3), ("g", G0 / 1e3),
            ("lbf", 4.4482216153), ("lb", 4.4482216153), ("lbs", 4.4482216153),
        ])?;
        let mut points: Vec<[f64; 2]> = rows[first..]
            .iter()
            .filter_map(|r| Some([number(r.get(time)?)? * per_second, number(r.get(force)?)? * newtons]))
            .collect();
        points.sort_by(|a, b| a[0].total_cmp(&b[0]));

        // Loggers often repeat a time stamp; keep the mean of such samples.
        let span = points.last().map_or(0.0, |p| p[0]) - points.first().map_or(0.0, |p| p[0]);
        let cell = span / MAX_POINTS as f64;
        let same = |a: &[f64; 2], b: &[f64; 2]| {
            a[0] == b[0] || points.len() > MAX_POINTS && ((a[0] - points[0][0]) / cell).floor() == ((b[0] - points[0][0]) / cell).floor()
        };
        let (mut t, mut f) = (Vec::new(), Vec::new());
        for group in points.chunk_by(same) {
            let n = group.len() as f64;
            t.push(group.iter().map(|p| p[0]).sum::<f64>() / n);
            f.push(group.iter().map(|p| p[1]).sum::<f64>() / n);
        }
        if t.len() < 5 {
            return Err("The recording has fewer than five samples".into());
        }
        let mut test = StaticTest { source: source.into(), start: 0.0, end: 0.0, zero: 0.0, fly: false, time: t, thrust: f };
        test.find_burn()?;
        Ok(test)
    }

    /// Set the window to the stretch around the peak that stays above 1 % of it.
    pub fn find_burn(&mut self) -> Result<(), String> {
        let f: Vec<f64> = self.thrust.iter().map(|v| v - self.zero).collect();
        let top = (0..f.len()).max_by(|a, b| f[*a].total_cmp(&f[*b])).ok_or("The recording is empty")?;
        if f[top] <= 0.0 {
            return Err("The recording shows no thrust. Is its sign reversed?".into());
        }
        let quiet = |i: &usize| f[*i] < 0.01 * f[top];
        self.start = self.time[(0..top).rev().find(quiet).unwrap_or(0)];
        self.end = self.time[(top..f.len()).find(quiet).unwrap_or(f.len() - 1)];
        Ok(())
    }

    /// The whole recording on the time axis of the burn.
    pub fn trace(&self) -> Vec<[f64; 2]> {
        self.time.iter().zip(&self.thrust).map(|(t, f)| [t - self.start, f - self.zero]).collect()
    }

    /// The recorded burn as a motor with the mass and size of the design.
    pub fn curve(&self, m: &Motor, r: &MotorResult) -> Result<ThrustCurve, String> {
        let grains = r.mass.first().filter(|g| g.iter().sum::<f64>() > 0.0);
        let grains = grains.ok_or("The motor needs grains and a propellant: their mass is not in the recording")?;
        if self.end <= self.start {
            return Err("The end of the burn must come after its start".into());
        }
        let at = |t: f64| {
            let i = self.time.partition_point(|x| *x <= t).clamp(1, self.time.len() - 1);
            let k = ((t - self.time[i - 1]) / (self.time[i] - self.time[i - 1])).clamp(0.0, 1.0);
            self.thrust[i - 1] + (self.thrust[i] - self.thrust[i - 1]) * k
        };
        let (start, end) = (self.start.max(self.time[0]), self.end.min(self.time[self.time.len() - 1]));
        let inside = self.time.iter().copied().filter(|t| *t > start && *t < end);
        let samples: Vec<f64> = std::iter::once(start).chain(inside).chain([end]).collect();
        let mut time: Vec<f64> = samples.iter().map(|t| t - start).collect();
        let mut thrust: Vec<f64> = samples.iter().map(|t| (at(*t) - self.zero).max(0.0)).collect();
        if samples.len() < 3 || end <= start || thrust.iter().all(|f| *f <= 0.0) {
            return Err("The selected part of the recording shows no burn".into());
        }
        if *thrust.last().unwrap() > 0.0 {
            time.push(time.last().unwrap() + 0.001);
            thrust.push(0.0);
        }

        // Propellant leaves in proportion to the impulse delivered, evenly from every grain.
        let hw = &m.hardware;
        let prop: f64 = grains.iter().sum();
        let mut x = hw.forward_offset;
        let mut moment = 0.0;
        for (g, kg) in m.grains.iter().zip(grains) {
            moment += kg * (x + g.length / 2.0);
            x += g.length;
        }
        let mass = ThrustCurve::masses_from_impulse(&time, &thrust, prop + hw.mass, prop);
        let cg = mass.iter().map(|total| {
            let left = (total - hw.mass) / prop;
            let sum = moment * left + hw.mass * hw.case_length / 2.0;
            if *total > 1e-9 { (sum / total).clamp(0.0, hw.case_length) } else { hw.case_length / 2.0 }
        });
        let mut c = ThrustCurve {
            name: String::new(),
            manufacturer: m.name.clone(),
            diameter: hw.case_diameter,
            length: hw.case_length,
            cg: cg.collect(),
            time,
            thrust,
            mass,
            exit_diameter: m.nozzle.exit,
            reference_pressure: m.config.ambient_pressure,
            from_design: true,
        };
        let f = Figures::of(&c, prop);
        c.name = rc_motor::designation(f.impulse, f.average);
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_headings_units_and_separators() {
        let want = StaticTest::parse("Time(s),Thrust(N)\n0,0\n1,9.80665\n2,19.6133\n3,9.80665\n4,0\n", "a").unwrap();
        for text in [
            "0 0\n1 9.80665\n2 19.6133\n3 9.80665\n4 0\n",
            "\u{feff}test 3\nno,Load [kgf],Time (ms)\n1,0,0\n2,1,1000\n3,2,2000\n4,1,3000\n5,0,4000\n",
            "t;F\r\n0;0\r\n1;9,80665\r\n2;19,6133\r\n3;9,80665\r\n4;0\r\n",
            // Repeated and unordered time stamps.
            "time_s,thrust_n\n2,19.6133\n0,0\n1,9\n1,10.6133\n3,9.80665\n4,0\n",
        ] {
            let got = StaticTest::parse(text, "a").unwrap();
            assert_eq!(got.time, want.time, "{text}");
            assert!(got.thrust.iter().zip(&want.thrust).all(|(a, b)| (a - b).abs() < 1e-9), "{text}: {:?}", got.thrust);
        }
        assert!(StaticTest::parse("Time(s),Signal(V)\n0,0\n1,1\n2,2\n3,1\n4,0", "a").unwrap_err().contains("'v'"));
        assert!(StaticTest::parse("hello", "a").is_err());
        assert!(StaticTest::parse("0,-1\n1,-5\n2,-6\n3,-2\n4,-1", "a").unwrap_err().contains("sign"));
    }

    #[test]
    fn a_recording_of_the_theory_reproduces_it() {
        let m = Motor::example();
        let r = rc_motor::simulate(&m);
        let theory = ThrustCurve::from_design(&m, &r).unwrap();
        // Recorded with a delay, an offset and more samples than are kept.
        let mut text = String::from("Time(s),Thrust(N)\n");
        for i in 0..30_000 {
            let t = i as f64 * 2e-4;
            text += &format!("{t:.4},{:.4}\n", 12.0 + theory.thrust_at(t - 1.5));
        }
        let mut test = StaticTest::parse(&text, "a").unwrap();
        assert!(test.time.len() <= MAX_POINTS + 1);
        test.zero = 12.0;
        test.find_burn().unwrap();
        assert!((test.start - 1.5).abs() < 0.01, "{}", test.start);
        let c = test.curve(&m, &r).unwrap();
        let (a, b) = (Figures::of(&theory, r.propellant_mass()), Figures::of(&c, r.propellant_mass()));
        for (x, y) in [(a.impulse, b.impulse), (a.burn_time, b.burn_time), (a.average, b.average), (a.peak, b.peak), (a.isp, b.isp)] {
            assert!((x / y - 1.0).abs() < 0.01, "{a:?} {b:?}");
        }
        assert!((c.mass[0] - theory.mass[0]).abs() < 1e-9 && (c.mass.last().unwrap() - m.hardware.mass).abs() < 1e-9);
        assert!((c.cg[0] - theory.cg[0]).abs() < 1e-9);
    }
}
