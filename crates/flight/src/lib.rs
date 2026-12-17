//! Rocket model, aerodynamics and flight simulation for RocketCraft.
//!
//! A Rust implementation of the methods used by OpenRocket
//! (<https://github.com/openrocket/openrocket>, GPL-3.0): extended Barrowman
//! aerodynamics and a six-degree-of-freedom RK4 flight. All quantities are SI.

pub mod aero;
pub mod atmosphere;
pub mod curve;
pub mod interference;
pub mod layout;
pub mod mass;
pub mod math;
pub mod model;
pub mod ork;
pub mod ork_save;
pub mod project;
pub mod sim;
pub mod static_test;

pub use curve::ThrustCurve;
pub use layout::Layout;
pub use model::*;
pub use sim::{simulate, Conditions, FlightResult};
