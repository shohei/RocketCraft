//! Six-degree-of-freedom flight with motors, staging and recovery events.
use crate::aero::{Aero, Flow, Forces};
use crate::atmosphere::{gravity, Atmosphere, Rng, Wind};
use crate::layout::Layout;
use crate::mass::{self, Body};
use crate::math::{Quat, V3};
use crate::model::*;
use crate::ThrustCurve;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conditions {
    pub rod_length: f64,
    /// Tilt from vertical and compass direction, degrees.
    pub rod_angle: f64,
    pub rod_direction: f64,
    pub into_wind: bool,
    pub wind_speed: f64,
    pub wind_deviation: f64,
    pub wind_direction: f64,
    pub altitude: f64,
    pub latitude: f64,
    /// `None` uses the standard atmosphere at the site altitude.
    pub temperature: Option<f64>,
    pub pressure: Option<f64>,
    pub time_step: f64,
    pub max_time: f64,
    pub seed: u64,
    pub coriolis: bool,
}

impl Default for Conditions {
    fn default() -> Self {
        Conditions {
            rod_length: 1.5,
            rod_angle: 0.0,
            rod_direction: 90.0,
            into_wind: true,
            wind_speed: 2.0,
            wind_deviation: 0.2,
            wind_direction: 90.0,
            altitude: 0.0,
            latitude: 35.0,
            temperature: None,
            pressure: None,
            time_step: 0.02,
            max_time: 1200.0,
            seed: 1,
            coriolis: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Launch,
    Ignition,
    Liftoff,
    RodClear,
    Burnout,
    Ejection,
    Separation,
    Apogee,
    Deploy,
    Tumble,
    GroundHit,
}

impl EventKind {
    pub fn name(self) -> &'static str {
        match self {
            EventKind::Launch => "Launch",
            EventKind::Ignition => "Ignition",
            EventKind::Liftoff => "Lift-off",
            EventKind::RodClear => "Rod cleared",
            EventKind::Burnout => "Burnout",
            EventKind::Ejection => "Ejection",
            EventKind::Separation => "Separation",
            EventKind::Apogee => "Apogee",
            EventKind::Deploy => "Deployment",
            EventKind::Tumble => "Tumbling",
            EventKind::GroundHit => "Landing",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub time: f64,
    pub kind: EventKind,
    pub detail: String,
}

/// One recorded instant. `NaN` is never stored: undefined values are 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub time: f64,
    pub altitude: f64,
    pub east: f64,
    pub north: f64,
    pub velocity: f64,
    pub vertical_velocity: f64,
    pub acceleration: f64,
    pub vertical_acceleration: f64,
    pub mach: f64,
    pub aoa: f64,
    pub roll_rate: f64,
    pub pitch: f64,
    pub thrust: f64,
    pub drag: f64,
    pub cd: f64,
    pub mass: f64,
    pub cg: f64,
    pub cp: f64,
    /// Calibers between CG and CP.
    pub stability: f64,
    pub dynamic_pressure: f64,
    pub wind: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub apogee: f64,
    pub time_to_apogee: f64,
    pub max_velocity: f64,
    pub max_mach: f64,
    pub max_acceleration: f64,
    pub max_dynamic_pressure: f64,
    pub rod_velocity: f64,
    pub rod_stability: f64,
    pub min_stability: f64,
    pub deployment_velocity: f64,
    pub landing_velocity: f64,
    pub flight_time: f64,
    pub drift: f64,
    pub optimum_delay: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlightResult {
    /// The sustainer first, then separated stages.
    pub branches: Vec<Branch>,
    pub summary: Summary,
    pub warnings: Vec<String>,
}

impl FlightResult {
    pub fn csv(&self) -> String {
        let mut s = String::from("branch,time_s,altitude_m,east_m,north_m,velocity_m_s,vertical_velocity_m_s,acceleration_m_s2,mach,aoa_deg,thrust_N,drag_N,cd,mass_kg,cg_m,cp_m,stability_cal,dynamic_pressure_Pa\n");
        for b in &self.branches {
            let name = b.name.replace([',', '\n', '"'], " ");
            for p in &b.samples {
                s += &format!(
                    "{name},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.5},{:.4},{:.4},{:.4},{:.5},{:.6},{:.5},{:.5},{:.4},{:.3}\n",
                    p.time, p.altitude, p.east, p.north, p.velocity, p.vertical_velocity, p.acceleration, p.mach,
                    p.aoa.to_degrees(), p.thrust, p.drag, p.cd, p.mass, p.cg, p.cp, p.stability, p.dynamic_pressure
                );
            }
        }
        s
    }
}

struct Engine<'a> {
    part: usize,
    stage: usize,
    overhang: f64,
    curve: &'a ThrustCurve,
    setup: &'a MountedMotor,
}

struct World<'a> {
    layout: &'a Layout<'a>,
    config: &'a str,
    cond: &'a Conditions,
    air: Atmosphere,
    wind: Wind,
    engines: Vec<Engine<'a>>,
    rod: V3,
    /// Ignore recovery until apogee, to find the best ejection delay.
    coast_only: bool,
}

/// Stage-set dependent quantities, rebuilt on separation.
struct Vehicle {
    active: Vec<bool>,
    aero: Aero,
    dry: Body,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Trigger {
    Launch,
    Ignition(usize),
    Burnout(usize),
    Ejection(usize),
    Separation(usize),
    Apogee,
    Altitude(f64, f64),
    Deploy(usize),
}

#[derive(Clone, Copy)]
struct State {
    pos: V3,
    vel: V3,
    att: Quat,
    spin: V3,
}

#[derive(Clone)]
struct Run {
    t: f64,
    s: State,
    ignited: Vec<Option<f64>>,
    queue: Vec<(f64, Trigger)>,
    deployed: Vec<usize>,
    separated: Vec<usize>,
    liftoff: bool,
    rod_clear: bool,
    apogee: bool,
    tumbling: bool,
    tumble_filter: f64,
    peak: (f64, f64),
    active: Vec<bool>,
    out: Branch,
}

#[derive(Default)]
struct Rates {
    acc: V3,
    ang: V3,
    sample: Sample,
}

impl World<'_> {
    fn vehicle(&self, active: &[bool]) -> Vehicle {
        Vehicle {
            active: active.to_vec(),
            aero: Aero::new(self.layout, active),
            dry: mass::structure(self.layout, active),
        }
    }

