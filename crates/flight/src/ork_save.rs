//! Export of designs as OpenRocket `.ork` files.
//!
//! Thrust curves travel inside the archive, where OpenRocket builds newer than 24.12
//! look for them. OpenRocket 24.12 and earlier only know motors from their own
//! database, so there the `.eng` file has to be added too; the digests match.
use crate::atmosphere::Atmosphere;
use crate::curve::ThrustCurve;
use crate::layout::Layout;
use crate::model::*;
use crate::ork::{cluster, CLUSTERS};
use crate::project::Sim;
use std::collections::BTreeMap;
use std::io::{Cursor, Write};

pub struct Export {
    pub bytes: Vec<u8>,
    /// Parts of the design that the file cannot express.
    pub notes: Vec<String>,
    /// Motors whose curves are embedded.
    pub motors: Vec<String>,
}

const FINISH: [(f64, &str); 9] = [
    (500e-6, "rough"), (250e-6, "roughunfinished"), (150e-6, "unfinished"), (60e-6, "normal"), (20e-6, "smooth"),
    (5e-6, "optimum"), (2e-6, "polished"), (0.5e-6, "finishpolished"), (0.0, "mirror"),
];

/// Escape for text and attributes, dropping characters XML does not allow.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\t' | '\n' | '\r' => out.push(' '),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// OpenRocket identifies configurations by UUID.
fn uuid(id: &str) -> String {
    let parts: Vec<&str> = id.split('-').collect();
    let hex = |s: &&str| s.chars().all(|c| c.is_ascii_hexdigit());
    if parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && parts.iter().all(hex) {
        return id.into();
    }
    let h = format!("{:x}", md5::compute(id));
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn radius(r: Auto) -> String {
    r.map_or("auto".into(), |r| r.to_string())
}

struct Writer<'a> {
    out: String,
    depth: usize,
    layout: Layout<'a>,
    configs: &'a [FlightConfig],
    curves: BTreeMap<&'a str, &'a ThrustCurve>,
    used: BTreeMap<String, &'a ThrustCurve>,
    notes: Vec<String>,
}

impl<'a> Writer<'a> {
    fn note(&mut self, s: String) {
        if !self.notes.contains(&s) {
            self.notes.push(s);
        }
    }
    fn line(&mut self, s: &str) {
        self.out.extend(std::iter::repeat_n("  ", self.depth));
        self.out += s;
        self.out.push('\n');
    }
    fn open(&mut self, tag: &str) {
        self.line(&format!("<{tag}>"));
        self.depth += 1;
    }
    fn close(&mut self, tag: &str) {
        self.depth -= 1;
        self.line(&format!("</{tag}>"));
    }
    fn text(&mut self, tag: &str, s: &str) {
        self.line(&format!("<{tag}>{}</{tag}>", escape(s)));
    }
    fn put(&mut self, tag: &str, v: impl std::fmt::Display) {
        self.line(&format!("<{tag}>{v}</{tag}>"));
    }

    fn material(&mut self, tag: &str, kind: &str, name: &str, density: f64) {
        self.line(&format!("<{tag} type=\"{kind}\" density=\"{density}\">{}</{tag}>", escape(name)));
    }

    fn deployment(&mut self, d: &Deployment) {
        self.put("deployevent", match d.event {
            DeployEvent::Launch => "launch",
            DeployEvent::Ejection => "ejection",
            DeployEvent::Apogee => "apogee",
            DeployEvent::Altitude => "altitude",
            DeployEvent::LowerStageSeparation => "lowerstageseparation",
            DeployEvent::Never => "never",
        });
        self.put("deployaltitude", d.altitude);
        self.put("deploydelay", d.delay);
    }

    fn separation(&mut self, s: &Separation) {
        self.put("separationevent", match s.event {
            SeparationEvent::Launch => "launch",
            SeparationEvent::Ignition => "ignition",
            SeparationEvent::Burnout => "burnout",
            SeparationEvent::Ejection => "ejection",
            SeparationEvent::UpperIgnition => "upperignition",
            SeparationEvent::AltitudeAscending => "altitudeascending",
            SeparationEvent::Apogee => "apogee",
            SeparationEvent::AltitudeDescending => "altitudedescending",
            SeparationEvent::Never => "never",
        });
        self.put("separationaltitude", s.altitude);
        self.put("separationdelay", s.delay);
    }

