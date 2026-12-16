//! Solid-motor internal ballistics for RocketCraft.
//!
//! A Rust implementation of the quasi-steady model used by openMotor
//! (<https://github.com/reilleya/openMotor>, GPL-3.0). All quantities are SI.

pub mod field;
pub mod grain;
pub mod nozzle;
pub mod propellant;
pub mod ric;
pub mod sim;

pub use grain::{Grain, Inhibit, Shape};
pub use nozzle::Nozzle;
pub use propellant::{Propellant, Tab};
pub use sim::{designation, simulate, Alert, Level, MotorResult};

use serde::{Deserialize, Serialize};

pub const GAS_CONSTANT: f64 = 8314.462618;
pub const G0: f64 = 9.80665;
pub const ATM: f64 = 101_325.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub max_pressure: f64,
    pub max_mass_flux: f64,
    pub max_mach: f64,
    pub min_port_throat: f64,
    pub flow_separation_warn: f64,
    pub burnout_web: f64,
    /// Percent of peak thrust below which the burn is considered over.
    pub burnout_thrust: f64,
    pub timestep: f64,
    pub ambient_pressure: f64,
    pub map_dim: usize,
    pub sep_pressure_ratio: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_pressure: 1500.0 * 6894.757,
            max_mass_flux: 2.0 * 703.0696,
            max_mach: 0.7,
            min_port_throat: 2.0,
            flow_separation_warn: 0.05,
            burnout_web: 2.54e-4,
            burnout_thrust: 0.1,
            timestep: 0.01,
            ambient_pressure: ATM,
            map_dim: 500,
            sep_pressure_ratio: 0.4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseMaterial {
    #[default]
    Aluminum,
    StainlessSteel,
}

impl CaseMaterial {
    pub const ALL: [CaseMaterial; 2] = [CaseMaterial::Aluminum, CaseMaterial::StainlessSteel];
    /// kg/m³, for 6061 and 304.
    pub fn density(self) -> f64 {
        match self {
            CaseMaterial::Aluminum => 2700.0,
            CaseMaterial::StainlessSteel => 7930.0,
        }
    }
}

/// Inert hardware around the propellant. openMotor does not model this, but the
/// flight simulation needs it, so RocketCraft stores it next to the motor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hardware {
    pub case_diameter: f64,
    pub case_length: f64,
    pub mass: f64,
    /// Distance from the forward end of the case to the first grain.
    pub forward_offset: f64,
    /// Used only to estimate the mass.
    #[serde(default)]
    pub material: CaseMaterial,
    /// The mass is still the estimate, not a value someone entered.
    #[serde(default)]
    pub estimated: bool,
}

impl Hardware {
    /// A reasonable starting point: a thin case around the grain stack.
    pub fn estimate(grains: &[Grain], material: CaseMaterial) -> Self {
        let d = grains.iter().map(|g| g.diameter).fold(0.0, f64::max);
        let l: f64 = grains.iter().map(|g| g.length).sum();
        let case_diameter = d * 1.12 + 0.002;
        let case_length = l + 1.2 * case_diameter;
        let mut h = Hardware { case_diameter, case_length, mass: 0.0, forward_offset: 0.4 * case_diameter, material, estimated: true };
        h.mass = h.estimated_mass();
        h
    }

    /// A wall of 4% of the diameter, plus 40% for the closures and nozzle. The wall does
    /// not depend on the material: 304 and 6061-T6 yield at similar stresses.
    pub fn estimated_mass(&self) -> f64 {
        let wall = (0.04 * self.case_diameter).max(0.001);
        std::f64::consts::PI * self.case_diameter * wall * self.case_length * self.material.density() * 1.4
    }

    /// Also recognises estimates in projects saved before `estimated` existed.
    pub fn has_estimated_mass(&self) -> bool {
        self.estimated || (self.mass / self.estimated_mass() - 1.0).abs() < 1e-9
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motor {
    pub name: String,
    pub grains: Vec<Grain>,
    pub nozzle: Nozzle,
    pub propellant: Option<Propellant>,
    pub config: Config,
    pub hardware: Hardware,
}

impl Motor {
    /// A small working example (54 mm, three BATES grains).
    pub fn example() -> Self {
        let g = Grain {
            diameter: 0.0465,
            length: 0.078,
            inhibit: Inhibit::Neither,
            shape: Shape::Bates { core: 0.0175 },
        };
        let grains = vec![g.clone(), g.clone(), g];
        Motor {
            name: "Example 54 mm".into(),
            hardware: Hardware::estimate(&grains, CaseMaterial::default()),
            grains,
            nozzle: Nozzle { throat: 0.0115, exit: 0.0265, ..Nozzle::default() },
            propellant: Some(Propellant::library().remove(0)),
            config: Config::default(),
        }
    }
}