    fn propulsion(&self, v: &Vehicle, r: &Run, t: f64, ambient: f64) -> (Body, f64, f64) {
        let (mut body, mut thrust, mut exit) = (v.dry, 0.0, 0.0);
        for (i, e) in self.engines.iter().enumerate().filter(|(_, e)| v.active[e.stage]) {
            let since = r.ignited[i].map_or(-1.0, |t0| t - t0);
            let p = &self.layout.parts[e.part];
            body = body.plus(mass::motor(p, e.overhang, e.curve, since.max(0.0)));
            let n = p.copies.len() as f64;
            let f = e.curve.thrust_at(since);
            if f > 0.0 {
                let area = PI * e.curve.exit_diameter.powi(2) / 4.0;
                // A nozzle pushes harder as the outside pressure drops.
                thrust += n * (f + area * (e.curve.reference_pressure - ambient)).max(0.0);
                exit += n * area;
            }
        }
        (body, thrust, exit)
    }

    fn rates(&self, v: &Vehicle, r: &Run, s: &State, t: f64, noise: (f64, f64)) -> Rates {
        let height = s.pos.2 + self.cond.altitude;
        let air = self.air.at(height);
        let (body, thrust, exit) = self.propulsion(v, r, t, air.pressure);
        let wind = self.wind.at(t);
        let relative = s.vel + wind;
        let g = gravity(self.cond.latitude, height);
        let mut sample = Sample {
            thrust,
            mass: body.m,
            cg: body.x,
            wind: wind.len(),
            ..Sample::default()
        };

        let speed = relative.len();
        let flow_body = s.att.unrotate(relative);
        let lateral = flow_body.0.hypot(flow_body.1);
        let (sin, cos) = if lateral > 1e-4 { (flow_body.1 / lateral, flow_body.0 / lateral) } else { (0.0, 1.0) };
        let aoa = if speed > 0.01 { lateral.atan2(flow_body.2) } else { 0.0 };
        let spin = s.att.unrotate(s.spin);
        let flow = Flow {
            air,
            speed,
            aoa,
            theta: sin.atan2(cos),
            roll_rate: spin.2,
            pitch_rate: spin.1,
            yaw_rate: spin.0,
        };
        let q = 0.5 * air.density() * speed * speed;
        sample.mach = flow.mach();
        sample.dynamic_pressure = q;

        let mut acc;
        let mut ang = V3::default();
        let chute: f64 = r
            .deployed
            .iter()
            .filter(|&&i| v.active[self.layout.parts[i].stage])
            .map(|&i| {
                let p = &self.layout.parts[i];
                match &p.part.kind {
                    Kind::Recovery { device, .. } => {
                        device.drag_coefficient(p.part.density) * device.area() * p.copies.len() as f64
                    }
                    _ => 0.0,
                }
            })
            .sum();
        if chute > 0.0 || r.tumbling {
            let area = if chute > 0.0 { chute } else { v.aero.tumble_area() };
            let drag = q * area;
            sample.drag = drag;
            sample.cd = area / v.aero.ref_area;
            acc = if speed > 1e-9 { relative * (-drag / (speed * body.m)) } else { V3::default() };
            acc.2 -= g;
        } else {
            let mut f: Forces = v.aero.forces(&flow, body.x, exit);
            f.cm += noise.0;
            let qa = q * v.aero.ref_area;
            sample.aoa = aoa;
            sample.drag = f.cd_axial * qa;
            sample.cd = f.cd;
            sample.cp = f.cp;
            sample.stability = if f.cp > 0.0 { (f.cp - body.x) / v.aero.ref_len } else { 0.0 };
            let push = V3(-f.cn * qa, 0.0, thrust - sample.drag) * (1.0 / body.m);
            acc = s.att.rotate(push.rot_z(sin, cos));
            acc.2 -= g;
            if !r.liftoff {
                if acc.2 < 0.0 {
                    acc = V3::default();
                }
            }
            if !r.rod_clear {
                acc = self.rod * acc.dot(self.rod);
            } else {
                // Moments about the centre of gravity in the wind-aligned body frame.
                let arm = v.aero.ref_len;
                let mut pitch = f.cm - f.cn * body.x / arm;
                let mut yaw = noise.1;
                let rate = spin.0.hypot(spin.1);
                if rate > 1e-9 && speed > 1e-6 {
                    let damp = (f.damping * (rate / speed).powi(2)).min(pitch.abs());
                    let along = cos * spin.1 - sin * spin.0;
                    let across = -(cos * spin.0 + sin * spin.1);
                    pitch -= damp * along / rate;
                    yaw -= damp * across / rate;
                }
                let torque = V3(-yaw, pitch, f.croll) * (qa * arm);
                let mut a = V3(torque.0 / body.pitch, torque.1 / body.pitch, torque.2 / body.roll.max(1e-12)).rot_z(sin, cos);
                let jet = self.jet_damping(v, r, t, body.x) / body.pitch;
                a = a - V3(spin.0, spin.1, 0.0) * jet;
                ang = s.att.rotate(a);
            }
        }
        if self.cond.coriolis && r.rod_clear {
            let (sl, cl) = self.cond.latitude.to_radians().sin_cos();
            acc = acc - V3(0.0, cl, sl).cross(s.vel) * (2.0 * 7.292115e-5);
        }
        sample.acceleration = acc.len();
        sample.vertical_acceleration = acc.2;
        Rates { acc, ang, sample }
    }