    /// Settings that differ between flight configurations; removed ones are left out.
    fn per_config<T>(&mut self, tag: &str, all: &BTreeMap<ConfigId, T>, f: impl Fn(&mut Self, &T)) {
        for c in self.configs {
            if let Some(v) = all.get(&c.id) {
                self.open(&format!("{tag} configid=\"{}\"", uuid(&c.id)));
                f(self, v);
                self.close(tag);
            }
        }
    }

    fn ignition(&mut self, event: Ignition, delay: f64) {
        self.put("ignitionevent", match event {
            Ignition::Automatic => "automatic",
            Ignition::Launch => "launch",
            Ignition::Ejection => "ejectioncharge",
            Ignition::Burnout => "burnout",
            Ignition::Never => "never",
        });
        self.put("ignitiondelay", delay);
    }

    fn mount(&mut self, m: &Mount) {
        self.open("motormount");
        self.ignition(Ignition::Automatic, 0.0);
        self.put("overhang", m.overhang);
        for c in self.configs {
            let Some(x) = m.motors.get(&c.id) else { continue };
            let curve = self.curves.get(x.motor.as_str()).copied();
            if curve.is_none() && x.motor.starts_with("design:") {
                self.note("A motor design that cannot fly yet was left out".into());
                continue;
            }
            let id = uuid(&c.id);
            self.open(&format!("motor configid=\"{id}\""));
            match curve {
                Some(curve) => {
                    let digest = curve.digest(&x.motor);
                    let (name, maker) = curve.labels();
                    self.text("manufacturer", &maker);
                    self.put("digest", &digest);
                    self.text("designation", &name);
                    self.put("diameter", curve.diameter);
                    self.put("length", curve.length);
                    self.used.insert(digest, curve);
                }
                None => {
                    self.note(format!("Motor {} has no thrust curve here; only its name was written", x.motor));
                    self.text("designation", &x.motor);
                }
            }
            match x.delay {
                Some(d) => self.put("delay", d),
                None => self.put("delay", "none"),
            }
            self.close("motor");
            if (x.ignition, x.ignition_delay) != (Ignition::Automatic, 0.0) {
                self.open(&format!("ignitionconfiguration configid=\"{id}\""));
                self.ignition(x.ignition, x.ignition_delay);
                self.close("ignitionconfiguration");
            }
        }
        self.close("motormount");
    }

    fn shoulder(&mut self, p: &str, s: &Shoulder) {
        self.put(&format!("{p}shoulderradius"), s.radius);
        self.put(&format!("{p}shoulderlength"), s.length);
        self.put(&format!("{p}shoulderthickness"), s.thickness);
        self.put(&format!("{p}shouldercapped"), s.capped);
    }

    /// Cluster name, and how far the whole group sits off the centreline.
    fn arrangement(&mut self, name: &str, tubes: &[[f64; 2]]) -> (&'static str, [f64; 2]) {
        for n in CLUSTERS {
            let p = cluster(n);
            if p.len() != tubes.len() {
                continue;
            }
            let shift = [tubes[0][0] - p[0][0], tubes[0][1] - p[0][1]];
            if p.iter().zip(tubes).all(|(p, t)| (0..2).all(|i| (t[i] - p[i] - shift[i]).abs() < 1e-9)) {
                return (n, shift);
            }
        }
        self.note(format!("The tube arrangement of '{name}' has no OpenRocket equivalent; one tube was written"));
        ("single", [0.0, 0.0])
    }

