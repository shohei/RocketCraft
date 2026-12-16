//! The rocket design: a tree of components per stage, plus flight configurations.
use crate::curve::ThrustCurve;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type ConfigId = String;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    Top,
    Middle,
    Bottom,
    /// Directly behind the previous sibling.
    After,
    /// Measured from the nose tip.
    Absolute,
}

impl Anchor {
    pub const ALL: [Anchor; 5] = [Anchor::Top, Anchor::Middle, Anchor::Bottom, Anchor::After, Anchor::Absolute];
}

/// `None` radii follow the neighbouring component.
pub type Auto = Option<f64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoseShape {
    Conical,
    Ogive,
    Ellipsoid,
    Power,
    Parabolic,
    Haack,
}

impl NoseShape {
    pub const ALL: [NoseShape; 6] = [
        NoseShape::Conical,
        NoseShape::Ogive,
        NoseShape::Ellipsoid,
        NoseShape::Power,
        NoseShape::Parabolic,
        NoseShape::Haack,
    ];
    pub fn default_param(self) -> f64 {
        match self {
            NoseShape::Ogive | NoseShape::Parabolic => 1.0,
            NoseShape::Power => 0.5,
            _ => 0.0,
        }
    }
    /// Radius at `x` from the tip of a nose of the given base radius and length.
    pub fn radius(self, x: f64, r: f64, l: f64, p: f64) -> f64 {
        if l <= 0.0 {
            return r;
        }
        let u = (x / l).clamp(0.0, 1.0);
        match self {
            NoseShape::Conical => r * u,
            NoseShape::Ogive => {
                if p < 1e-4 || r <= 0.0 {
                    return r * u;
                }
                // A nose shorter than its radius is a stretched hemisphere-like ogive.
                let (x, l) = if l < r { (u * r, r) } else { (x, l) };
                let arc = ((l * l + r * r) * (((2.0 - p) * l).powi(2) + (p * r).powi(2)) / (4.0 * (p * r).powi(2))).sqrt();
                let c = l / p;
                (arc * arc - (c - x).powi(2)).max(0.0).sqrt() - (arc * arc - c * c).max(0.0).sqrt()
            }
            NoseShape::Ellipsoid => r * (2.0 * u - u * u).max(0.0).sqrt(),
            NoseShape::Power => {
                if p < 1e-5 {
                    if u > 0.0 { r } else { 0.0 }
                } else {
                    r * u.powf(p)
                }
            }
            NoseShape::Parabolic => r * (2.0 * u - p * u * u) / (2.0 - p),
            NoseShape::Haack => {
                let t = (1.0 - 2.0 * u).acos();
                r * ((t - (2.0 * t).sin() / 2.0 + p * t.sin().powi(3)).max(0.0) / std::f64::consts::PI).sqrt()
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shoulder {
    pub radius: f64,
    pub length: f64,
    pub thickness: f64,
    pub capped: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub nose: bool,
    pub shape: NoseShape,
    pub param: f64,
    pub clipped: bool,
    pub fore: Auto,
    pub aft: Auto,
    pub thickness: f64,
    pub filled: bool,
    pub fore_shoulder: Shoulder,
    pub aft_shoulder: Shoulder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ignition {
    Automatic,
    Launch,
    Ejection,
    Burnout,
    Never,
}

impl Ignition {
    pub const ALL: [Ignition; 5] =
        [Ignition::Automatic, Ignition::Launch, Ignition::Ejection, Ignition::Burnout, Ignition::Never];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MountedMotor {
    /// Key into [`Rocket::motors`].
    pub motor: String,
    /// Seconds from burnout to ejection; `None` means plugged.
    pub delay: Option<f64>,
    pub ignition: Ignition,
    pub ignition_delay: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mount {
    pub overhang: f64,
    pub motors: BTreeMap<ConfigId, MountedMotor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Planform {
    Trapezoid { root: f64, tip: f64, sweep: f64, height: f64 },
    Elliptical { root: f64, height: f64 },
    Freeform { points: Vec<[f64; 2]> },
}

impl Planform {
    /// Outline from the root leading edge over the tip to the root trailing edge.
    pub fn points(&self) -> Vec<[f64; 2]> {
        match self {
            Planform::Trapezoid { root, tip, sweep, height } => {
                let mut p = vec![[0.0, 0.0], [*sweep, *height]];
                if *tip > 1e-4 {
                    p.push([sweep + tip, *height]);
                }
                p.push([*root, 0.0]);
                p
            }
            Planform::Elliptical { root, height } => (0..=30)
                .map(|i| {
                    let a = std::f64::consts::PI * (30 - i) as f64 / 30.0;
                    [root / 2.0 * (1.0 + a.cos()), if i == 0 || i == 30 { 0.0 } else { height * a.sin() }]
                })
                .collect(),
            Planform::Freeform { points } => points.clone(),
        }
    }
    pub fn root(&self) -> f64 {
        match self {
            Planform::Trapezoid { root, .. } | Planform::Elliptical { root, .. } => *root,
            Planform::Freeform { points } => points.last().map_or(0.0, |p| p[0]) - points.first().map_or(0.0, |p| p[0]),
        }
    }
    pub fn span(&self) -> f64 {
        self.points().iter().map(|p| p[1]).fold(0.0, f64::max)
    }
    /// Area, and centroid measured from the root leading edge.
    pub fn area_centroid(&self) -> (f64, f64, f64) {
        let p = self.points();
        let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for i in 0..p.len() {
            let (s, e) = (p[i], p[(i + 1) % p.len()]);
            let c = s[0] * e[1] - e[0] * s[1];
            a += c;
            cx += (s[0] + e[0]) * c;
            cy += (s[1] + e[1]) * c;
        }
        if a.abs() < 1e-12 { (0.0, 0.0, 0.0) } else { (a.abs() / 2.0, cx / (3.0 * a), cy / (3.0 * a)) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinSection {
    Square,
    Rounded,
    Airfoil,
}

impl FinSection {
    pub const ALL: [FinSection; 3] = [FinSection::Square, FinSection::Rounded, FinSection::Airfoil];
    pub fn fill(self) -> f64 {
        match self {
            FinSection::Square => 1.0,
            FinSection::Rounded => 0.99,
            FinSection::Airfoil => 0.85,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fins {
    pub planform: Planform,
    pub count: u32,
    pub thickness: f64,
    pub section: FinSection,
    /// Radians.
    pub cant: f64,
    pub rotation: f64,
    pub tab_length: f64,
    pub tab_height: f64,
    /// Tab leading edge, from the root leading edge.
    pub tab_offset: f64,
    pub fillet_radius: f64,
    pub fillet_density: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RingKind {
    CenteringRing,
    Bulkhead,
    EngineBlock,
    Coupler,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeployEvent {
    Launch,
    Ejection,
    Apogee,
    Altitude,
    LowerStageSeparation,
    Never,
}

impl DeployEvent {
    pub const ALL: [DeployEvent; 6] = [
        DeployEvent::Launch,
        DeployEvent::Ejection,
        DeployEvent::Apogee,
        DeployEvent::Altitude,
        DeployEvent::LowerStageSeparation,
        DeployEvent::Never,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deployment {
    pub event: DeployEvent,
    pub altitude: f64,
    pub delay: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Canopy {
    Parachute { diameter: f64, lines: u32, line_length: f64, line_density: f64 },
    Streamer { length: f64, width: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recovery {
    pub canopy: Canopy,
    /// `None` uses the standard value for the canopy type.
    pub cd: Option<f64>,
    pub deploy: Deployment,
    pub per_config: BTreeMap<ConfigId, Deployment>,
}

impl Recovery {
    pub fn area(&self) -> f64 {
        match self.canopy {
            Canopy::Parachute { diameter, .. } => std::f64::consts::PI * diameter * diameter / 4.0,
            Canopy::Streamer { length, width } => length * width,
        }
    }
    /// Drag coefficient for a cloth of the given areal density.
    pub fn drag_coefficient(&self, cloth: f64) -> f64 {
        self.cd.unwrap_or(match self.canopy {
            Canopy::Parachute { .. } => 0.8,
            Canopy::Streamer { length, .. } => {
                (0.034 * ((cloth + 0.025) / 0.105) * (length + 1.0) / length.max(1e-6)).min(0.4)
            }
        })
    }
    pub fn deployment(&self, config: &str) -> Deployment {
        self.per_config.get(config).copied().unwrap_or(self.deploy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeparationEvent {
    Launch,
    Ignition,
    Burnout,
    Ejection,
    UpperIgnition,
    AltitudeAscending,
    Apogee,
    AltitudeDescending,
    Never,
}

impl SeparationEvent {
    pub const ALL: [SeparationEvent; 9] = [
        SeparationEvent::Launch,
        SeparationEvent::Ignition,
        SeparationEvent::Burnout,
        SeparationEvent::Ejection,
        SeparationEvent::UpperIgnition,
        SeparationEvent::AltitudeAscending,
        SeparationEvent::Apogee,
        SeparationEvent::AltitudeDescending,
        SeparationEvent::Never,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Separation {
    pub event: SeparationEvent,
    pub delay: f64,
    pub altitude: f64,
}

impl Default for Separation {
    fn default() -> Self {
        Separation { event: SeparationEvent::Ejection, delay: 0.0, altitude: 200.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Stage { separation: Separation, per_config: BTreeMap<ConfigId, Separation> },
    Transition(Transition),
    BodyTube { radius: Auto, thickness: f64, filled: bool, mount: Option<Mount> },
    /// `cluster` holds tube centres in units of tube diameter.
    InnerTube { radius: f64, thickness: f64, cluster: Vec<[f64; 2]>, scale: f64, rotation: f64, mount: Option<Mount> },
    Fins(Fins),
    LaunchLug { radius: f64, thickness: f64, count: u32, spacing: f64 },
    RailButton { outer: f64, inner: f64, height: f64, base: f64, flange: f64, count: u32, spacing: f64 },
    Ring { kind: RingKind, outer: Auto, inner: Auto, thickness: f64, count: u32, spacing: f64 },
    Recovery { device: Recovery, radius: f64 },
    ShockCord { cord_length: f64, radius: f64 },
    Mass { mass: f64, radius: f64 },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub value: Option<f64>,
    /// The value stands for this component and everything inside it.
    pub with_children: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub id: u32,
    pub name: String,
    pub kind: Kind,
    pub length: f64,
    pub anchor: Anchor,
    pub offset: f64,
    /// kg/m³ for solids, kg/m² for cloth, kg/m for cord.
    pub density: f64,
    pub material: String,
    /// Surface roughness, m.
    pub roughness: f64,
    pub color: [u8; 3],
    pub mass_override: Override,
    pub cg_override: Override,
    pub cd_override: Override,
    pub children: Vec<Component>,
}

impl Component {
    pub fn new(id: u32, name: &str, kind: Kind, length: f64) -> Self {
        Component {
            id,
            name: name.into(),
            kind,
            length,
            anchor: Anchor::Top,
            offset: 0.0,
            density: 680.0,
            material: "Cardboard".into(),
            roughness: 60e-6,
            color: [176, 184, 192],
            mass_override: Override::default(),
            cg_override: Override::default(),
            cd_override: Override::default(),
            children: vec![],
        }
    }
    pub fn at(mut self, anchor: Anchor, offset: f64) -> Self {
        self.anchor = anchor;
        self.offset = offset;
        self
    }
    pub fn of(mut self, material: &str, density: f64) -> Self {
        self.material = material.into();
        self.density = density;
        self
    }
    /// Part of the outer airframe, stacked nose to tail.
    pub fn is_airframe(&self) -> bool {
        matches!(self.kind, Kind::Transition(_) | Kind::BodyTube { .. })
    }
    pub fn mount(&self) -> Option<&Mount> {
        match &self.kind {
            Kind::BodyTube { mount, .. } | Kind::InnerTube { mount, .. } => mount.as_ref(),
            _ => None,
        }
    }
    pub fn mount_slot(&mut self) -> Option<&mut Option<Mount>> {
        match &mut self.kind {
            Kind::BodyTube { mount, .. } | Kind::InnerTube { mount, .. } => Some(mount),
            _ => None,
        }
    }
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Component)) {
        f(self);
        self.children.iter().for_each(|c| c.walk(f));
    }
    pub fn walk_mut(&mut self, f: &mut impl FnMut(&mut Component)) {
        f(self);
        self.children.iter_mut().for_each(|c| c.walk_mut(f));
    }
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            Kind::Stage { .. } => "Stage",
            Kind::Transition(t) if t.nose => "Nose cone",
            Kind::Transition(_) => "Transition",
            Kind::BodyTube { .. } => "Body tube",
            Kind::InnerTube { .. } => "Inner tube",
            Kind::Fins(f) => match f.planform {
                Planform::Trapezoid { .. } => "Trapezoidal fins",
                Planform::Elliptical { .. } => "Elliptical fins",
                Planform::Freeform { .. } => "Freeform fins",
            },
            Kind::LaunchLug { .. } => "Launch lug",
            Kind::RailButton { .. } => "Rail button",
            Kind::Ring { kind, .. } => match kind {
                RingKind::CenteringRing => "Centering ring",
                RingKind::Bulkhead => "Bulkhead",
                RingKind::EngineBlock => "Engine block",
                RingKind::Coupler => "Tube coupler",
            },
            Kind::Recovery { device, .. } => match device.canopy {
                Canopy::Parachute { .. } => "Parachute",
                Canopy::Streamer { .. } => "Streamer",
            },
            Kind::ShockCord { .. } => "Shock cord",
            Kind::Mass { .. } => "Mass component",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlightConfig {
    pub id: ConfigId,
    /// Empty to go by the motors it flies.
    pub name: String,
    /// Active flag per stage; stages beyond the list are active.
    pub stages: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reference {
    Maximum,
    Nose,
    Custom(f64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rocket {
    pub name: String,
    pub stages: Vec<Component>,
    pub configs: Vec<FlightConfig>,
    pub motors: BTreeMap<String, ThrustCurve>,
    pub reference: Reference,
    pub perfect_finish: bool,
    pub next_id: u32,
}

impl Rocket {
    pub fn fresh_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
    pub fn find(&self, id: u32) -> Option<&Component> {
        let mut hit = None;
        self.stages.iter().for_each(|s| s.walk(&mut |c| if c.id == id { hit = Some(c) }));
        hit
    }
    pub fn edit<T>(&mut self, id: u32, f: impl FnOnce(&mut Component) -> T) -> Option<T> {
        let (mut f, mut out) = (Some(f), None);
        for s in &mut self.stages {
            s.walk_mut(&mut |c| {
                if c.id == id {
                    if let Some(f) = f.take() {
                        out = Some(f(c));
                    }
                }
            });
        }
        out
    }
    /// The list holding `id` among its siblings, and its index there.
    pub fn siblings(&mut self, id: u32) -> Option<(&mut Vec<Component>, usize)> {
        fn go(list: &mut Vec<Component>, id: u32) -> Option<(&mut Vec<Component>, usize)> {
            if let Some(i) = list.iter().position(|c| c.id == id) {
                return Some((list, i));
            }
            list.iter_mut().find_map(|c| go(&mut c.children, id))
        }
        go(&mut self.stages, id)
    }
    pub fn mounts(&self) -> Vec<&Component> {
        let mut v = Vec::new();
        self.stages.iter().for_each(|s| s.walk(&mut |c| if c.mount().is_some() { v.push(c) }));
        v
    }
    /// Clear configuration names that only repeat a motor: they would go stale when
    /// the motor changes, while an unnamed configuration always shows the current one.
    pub fn unname_motor_configs(&mut self) {
        let motors = &self.motors;
        for c in &mut self.configs {
            let motor = |n: &str| motors.values().any(|m| m.name == n) || motors.contains_key(n);
            if c.name == "No motors" || c.name.split(" + ").all(motor) {
                c.name.clear();
            }
        }
    }

    pub fn active_stages(&self, config: &str) -> Vec<bool> {
        let c = self.configs.iter().find(|c| c.id == config);
        (0..self.stages.len()).map(|i| c.and_then(|c| c.stages.get(i).copied()).unwrap_or(true)).collect()
    }

    /// A 66 mm single-stage design sized for [`rc_motor::Motor::example`].
    pub fn example() -> Self {
        let mut r = Rocket {
            name: "Example rocket".into(),
            stages: vec![],
            configs: vec![FlightConfig { id: "main".into(), name: "Main".into(), stages: vec![true] }],
            motors: BTreeMap::new(),
            reference: Reference::Maximum,
            perfect_finish: false,
            next_id: 100,
        };
        let glass = |c: Component| c.of("Fiberglass", 1850.0);
        let mut nose = glass(Component::new(
            2,
            "Nose cone",
            Kind::Transition(Transition {
                nose: true,
                shape: NoseShape::Haack,
                param: 0.0,
                clipped: false,
                fore: Some(0.0),
                aft: Some(0.033),
                thickness: 0.002,
                filled: false,
                fore_shoulder: Shoulder::default(),
                aft_shoulder: Shoulder { radius: 0.031, length: 0.065, thickness: 0.002, capped: true },
            }),
            0.3,
        ));
        nose.color = [214, 106, 62];
        let recovery = |event, altitude, d: f64| Kind::Recovery {
            device: Recovery {
                canopy: Canopy::Parachute { diameter: d, lines: 8, line_length: d, line_density: 0.0018 },
                cd: None,
                deploy: Deployment { event, altitude, delay: 0.0 },
                per_config: BTreeMap::new(),
            },
            radius: 0.025,
        };
        let tube = |id, name: &str, l| {
            glass(Component::new(id, name, Kind::BodyTube { radius: Some(0.033), thickness: 0.0016, filled: false, mount: None }, l))
                .at(Anchor::After, 0.0)
        };
        let mut upper = tube(3, "Payload tube", 0.45);
        upper.children = vec![
            Component::new(4, "Main parachute", recovery(DeployEvent::Altitude, 150.0, 1.1), 0.12)
                .at(Anchor::Top, 0.1)
                .of("Ripstop nylon", 0.067),
            Component::new(5, "Avionics", Kind::Mass { mass: 0.25, radius: 0.025 }, 0.1).at(Anchor::Bottom, -0.05),
        ];
        let mut lower = tube(6, "Booster tube", 0.6);
        let mut fins = glass(Component::new(
            8,
            "Fins",
            Kind::Fins(Fins {
                planform: Planform::Trapezoid { root: 0.14, tip: 0.06, sweep: 0.07, height: 0.075 },
                count: 4,
                thickness: 0.003,
                section: FinSection::Rounded,
                cant: 0.0,
                rotation: 0.0,
                tab_length: 0.0,
                tab_height: 0.0,
                tab_offset: 0.0,
                fillet_radius: 0.0,
                fillet_density: 1250.0,
            }),
            0.14,
        ))
        .at(Anchor::Bottom, -0.01);
        fins.color = [214, 106, 62];
        let ring = |id, name: &str, off| {
            Component::new(
                id,
                name,
                Kind::Ring { kind: RingKind::CenteringRing, outer: None, inner: None, thickness: 0.0, count: 1, spacing: 0.0 },
                0.005,
            )
            .at(Anchor::Bottom, off)
            .of("Plywood (birch)", 630.0)
        };
        lower.children = vec![
            Component::new(7, "Drogue", recovery(DeployEvent::Apogee, 0.0, 0.35), 0.06)
                .at(Anchor::Top, 0.08)
                .of("Ripstop nylon", 0.067),
            fins,
            Component::new(
                9,
                "Motor mount",
                Kind::InnerTube {
                    radius: 0.0285,
                    thickness: 0.0012,
                    cluster: vec![[0.0, 0.0]],
                    scale: 1.0,
                    rotation: 0.0,
                    mount: Some(Mount { overhang: 0.01, motors: BTreeMap::new() }),
                },
                0.36,
            )
            .at(Anchor::Bottom, 0.0),
            ring(10, "Forward ring", -0.34),
            ring(11, "Aft ring", -0.01),
            Component::new(
                12,
                "Rail buttons",
                Kind::RailButton { outer: 0.0097, inner: 0.0058, height: 0.0097, base: 0.002, flange: 0.002, count: 2, spacing: 0.3 },
                0.0,
            )
            .at(Anchor::Bottom, -0.32)
            .of("Delrin", 1420.0),
        ];
        let mut stage = Component::new(
            1,
            "Sustainer",
            Kind::Stage { separation: Separation::default(), per_config: BTreeMap::new() },
            0.0,
        )
        .at(Anchor::After, 0.0);
        stage.children = vec![nose, upper, lower];
        r.stages.push(stage);
        r
    }
}