    /// Exhaust carries angular momentum away as the rocket swings.
    fn jet_damping(&self, v: &Vehicle, r: &Run, t: f64, cg: f64) -> f64 {
        self.engines
            .iter()
            .enumerate()
            .filter(|(_, e)| v.active[e.stage])
            .filter_map(|(i, e)| {
                let since = t - r.ignited[i]?;
                if since < 0.0 || since > e.curve.burn_time() {
                    return None;
                }
                let p = &self.layout.parts[e.part];
                let h = 0.01;
                let flow = (e.curve.mass_at((since - h).max(0.0)) - e.curve.mass_at(since + h)) / (2.0 * h);
                Some(p.copies.len() as f64 * flow.max(0.0) * (p.end() + e.overhang - cg).powi(2))
            })
            .sum()
    }

    fn separation(&self, stage: usize) -> Separation {
        match &self.layout.rocket.stages[stage].kind {
            Kind::Stage { separation, per_config } => *per_config.get(self.config).unwrap_or(separation),
            _ => Separation::default(),
        }
    }

    /// Queue everything that `trig` sets off.
    fn react(&self, r: &mut Run, trig: Trigger) {
        let bottom = r.active.iter().rposition(|a| *a).unwrap_or(0);
        let at_stage = |i: usize| self.engines[i].stage;
        for (i, e) in self.engines.iter().enumerate() {
            let queued = r.queue.iter().any(|q| q.1 == Trigger::Ignition(i));
            if !r.active[e.stage] || r.ignited[i].is_some() || queued {
                continue;
            }
            let launch = trig == Trigger::Launch;
            let ejected = matches!(trig, Trigger::Ejection(j) if at_stage(j) == e.stage + 1);
            let burned = matches!(trig, Trigger::Burnout(j) if at_stage(j) == e.stage + 1);
            let fire = match e.setup.ignition {
                Ignition::Automatic => if e.stage == bottom || !self.was_below(e.stage) { launch } else { ejected },
                Ignition::Launch => launch,
                Ignition::Ejection => ejected,
                Ignition::Burnout => burned,
                Ignition::Never => false,
            };
            if fire {
                r.queue.push((r.t + e.setup.ignition_delay, Trigger::Ignition(i)));
            }
        }
        for stage in 1..r.active.len() {
            if !r.active[stage] || !r.active[stage - 1] || r.separated.contains(&stage) {
                continue;
            }
            let sep = self.separation(stage);
            let hit = match (sep.event, trig) {
                (SeparationEvent::Launch, Trigger::Launch) | (SeparationEvent::Apogee, Trigger::Apogee) => true,
                (SeparationEvent::Ignition, Trigger::Ignition(i))
                | (SeparationEvent::Burnout, Trigger::Burnout(i))
                | (SeparationEvent::Ejection, Trigger::Ejection(i)) => at_stage(i) == stage,
                (SeparationEvent::UpperIgnition, Trigger::Ignition(i)) => at_stage(i) + 1 == stage,
                (SeparationEvent::AltitudeAscending, Trigger::Altitude(a, b)) => a <= sep.altitude && b >= sep.altitude,
                (SeparationEvent::AltitudeDescending, Trigger::Altitude(a, b)) => a >= sep.altitude && b <= sep.altitude,
                _ => false,
            };
            if hit {
                r.separated.push(stage);
                r.queue.push((r.t + sep.delay, Trigger::Separation(stage)));
            }
        }
        for (i, p) in self.layout.parts.iter().enumerate() {
            let Kind::Recovery { device, .. } = &p.part.kind else { continue };
            let queued = r.queue.iter().any(|q| q.1 == Trigger::Deploy(i));
            if !r.active[p.stage] || r.deployed.contains(&i) || queued || (self.coast_only && !r.apogee) {
                continue;
            }
            let d = device.deployment(self.config);
            let hit = match (d.event, trig) {
                (DeployEvent::Launch, Trigger::Launch) | (DeployEvent::Apogee, Trigger::Apogee) => true,
                (DeployEvent::Ejection, Trigger::Ejection(j)) => at_stage(j) == p.stage,
                (DeployEvent::Altitude, Trigger::Altitude(a, b)) => a > d.altitude && b <= d.altitude,
                (DeployEvent::LowerStageSeparation, Trigger::Separation(s)) => s == p.stage + 1,
                _ => false,
            };
            if hit {
                r.queue.push((r.t + d.delay.max(0.001), Trigger::Deploy(i)));
            }
        }
    }