    fn component(&mut self, c: &'a Component, stage: Option<usize>) {
        let tag = match &c.kind {
            Kind::Stage { .. } => "stage",
            Kind::Transition(t) if t.nose => "nosecone",
            Kind::Transition(_) => "transition",
            Kind::BodyTube { .. } => "bodytube",
            Kind::InnerTube { .. } => "innertube",
            Kind::Fins(f) => match f.planform {
                Planform::Trapezoid { .. } => "trapezoidfinset",
                Planform::Elliptical { .. } => "ellipticalfinset",
                Planform::Freeform { .. } => "freeformfinset",
            },
            Kind::LaunchLug { .. } => "launchlug",
            Kind::RailButton { .. } => "railbutton",
            Kind::Ring { kind, .. } => match kind {
                RingKind::CenteringRing => "centeringring",
                RingKind::Bulkhead => "bulkhead",
                RingKind::EngineBlock => "engineblock",
                RingKind::Coupler => "tubecoupler",
            },
            Kind::Recovery { device, .. } => match device.canopy {
                Canopy::Parachute { .. } => "parachute",
                Canopy::Streamer { .. } => "streamer",
            },
            Kind::ShockCord { .. } => "shockcord",
            Kind::Mass { .. } => "masscomponent",
        };
        self.open(tag);
        self.text("name", &c.name);

        // The order of the elements follows OpenRocket, whose setters depend on each other.
        let outside = c.is_airframe() || matches!(c.kind, Kind::Fins(_) | Kind::LaunchLug { .. } | Kind::RailButton { .. });
        if c.color != [176, 184, 192] && stage.is_none() {
            let [r, g, b] = c.color;
            self.open("appearance");
            self.line(&format!("<paint red=\"{r}\" green=\"{g}\" blue=\"{b}\" alpha=\"255\"/>"));
            self.put("shine", 0.3);
            self.close("appearance");
        }
        match &c.kind {
            Kind::Fins(f) => {
                let angle = f.rotation.to_degrees();
                self.put("instancecount", f.count);
                self.put("fincount", f.count);
                self.line(&format!("<angleoffset method=\"relative\">{angle}</angleoffset>"));
                self.put("rotation", angle);
            }
            Kind::LaunchLug { count, spacing, .. } | Kind::RailButton { count, spacing, .. } | Kind::Ring { count, spacing, .. } => {
                self.put("instancecount", count);
                self.put("instanceseparation", spacing);
            }
            _ => {}
        }
        if !c.is_airframe() && stage.is_none() {
            let (method, offset) = match c.anchor {
                Anchor::Top => ("top", c.offset),
                Anchor::Middle => ("middle", c.offset),
                Anchor::Bottom => ("bottom", c.offset),
                Anchor::Absolute => ("absolute", c.offset),
                // Only the airframe is stacked in OpenRocket.
                Anchor::After => {
                    let parts = &self.layout.parts;
                    let p = parts.iter().find(|p| p.part.id == c.id);
                    ("top", p.map_or(0.0, |p| p.x - p.parent.map_or(0.0, |i| parts[i].x)))
                }
            };
            self.line(&format!("<axialoffset method=\"{method}\">{offset}</axialoffset>"));
            self.line(&format!("<position type=\"{method}\">{offset}</position>"));
        } else if c.is_airframe() && (c.anchor != Anchor::After && (c.anchor, c.offset) != (Anchor::Top, 0.0) || c.offset != 0.0) {
            self.note(format!("OpenRocket joins the airframe nose to tail, so the position of '{}' was not kept", c.name));
        }
        for (kind, o) in [("mass", &c.mass_override), ("cg", &c.cg_override), ("cd", &c.cd_override)] {
            if let Some(v) = o.value {
                self.put(&format!("override{kind}"), v);
                self.put(&format!("overridesubcomponents{kind}"), o.with_children);
            }
        }
        if outside {
            let near = |f: &&(f64, &str)| (f.0 - c.roughness).abs();
            let best = FINISH.iter().min_by(|a, b| near(a).total_cmp(&near(b))).unwrap();
            self.put("finish", best.1);
        }
        let cloth = match &c.kind {
            Kind::Stage { .. } | Kind::Mass { .. } => None,
            Kind::Recovery { .. } => Some("surface"),
            Kind::ShockCord { .. } => Some("line"),
            _ => Some("bulk"),
        };
        // Packed parts give their size before their material.
        let packed = |r: f64| (c.length, r);
        let size = match c.kind {
            Kind::Recovery { radius, .. } | Kind::ShockCord { radius, .. } | Kind::Mass { radius, .. } => Some(packed(radius)),
            _ => None,
        };
        if let Some((l, r)) = size {
            self.put("packedlength", l);
            self.put("packedradius", r);
        }
        if let Kind::Recovery { device, .. } = &c.kind {
            self.put("cd", radius(device.cd));
        }
        if let Some(kind) = cloth {
            self.material("material", kind, &c.material, c.density);
        }

        match &c.kind {
            Kind::Stage { separation, per_config } => {
                if stage.is_some_and(|i| i > 0) {
                    self.separation(separation);
                    self.per_config("separationconfiguration", per_config, |w, s| w.separation(s));
                }
            }
            Kind::Transition(t) => {
                self.put("length", c.length);
                if t.filled { self.put("thickness", "filled") } else { self.put("thickness", t.thickness) }
                let (shape, has_param) = match t.shape {
                    NoseShape::Conical => ("conical", false),
                    NoseShape::Ogive => ("ogive", true),
                    NoseShape::Ellipsoid => ("ellipsoid", false),
                    NoseShape::Power => ("power", true),
                    NoseShape::Parabolic => ("parabolic", true),
                    NoseShape::Haack => ("haack", true),
                };
                self.put("shape", shape);
                self.put("shapeclipped", t.clipped);
                if has_param {
                    self.put("shapeparameter", t.param);
                }
                if !t.nose {
                    self.put("foreradius", radius(t.fore));
                }
                self.put("aftradius", radius(t.aft));
                if !t.nose {
                    self.shoulder("fore", &t.fore_shoulder);
                }
                self.shoulder("aft", &t.aft_shoulder);
            }
            Kind::BodyTube { radius: r, thickness, filled, mount } => {
                self.put("length", c.length);
                if *filled { self.put("thickness", "filled") } else { self.put("thickness", thickness) }
                self.put("radius", radius(*r));
                mount.iter().for_each(|m| self.mount(m));
            }
            Kind::InnerTube { radius, thickness, cluster, scale, rotation, mount } => {
                let (name, [x, y]) = self.arrangement(&c.name, cluster);
                let k = 2.0 * radius * scale;
                // A lone tube is written where it really is: OpenRocket only turns clusters.
                let (s, co) = rotation.sin_cos();
                let lone = cluster.len() == 1 && (x, y) != (0.0, 0.0);
                let ([x, y], turn) = if lone { ([x * co + y * s, y * co - x * s], 0.0) } else { ([x, y], *rotation) };
                self.put("length", c.length);
                self.put("radialposition", k * x.hypot(y));
                self.put("radialdirection", y.atan2(x).to_degrees());
                self.put("outerradius", radius);
                self.put("thickness", thickness);
                self.put("clusterconfiguration", name);
                self.put("clusterscale", scale);
                self.put("clusterrotation", turn.to_degrees());
                mount.iter().for_each(|m| self.mount(m));
            }
            Kind::Fins(f) => {
                self.put("thickness", f.thickness);
                self.put("crosssection", match f.section {
                    FinSection::Square => "square",
                    FinSection::Rounded => "rounded",
                    FinSection::Airfoil => "airfoil",
                });
                self.put("cant", f.cant.to_degrees());
                if f.tab_length > 0.0 && f.tab_height > 0.0 {
                    self.put("tabheight", f.tab_height);
                    self.put("tablength", f.tab_length);
                    self.line(&format!("<tabposition relativeto=\"front\">{}</tabposition>", f.tab_offset));
                }
                self.put("filletradius", f.fillet_radius);
                self.material("filletmaterial", "bulk", "Fillet", f.fillet_density);
                match &f.planform {
                    Planform::Trapezoid { root, tip, sweep, height } => {
                        self.put("rootchord", root);
                        self.put("tipchord", tip);
                        self.put("sweeplength", sweep);
                        self.put("height", height);
                    }
                    Planform::Elliptical { root, height } => {
                        self.put("rootchord", root);
                        self.put("height", height);
                    }
                    Planform::Freeform { points } => {
                        self.open("finpoints");
                        points.iter().for_each(|p| self.line(&format!("<point x=\"{}\" y=\"{}\"/>", p[0], p[1])));
                        self.close("finpoints");
                    }
                }
            }
            Kind::LaunchLug { radius, thickness, .. } => {
                self.put("radius", radius);
                self.put("length", c.length);
                self.put("thickness", thickness);
            }
            Kind::RailButton { outer, inner, height, base, flange, .. } => {
                self.put("outerdiameter", outer);
                self.put("innerdiameter", inner);
                self.put("height", height);
                self.put("baseheight", base);
                self.put("flangeheight", flange);
            }
            Kind::Ring { kind, outer, inner, thickness, .. } => {
                self.put("length", c.length);
                self.put("outerradius", radius(*outer));
                match kind {
                    RingKind::CenteringRing => self.put("innerradius", radius(*inner)),
                    RingKind::Bulkhead => {}
                    RingKind::EngineBlock | RingKind::Coupler => self.put("thickness", thickness),
                }
            }
            Kind::Recovery { device, .. } => {
                self.deployment(&device.deploy);
                self.per_config("deploymentconfiguration", &device.per_config, |w, d| w.deployment(d));
                match device.canopy {
                    Canopy::Parachute { diameter, lines, line_length, line_density } => {
                        self.put("diameter", diameter);
                        self.put("linecount", lines);
                        self.put("linelength", line_length);
                        self.material("linematerial", "line", "Shroud line", line_density);
                    }
                    Canopy::Streamer { length, width } => {
                        self.put("striplength", length);
                        self.put("stripwidth", width);
                    }
                }
            }
            Kind::ShockCord { cord_length, .. } => self.put("cordlength", cord_length),
            Kind::Mass { mass, .. } => {
                self.put("mass", mass);
                self.put("masscomponenttype", "masscomponent");
            }
        }
        if !c.children.is_empty() {
            self.open("subcomponents");
            c.children.iter().for_each(|c| self.component(c, None));
            self.close("subcomponents");
        }
        self.close(tag);
    }

