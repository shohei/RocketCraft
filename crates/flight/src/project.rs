//! One document holding motor designs, the rocket and its flights.
//!
//! Motors are linked, not exported: a mount refers to a design by key, and every
//! [`Project::compute`] burns the designs and flies the rocket on the result.
use crate::aero::{Aero, Flow};
use crate::atmosphere::Atmosphere;
use crate::layout::Layout;
use crate::model::*;
use crate::ork::{Import, StoredSim};
use crate::static_test::StaticTest;
use crate::sim::{simulate, Conditions, FlightResult};
use crate::{mass, ThrustCurve};
use rc_motor::{Motor, MotorResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub id: u32,
    pub motor: Motor,
    /// Thrust measured on a test stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<StaticTest>,
}

impl Design {
    /// The name mounts use to refer to this design.
    pub fn key(&self) -> String {
        format!("design:{}", self.id)
    }
}

/// Results that OpenRocket saved in an imported file, kept for comparison.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub apogee: Option<f64>,
    pub max_velocity: Option<f64>,
    pub time_to_apogee: Option<f64>,
    pub uses_extensions: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sim {
    pub id: u32,
    pub name: String,
    pub config: ConfigId,
    pub conditions: Conditions,
    #[serde(default)]
    pub saved: Option<Saved>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub format: u32,
    pub designs: Vec<Design>,
    pub rocket: Rocket,
    pub sims: Vec<Sim>,
    pub next: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Statics {
    pub length: f64,
    pub diameter: f64,
    pub mass: f64,
    pub dry_mass: f64,
    pub cg: f64,
    pub cg_burnout: f64,
    pub cp: f64,
    /// Calibers at Mach 0.3, loaded.
    pub stability: f64,
    pub cd: f64,
}

/// A burned design. Shared, because unchanged motors are carried between computations.
pub struct Burn {
    pub motor: Motor,
    pub test: Option<StaticTest>,
    pub result: MotorResult,
    /// The simulated thrust curve.
    pub theory: Result<ThrustCurve, String>,
    /// The measured one, if there is a static test.
    pub measured: Option<Result<ThrustCurve, String>>,
}

impl Burn {
    /// The curve that flies.
    pub fn curve(&self) -> &Result<ThrustCurve, String> {
        match (&self.test, &self.measured) {
            (Some(t), Some(m)) if t.fly => m,
            _ => &self.theory,
        }
    }
    /// Designation of the curve that flies.
    pub fn designation(&self) -> String {
        match (&self.test, &self.measured) {
            (Some(t), Some(m)) if t.fly => m.as_ref().map_or("no measured burn".into(), |c| format!("{} measured", c.name)),
            _ => self.result.designation(),
        }
    }
}

#[derive(Clone, Default)]
pub struct Computed {
    pub burns: BTreeMap<String, Arc<Burn>>,
    pub statics: BTreeMap<ConfigId, Statics>,
    pub flights: BTreeMap<u32, Result<Arc<FlightResult>, String>>,
}

impl Default for Project {
    fn default() -> Self {
        Project {
            format: FORMAT,
            designs: vec![],
            rocket: Rocket::example(),
            sims: vec![Sim {
                id: 1,
                name: "Flight 1".into(),
                config: "main".into(),
                conditions: Conditions::default(),
                saved: None,
            }],
            next: 1,
        }
    }
}

impl Project {
    /// A complete motor-to-flight example.
    pub fn example() -> Project {
        let mut p = Project::default();
        let key = p.add_design(Motor::example());
        p.install(&key, 9, "main");
        p
    }

    pub fn fresh(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    pub fn add_design(&mut self, motor: Motor) -> String {
        let id = self.fresh();
        self.designs.push(Design { id, motor, test: None });
        self.designs.last().unwrap().key()
    }

    /// Put a motor into a mount. A motor already there passes on its delay and ignition.
    pub fn install(&mut self, motor: &str, mount: u32, config: &str) -> bool {
        self.rocket
            .edit(mount, |c| {
                let Some(Some(m)) = c.mount_slot() else { return false };
                m.motors
                    .entry(config.into())
                    .and_modify(|x| x.motor = motor.into())
                    .or_insert(MountedMotor {
                        motor: motor.into(),
                        delay: None,
                        ignition: Ignition::Automatic,
                        ignition_delay: 0.0,
                    });
                true
            })
            .unwrap_or(false)
    }

    /// The mount a motor should go to by default: the tightest one it fits,
    /// otherwise the widest.
    pub fn suggest_mount(&self, diameter: f64) -> Option<u32> {
        let l = Layout::new(&self.rocket);
        let mounts = || l.parts.iter().filter(|p| p.part.mount().is_some());
        mounts()
            .filter(|p| 2.0 * p.inner + 5e-4 >= diameter)
            .min_by(|a, b| a.inner.total_cmp(&b.inner))
            .or_else(|| mounts().max_by(|a, b| a.inner.total_cmp(&b.inner)))
            .map(|p| p.part.id)
    }

    /// Replace the rocket, keeping the motor designs.
    pub fn take_rocket(&mut self, import: Import) {
        self.rocket = import.rocket;
        self.sims.clear();
        for s in import.sims {
            let StoredSim { name, config, conditions, extensions, apogee, max_velocity, time_to_apogee, .. } = s;
            let saved = Saved { apogee, max_velocity, time_to_apogee, uses_extensions: !extensions.is_empty() };
            let id = self.fresh();
            self.sims.push(Sim { id, name, config, conditions, saved: apogee.map(|_| saved) });
        }
        if self.sims.is_empty() {
            let (id, config) = (self.fresh(), self.rocket.configs[0].id.clone());
            self.sims.push(Sim { id, name: "Flight 1".into(), config, conditions: Conditions::default(), saved: None });
        }
    }

    /// Burn every design, then fly every simulation. `before` avoids repeating unchanged burns.
    pub fn compute(&self, before: &Computed) -> Computed {
        let mut out = Computed::default();
        let mut rocket = self.rocket.clone();
        for d in &self.designs {
            let key = d.key();
            let old = before.burns.get(&key).filter(|b| b.motor == d.motor);
            let burn = old.filter(|b| b.test == d.test).cloned().unwrap_or_else(|| {
                let result = old.map_or_else(|| rc_motor::simulate(&d.motor), |b| b.result.clone());
                let theory = ThrustCurve::from_design(&d.motor, &result);
                let measured = d.test.as_ref().map(|t| t.curve(&d.motor, &result));
                Arc::new(Burn { motor: d.motor.clone(), test: d.test.clone(), result, theory, measured })
            });
            if let Ok(c) = burn.curve() {
                rocket.motors.insert(key.clone(), c.clone());
            }
            out.burns.insert(key, burn);
        }
        for c in &rocket.configs {
            out.statics.insert(c.id.clone(), statics(&rocket, &c.id));
        }
        for s in &self.sims {
            let broken = rocket
                .mounts()
                .iter()
                .filter_map(|m| m.mount()?.motors.get(&s.config))
                .find_map(|m| Some((out.burns.get(&m.motor)?, out.burns.get(&m.motor)?.curve().as_ref().err()?)))
                .map(|(b, e)| format!("Motor '{}' cannot fly: {e}", b.motor.name));
            let flight = match broken {
                Some(e) => Err(e),
                None => simulate(&rocket, &s.config, &s.conditions).map(Arc::new),
            };
            out.flights.insert(s.id, flight);
        }
        out
    }

    pub fn check(&self) -> Result<(), String> {
        if self.format > FORMAT {
            return Err("This project was saved by a newer version of RocketCraft".into());
        }
        if self.rocket.stages.is_empty() || self.rocket.configs.is_empty() {
            return Err("The project contains no rocket".into());
        }
        Ok(())
    }
}

/// Mass properties and stability on the pad.
pub fn statics(rocket: &Rocket, config: &str) -> Statics {
    let l = Layout::new(rocket);
    let active = rocket.active_stages(config);
    if l.airframe(&active).next().is_none() {
        return Statics::default();
    }
    let dry = mass::structure(&l, &active);
    let (mut full, mut spent) = (dry, dry);
    for p in l.parts.iter().filter(|p| active[p.stage]) {
        let Some(m) = p.part.mount() else { continue };
        let Some(c) = m.motors.get(config).and_then(|x| rocket.motors.get(&x.motor)) else { continue };
        full = full.plus(mass::motor(p, m.overhang, c, 0.0));
        spent = spent.plus(mass::motor(p, m.overhang, c, c.burn_time()));
    }
    let aero = Aero::new(&l, &active);
    let air = Atmosphere::new(0.0, 288.15, 101_325.0).at(0.0);
    let f = aero.forces(&Flow::steady(air, 0.3, 0.0), full.x, 0.0);
    Statics {
        length: aero.length,
        diameter: aero.ref_len,
        mass: full.m,
        dry_mass: dry.m,
        cg: full.x,
        cg_burnout: spent.x,
        cp: f.cp,
        stability: (f.cp - full.x) / aero.ref_len,
        cd: f.cd,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_the_motor_changes_the_flight() {
        let mut p = Project::example();
        let first = p.compute(&Computed::default());
        let apogee = |c: &Computed| c.flights[&1].as_ref().unwrap().summary.apogee;
        assert!(first.statics["main"].stability > 1.0, "{:?}", first.statics);
        p.designs[0].motor.grains.pop();
        let second = p.compute(&first);
        assert!(apogee(&second) < 0.8 * apogee(&first), "{} {}", apogee(&second), apogee(&first));
        p.designs[0].motor.grains.clear();
        let e = p.compute(&second).flights[&1].clone().unwrap_err();
        assert!(e.contains("cannot fly"), "{e}");
    }

    #[test]
    fn installing_keeps_the_previous_delay() {
        let mut p = Project::example();
        p.rocket.edit(9, |c| c.mount_slot().unwrap().as_mut().unwrap().motors.get_mut("main").unwrap().delay = Some(7.0));
        p.install("other", 9, "main");
        assert_eq!(p.rocket.find(9).unwrap().mount().unwrap().motors["main"].delay, Some(7.0));
        assert_eq!(p.suggest_mount(0.054), Some(9));
    }
}