    fn was_below(&self, stage: usize) -> bool {
        let active = self.layout.rocket.active_stages(self.config);
        active.iter().skip(stage + 1).any(|a| *a)
    }

    fn fly(&self, mut r: Run, warnings: &mut Vec<String>, spawned: &mut Vec<Run>) -> Branch {
        let mut v = self.vehicle(&r.active);
        let mut rng = Rng::new(self.cond.seed ^ 0x23E3_A01F);
        let mut last_dt = self.cond.time_step;
        let log = |r: &mut Run, kind, detail: &str| {
            r.out.events.push(Event { time: r.t, kind, detail: detail.into() })
        };
        let mut warn = |t: String| {
            if !warnings.contains(&t) {
                warnings.push(t);
            }
        };
        const MAX_SAMPLES: usize = 400_000;
        loop {
            // Fire everything that is due, in time order.
            while let Some(k) = (0..r.queue.len())
                .filter(|&k| r.queue[k].0 <= r.t + 1e-9)
                .min_by(|&a, &b| r.queue[a].0.total_cmp(&r.queue[b].0))
            {
                let (_, trig) = r.queue.remove(k);
                match trig {
                    Trigger::Launch => log(&mut r, EventKind::Launch, ""),
                    Trigger::Ignition(i) => {
                        let e = &self.engines[i];
                        if !r.active[e.stage] {
                            continue;
                        }
                        r.ignited[i] = Some(r.t);
                        log(&mut r, EventKind::Ignition, &e.curve.name);
                        r.queue.push((r.t + e.curve.burn_time(), Trigger::Burnout(i)));
                    }
                    Trigger::Burnout(i) => {
                        let e = &self.engines[i];
                        if !r.active[e.stage] {
                            continue;
                        }
                        log(&mut r, EventKind::Burnout, &e.curve.name);
                        if !r.liftoff {
                            warn("The motor burned out before the rocket left the pad: thrust is too low".into());
                            return r.out;
                        }
                        if let Some(d) = e.setup.delay {
                            r.queue.push((r.t + d, Trigger::Ejection(i)));
                        }
                    }
                    Trigger::Ejection(i) => {
                        if !r.active[self.engines[i].stage] {
                            continue;
                        }
                        log(&mut r, EventKind::Ejection, &self.engines[i].curve.name);
                    }
                    Trigger::Separation(stage) => {
                        let name = self.layout.rocket.stages[stage].name.clone();
                        log(&mut r, EventKind::Separation, &name);
                        if !r.rod_clear {
                            warn(format!("{name} separates before the launch rod is cleared"));
                        }
                        let mut lower = r.clone();
                        lower.out = Branch { name: name.clone(), samples: vec![], events: vec![] };
                        log(&mut lower, EventKind::Separation, &name);
                        for i in 0..r.active.len() {
                            if i < stage { lower.active[i] = false } else { r.active[i] = false }
                        }
                        self.react(&mut lower, trig);
                        spawned.push(lower);
                        v = self.vehicle(&r.active);
                    }
                    Trigger::Apogee => log(&mut r, EventKind::Apogee, ""),
                    Trigger::Altitude(..) => {}
                    Trigger::Deploy(i) => {
                        let p = &self.layout.parts[i];
                        if !r.active[p.stage] {
                            continue;
                        }
                        let speed = (r.s.vel + self.wind.at(r.t)).len();
                        if !r.rod_clear {
                            warn(format!("{} deploys before the launch rod is cleared", p.part.name));
                        }
                        if speed > 20.0 && r.deployed.is_empty() {
                            warn(format!("{} deploys at high speed ({speed:.0} m/s)", p.part.name));
                        }
                        r.deployed.push(i);
                        log(&mut r, EventKind::Deploy, &p.part.name);
                    }
                }
                self.react(&mut r, trig);
            }

            let noise = (0.001 * (rng.uniform() - 0.5), 0.001 * (rng.uniform() - 0.5));
            let k1 = self.rates(&v, &r, &r.s, r.t, noise);
            if v.active.iter().all(|a| !a) || k1.sample.mass <= 0.0 {
                warn("The active stages have no mass, so they cannot be flown".into());
                return r.out;
            }
            let mut p = k1.sample;
            p.time = r.t;
            p.altitude = r.s.pos.2;
            p.east = r.s.pos.0;
            p.north = r.s.pos.1;
            p.velocity = r.s.vel.len();
            p.vertical_velocity = r.s.vel.2;
            let spin = r.s.att.unrotate(r.s.spin);
            p.roll_rate = spin.2;
            p.pitch = r.s.att.rotate(V3(0.0, 0.0, 1.0)).2.clamp(-1.0, 1.0).asin();
            r.out.samples.push(p);

            let descending = !r.deployed.is_empty() || r.tumbling;
            // Step size: fine on the rod, limited by rotation, and stable under drag.
            let mut dt = self.cond.time_step.clamp(1e-4, 0.1);
            if !r.rod_clear {
                dt = dt.min(self.cond.time_step / 5.0).min(self.cond.rod_length.max(0.05) / (10.0 * p.velocity.max(0.1)));
            }
            if descending {
                let air_speed = (r.s.vel + self.wind.at(r.t)).len().max(0.1);
                dt = (0.2 * air_speed / (p.drag / p.mass).max(0.2)).clamp(5e-4, 0.05);
            } else if r.rod_clear {
                let a = r.s.att.unrotate(k1.ang);
                dt = dt
                    .min(3f64.to_radians() / spin.0.hypot(spin.1).max(1e-9))
                    .min(56.64f64.to_radians() / spin.2.abs().max(1e-9))
                    .min(2f64.to_radians() / a.2.abs().max(1e-9))
                    .min(4f64.to_radians() / a.0.abs().max(a.1.abs()).max(1e-9))
                    .max(self.cond.time_step / 20.0);
            }
            dt = dt.min(1.5 * last_dt);
            last_dt = dt.max(1e-4);
            if let Some(next) = r.queue.iter().map(|q| q.0).min_by(f64::total_cmp) {
                dt = dt.min((next - r.t).max(1e-6));
            }

            let advance = |k: &Rates, vel: V3, spin: V3, h: f64| State {
                pos: r.s.pos + vel * h,
                vel: r.s.vel + k.acc * h,
                att: r.s.att.then(Quat::rotation(spin * h)).normalized(),
                spin: r.s.spin + k.ang * h,
            };
            let s2 = advance(&k1, r.s.vel, r.s.spin, dt / 2.0);
            let k2 = self.rates(&v, &r, &s2, r.t + dt / 2.0, noise);
            let s3 = advance(&k2, s2.vel, s2.spin, dt / 2.0);
            let k3 = self.rates(&v, &r, &s3, r.t + dt / 2.0, noise);
            let s4 = advance(&k3, s3.vel, s3.spin, dt);
            let k4 = self.rates(&v, &r, &s4, r.t + dt, noise);
            let mix = |a: V3, b: V3, c: V3, d: V3| (a + b * 2.0 + c * 2.0 + d) * (dt / 6.0);
            let before = r.s;
            r.s = State {
                pos: before.pos + mix(before.vel, s2.vel, s3.vel, s4.vel),
                vel: before.vel + mix(k1.acc, k2.acc, k3.acc, k4.acc),
                att: before.att.then(Quat::rotation(mix(before.spin, s2.spin, s3.spin, s4.spin))).normalized(),
                spin: if descending { V3::default() } else { before.spin + mix(k1.ang, k2.ang, k3.ang, k4.ang) },
            };
            r.t += dt;
            let z = r.s.pos.2;
            if !(z.is_finite() && r.s.vel.len() < 1e5) {
                warn("The simulation became unstable; try a smaller time step".into());
                return r.out;
            }

            if !r.liftoff && z > 0.02 {
                r.liftoff = true;
                log(&mut r, EventKind::Liftoff, "");
            }
            if r.liftoff && !r.rod_clear && r.s.pos.len() > self.cond.rod_length {
                r.rod_clear = true;
                log(&mut r, EventKind::RodClear, "");
            }
            if z > r.peak.0 {
                r.peak = (z, r.t);
            }
            if r.liftoff && !r.apogee && z < r.peak.0 - 0.01 {
                r.apogee = true;
                r.queue.push((r.t, Trigger::Apogee));
                if self.coast_only {
                    return r.out;
                }
            }
            self.react(&mut r, Trigger::Altitude(before.pos.2, z));

            if r.rod_clear && !descending && p.dynamic_pressure > 1.0 {
                r.tumble_filter += (1.0 - (-dt / 0.5).exp()) * (p.aoa - r.tumble_filter);
                if r.tumble_filter > 60f64.to_radians() {
                    r.tumbling = true;
                    log(&mut r, EventKind::Tumble, "");
                    if p.thrust > 0.0 {
                        warn("The rocket tumbles under thrust: it is unstable".into());
                    }
                }
            }
            if r.liftoff && z <= 0.0 {
                // Land exactly on the ground.
                let f = before.pos.2 / (before.pos.2 - z).max(1e-12);
                let mut end = p;
                end.time = r.t - dt * (1.0 - f.clamp(0.0, 1.0));
                end.altitude = 0.0;
                end.velocity = r.s.vel.len();
                end.vertical_velocity = r.s.vel.2;
                end.east = r.s.pos.0;
                end.north = r.s.pos.1;
                r.t = end.time;
                r.out.samples.push(end);
                log(&mut r, EventKind::GroundHit, "");
                return r.out;
            }
            let waiting = !r.liftoff && r.queue.is_empty();
            if r.t > self.cond.max_time || r.out.samples.len() > MAX_SAMPLES || (waiting && r.t > 1.0) {
                warn(if r.liftoff { "The flight hit the time limit" } else { "The rocket never lifted off" }.into());
                return r.out;
            }
        }
    }
}

/// Fly `config` of `rocket`. Fails only when there is nothing to simulate.
pub fn simulate(rocket: &Rocket, config: &str, cond: &Conditions) -> Result<FlightResult, String> {
    let layout = Layout::new(rocket);
    let active = rocket.active_stages(config);
    if layout.airframe(&active).next().is_none() {
        return Err("The rocket has no nose cone or body tube".into());
    }
    let mut engines = Vec::new();
    let mut warnings = Vec::new();
    for (i, p) in layout.parts.iter().enumerate().filter(|(_, p)| active[p.stage]) {
        let Some(mount) = p.part.mount() else { continue };
        let Some(setup) = mount.motors.get(config) else { continue };
        let curve = rocket
            .motors
            .get(&setup.motor)
            .ok_or_else(|| format!("No thrust curve for motor '{}' in {}", setup.motor, p.part.name))?;
        if curve.diameter > 2.0 * p.inner + 5e-4 && p.inner > 0.0 {
            warnings.push(format!(
                "Motor {} ({:.1} mm) is wider than {} ({:.1} mm inside)",
                curve.name, curve.diameter * 1e3, p.part.name, p.inner * 2e3
            ));
        }
        engines.push(Engine { part: i, stage: p.stage, overhang: mount.overhang, curve, setup });
    }
    if engines.is_empty() {
        return Err("No motor is installed in this flight configuration".into());
    }
    let site = Atmosphere::new(0.0, 288.15, 101_325.0).at(cond.altitude);
    let dir = if cond.into_wind { cond.wind_direction } else { cond.rod_direction };
    let (sd, cd) = dir.to_radians().sin_cos();
    let (sa, ca) = cond.rod_angle.to_radians().sin_cos();
    let mut world = World {
        layout: &layout,
        config,
        cond,
        air: Atmosphere::new(
            cond.altitude,
            cond.temperature.unwrap_or(site.temperature),
            cond.pressure.unwrap_or(site.pressure),
        ),
        wind: Wind::new(cond.wind_speed, cond.wind_deviation, cond.wind_direction.to_radians(), cond.seed),
        engines,
        rod: V3(sa * sd, sa * cd, ca),
        coast_only: false,
    };
    // The airframe z axis starts along the rod.
    let tilt = Quat::rotation(V3(-cd, sd, 0.0) * cond.rod_angle.to_radians());
    let start = Run {
        t: 0.0,
        s: State { pos: V3::default(), vel: V3::default(), att: tilt, spin: V3::default() },
        ignited: vec![None; world.engines.len()],
        queue: vec![(0.0, Trigger::Launch)],
        deployed: vec![],
        separated: vec![],
        liftoff: false,
        rod_clear: false,
        apogee: false,
        tumbling: false,
        tumble_filter: 0.0,
        peak: (0.0, 0.0),
        active: active.clone(),
        out: Branch {
            name: active.iter().position(|a| *a).map_or(String::new(), |i| rocket.stages[i].name.clone()),
            ..Branch::default()
        },
    };

    let mut result = FlightResult::default();
    let mut todo = vec![start.clone()];
    while let Some(run) = todo.pop() {
        let mut spawned = Vec::new();
        result.branches.push(world.fly(run, &mut warnings, &mut spawned));
        todo.extend(spawned);
    }
    for b in &result.branches {
        let has = |k| b.events.iter().any(|e| e.kind == k);
        if has(EventKind::GroundHit) && !has(EventKind::Deploy) {
            warnings.push(format!("{} lands without any recovery device deployed", b.name));
        }
    }
    world.coast_only = true;
    let coast = world.fly(start, &mut Vec::new(), &mut Vec::new());
    result.summary = summarize(&result.branches[0], &coast);
    let s = &result.summary;
    if s.rod_velocity > 0.0 && s.rod_stability < 1.0 {
        warnings.push(format!("Low stability leaving the rod ({:.2} cal)", s.rod_stability));
    }
    if s.max_mach > 1.1 {
        warnings.push("Supersonic flight: aerodynamic coefficients are less accurate".into());
    }
    result.warnings = warnings;
    Ok(result)
}

fn summarize(b: &Branch, coast: &Branch) -> Summary {
    let mut s = Summary::default();
    let at = |k: EventKind| b.events.iter().find(|e| e.kind == k).map(|e| e.time);
    let sample = |t: f64| b.samples.iter().find(|p| p.time >= t - 1e-9);
    let end = at(EventKind::Deploy).or(at(EventKind::GroundHit)).unwrap_or(f64::INFINITY);
    let clear = at(EventKind::RodClear);
    s.min_stability = f64::INFINITY;
    for p in &b.samples {
        if p.altitude > s.apogee {
            s.apogee = p.altitude;
            s.time_to_apogee = p.time;
        }
        s.max_velocity = s.max_velocity.max(p.velocity);
        s.max_mach = s.max_mach.max(p.mach);
        s.max_dynamic_pressure = s.max_dynamic_pressure.max(p.dynamic_pressure);
        // Canopy opening shock is not resolved, so it does not count as flight load.
        if p.time < end {
            s.max_acceleration = s.max_acceleration.max(p.acceleration);
        }
        if clear.is_some_and(|c| p.time >= c) && p.time < end && p.time < s.time_to_apogee.max(0.1) && p.mach > 0.05 {
            s.min_stability = s.min_stability.min(p.stability);
        }
    }
    if !s.min_stability.is_finite() {
        s.min_stability = 0.0;
    }
    if let Some(p) = clear.and_then(sample) {
        s.rod_velocity = p.velocity;
        s.rod_stability = p.stability;
    }
    if let Some(p) = at(EventKind::Deploy).and_then(sample) {
        s.deployment_velocity = p.velocity;
    }
    if let (Some(_), Some(p)) = (at(EventKind::GroundHit), b.samples.last()) {
        s.landing_velocity = p.velocity;
        s.drift = p.east.hypot(p.north);
    }
    s.flight_time = b.samples.last().map_or(0.0, |p| p.time);
    let last_burnout = coast.events.iter().rev().find(|e| e.kind == EventKind::Burnout).map(|e| e.time);
    if let (Some(t), Some(top)) =
        (last_burnout, coast.samples.iter().max_by(|a, b| a.altitude.total_cmp(&b.altitude)))
    {
        s.optimum_delay = (top.time - t).max(0.0);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Motor design -> burn -> flight, with nothing exported in between.
    #[test]
    fn designed_motor_flies() {
        let m = rc_motor::Motor::example();
        let curve = ThrustCurve::from_design(&m, &rc_motor::simulate(&m)).unwrap();
        let mut r = Rocket::example();
        r.motors.insert("design".into(), curve);
        r.edit(9, |c| {
            c.mount_slot().unwrap().as_mut().unwrap().motors.insert(
                "main".into(),
                MountedMotor { motor: "design".into(), delay: None, ignition: crate::Ignition::Automatic, ignition_delay: 0.0 },
            )
        });
        let f = simulate(&r, "main", &Conditions::default()).unwrap();
        let s = f.summary;
        assert!(s.apogee > 300.0 && s.apogee < 5000.0, "{s:?} {:?}", f.warnings);
        assert!(s.landing_velocity > 2.0 && s.landing_velocity < 12.0, "{s:?}");
        let kinds: Vec<_> = f.branches[0].events.iter().map(|e| e.kind).collect();
        use EventKind as E;
        assert_eq!(
            kinds,
            [E::Launch, E::Ignition, E::Liftoff, E::RodClear, E::Burnout, E::Apogee, E::Deploy, E::Deploy, E::GroundHit]
        );
        assert_eq!(f, simulate(&r, "main", &Conditions::default()).unwrap(), "same seed, same flight");
    }

    #[test]
    fn empty_mount_is_an_error() {
        assert!(simulate(&Rocket::example(), "main", &Conditions::default()).is_err());
    }
}