    fn sim(&mut self, s: &Sim) {
        let c = &s.conditions;
        self.open("simulation status=\"notsimulated\"");
        self.text("name", &s.name);
        self.put("simulator", "RK4Simulator");
        self.put("calculator", "BarrowmanCalculator");
        self.open("conditions");
        self.put("configid", uuid(&s.config));
        self.put("launchrodlength", c.rod_length);
        self.put("launchintowind", c.into_wind);
        self.put("launchrodangle", c.rod_angle);
        self.put("launchroddirection", c.rod_direction);
        self.put("windaverage", c.wind_speed);
        self.put("windturbulence", if c.wind_speed > 0.0 { c.wind_deviation / c.wind_speed } else { 0.0 });
        self.put("winddirection", c.wind_direction.to_radians());
        self.put("launchaltitude", c.altitude);
        self.put("launchlatitude", c.latitude);
        self.put("launchlongitude", 0.0);
        self.put("geodeticmethod", if c.coriolis { "spherical" } else { "flat" });
        if c.temperature.is_none() && c.pressure.is_none() {
            self.line("<atmosphere model=\"isa\"/>");
        } else {
            let site = Atmosphere::new(0.0, 288.15, 101_325.0).at(c.altitude);
            self.open("atmosphere model=\"extendedisa\"");
            self.put("basetemperature", c.temperature.unwrap_or(site.temperature));
            self.put("basepressure", c.pressure.unwrap_or(site.pressure));
            self.close("atmosphere");
        }
        self.put("timestep", c.time_step);
        self.close("conditions");
        self.close("simulation");
    }
}

/// Write a design. `designs` holds the thrust curves of the motors designed here, by key.
pub fn save(rocket: &Rocket, designs: &BTreeMap<String, ThrustCurve>, sims: &[Sim]) -> Result<Export, String> {
    let mut w = Writer {
        out: "<?xml version='1.0' encoding='utf-8'?>\n".into(),
        depth: 0,
        layout: Layout::new(rocket),
        configs: &rocket.configs,
        curves: rocket.motors.iter().chain(designs).map(|(k, c)| (k.as_str(), c)).collect(),
        used: BTreeMap::new(),
        notes: vec![],
    };
    w.open(&format!("openrocket version=\"1.8\" creator=\"RocketCraft {}\"", env!("CARGO_PKG_VERSION")));
    w.open("rocket");
    w.text("name", &rocket.name);
    for (i, c) in rocket.configs.iter().enumerate() {
        let default = if i == 0 { " default=\"true\"" } else { "" };
        w.open(&format!("motorconfiguration configid=\"{}\"{default}", uuid(&c.id)));
        if !c.name.is_empty() {
            w.text("name", &c.name);
        }
        for (n, on) in rocket.active_stages(&c.id).iter().enumerate() {
            w.line(&format!("<stage number=\"{n}\" active=\"{on}\"/>"));
        }
        w.close("motorconfiguration");
    }
    match rocket.reference {
        Reference::Maximum => w.put("referencetype", "maximum"),
        Reference::Nose => w.put("referencetype", "nosecone"),
        Reference::Custom(d) => {
            w.put("referencetype", "custom");
            w.put("customreference", d);
        }
    }
    w.open("subcomponents");
    rocket.stages.iter().enumerate().for_each(|(i, s)| w.component(s, Some(i)));
    w.close("subcomponents");
    w.close("rocket");
    w.open("simulations");
    sims.iter().for_each(|s| w.sim(s));
    w.close("simulations");
    w.close("openrocket");
    if rocket.perfect_finish {
        w.note("The perfect finish setting was not kept".into());
    }

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut file = |name: &str, text: &str| -> Result<(), String> {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())
    };
    file("rocket.ork", &w.out)?;
    for (digest, c) in &w.used {
        file(&format!("thrustcurves/{digest}.rse"), &c.to_rse())?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
    Ok(Export { bytes, notes: w.notes, motors: w.used.values().map(|c| c.name.clone()).collect() })
}
