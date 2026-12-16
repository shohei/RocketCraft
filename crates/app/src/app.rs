//! Application state, commands and file handling.
use crate::doc::{Doc, MotorPart, Space};
use crate::update::{self, Updater};
use crate::{chrome, theme, ui_flight, ui_motor, ui_rocket};
use eframe::egui::{self, Key, Modifiers};
use rc_flight::project::{Design, Project, Sim};
use rc_flight::static_test::StaticTest;
use rc_flight::*;
use rc_motor::{ric, Grain, Motor};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct App {
    pub docs: Vec<Doc>,
    pub current: usize,
    pub tab: [usize; 3],
    pub search: Option<String>,
    /// Message, whether it is a problem, and when it disappears.
    pub toast: Option<(String, bool, f64)>,
    pub closing: Option<usize>,
    /// The app icon, while the About window is open.
    pub about: Option<egui::TextureHandle>,
    pub updater: Updater,
    quit: bool,
    shot: Option<(PathBuf, u32)>,
}

pub struct Cmd {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub tip: &'static str,
    pub run: fn(&mut App),
}

const fn cmd(id: &'static str, label: &'static str, icon: &'static str, tip: &'static str, run: fn(&mut App)) -> Cmd {
    Cmd { id, label, icon, tip, run }
}

pub struct Group(pub &'static str, pub &'static [Cmd]);
pub struct Tab(pub &'static str, pub &'static [Group]);

pub fn ribbon(space: Space) -> &'static [Tab] {
    match space {
        Space::Motor => MOTOR,
        Space::Rocket => ROCKET,
        Space::Flight => FLIGHT,
    }
}

const SAVE_ENG: Cmd = cmd("motor.eng", "Save .eng", "export",
    "Export a RASP thrust curve for OpenRocket and other programs. It includes the case size and mass.", App::export_eng);

static MOTOR: &[Tab] = &[
    Tab("Design", &[
        Group("Motor", &[
            cmd("motor.new", "New Motor", "new", "Add a motor design to this project.", |a| a.add_motor(Motor::example())),
            cmd("motor.import", "Open .ric", "import", "Open an openMotor design.", |a| a.pick("openMotor design", &["ric"])),
        ]),
        Group("Grains", &[
            cmd("grain.add", "Add Grain", "add-grain", "Add a grain behind the selected one, with the same size.", App::add_grain),
            cmd("grain.up", "Move Forward", "up", "Move the selected grain towards the bulkhead.", |a| a.move_grain(-1)),
            cmd("grain.down", "Move Aft", "down", "Move the selected grain towards the nozzle.", |a| a.move_grain(1)),
            cmd("grain.delete", "Delete Grain", "delete", "Remove the selected grain.", App::delete_grain),
        ]),
        Group("Edit", &[
            cmd("motor.nozzle", "Nozzle", "nozzle", "Throat, exit and losses.", |a| a.doc().part = MotorPart::Nozzle),
            cmd("motor.propellant", "Propellant", "propellant", "Density and burn-rate ranges.", |a| a.doc().part = MotorPart::Propellant),
            cmd("motor.case", "Case", "case", "Hardware size and mass, used in flight.", |a| a.doc().part = MotorPart::Case),
            cmd("motor.limits", "Limits", "limits", "Safety limits and simulation settings.", |a| a.doc().part = MotorPart::Limits),
        ]),
        Group("Rocket", &[cmd("motor.install", "Use in Rocket", "install",
            "Put this motor in the rocket and fly it. Later motor edits update the flight by themselves.", App::install)]),
        Group("Export", &[SAVE_ENG]),
    ]),
    Tab("Manage", &[
        Group("Motor", &[
            cmd("motor.copy", "Duplicate", "copy", "Copy this motor design.", App::copy_motor),
            cmd("motor.delete", "Delete", "delete", "Remove this motor design.", App::delete_motor),
        ]),
        Group("Export", &[
            cmd("motor.ric", "Save .ric", "export", "Save for openMotor.", App::export_ric),
            SAVE_ENG,
            cmd("motor.csv", "Burn CSV", "export", "Save every simulated channel.", App::export_burn),
        ]),
    ]),
    Tab("Static Test", &[
        Group("Measurement", &[
            cmd("test.open", "Open Test CSV", "import",
                "Load thrust recorded on a test stand, and compare it with this motor.", |a| a.pick("Static test", &["csv", "txt"])),
            cmd("test.show", "Compare", "limits", "Show the measured and simulated numbers side by side.", App::show_test),
            cmd("test.delete", "Remove", "delete", "Remove the static test from this motor.", App::delete_test),
        ]),
        Group("Rocket", &[cmd("test.fly", "Fly Measured", "install",
            "Put this motor in the rocket and fly it on the measured thrust.", App::fly_test)]),
        Group("Export", &[cmd("test.eng", "Save Measured .eng", "export",
            "Export the measured thrust as a RASP curve, with the propellant mass and case of this design.", App::export_test)]),
    ]),
];

static ROCKET: &[Tab] = &[
    Tab("Design", &[
        Group("Rocket", &[
            cmd("rocket.import", "Open .ork", "import",
                "Open an OpenRocket design. The motors designed here are kept.", |a| a.pick("OpenRocket design", &["ork"])),
            cmd("rocket.export", "Save .ork", "export",
                "Export the rocket, its motors and flights for OpenRocket.", App::export_ork),
        ]),
        Group("Airframe", &[
            cmd("rocket.stage", "Stage", "stage", "Add a booster stage at the bottom.", App::add_stage),
            cmd("rocket.nose", "Nose Cone", "nose", "Add a nose cone.", |a| a.add_part("nose")),
            cmd("rocket.tube", "Body Tube", "tube", "Add a body tube.", |a| a.add_part("tube")),
            cmd("rocket.transition", "Transition", "transition", "Add a shoulder or boat-tail.", |a| a.add_part("transition")),
        ]),
        Group("Outside", &[
            cmd("rocket.fins", "Fins", "fins", "Add fins to the selected tube.", |a| a.add_part("fins")),
            cmd("rocket.lug", "Launch Lug", "lug", "Add a launch lug.", |a| a.add_part("lug")),
            cmd("rocket.button", "Rail Button", "button", "Add rail buttons.", |a| a.add_part("button")),
        ]),
        Group("Inside", &[
            cmd("rocket.inner", "Motor Mount", "inner", "Add an inner tube that holds a motor.", |a| a.add_part("inner")),
            cmd("rocket.ring", "Ring", "ring", "Add a centering ring.", |a| a.add_part("ring")),
            cmd("rocket.mass", "Mass", "mass", "Add a payload, battery or ballast.", |a| a.add_part("mass")),
            cmd("rocket.cord", "Shock Cord", "cord", "Add a shock cord.", |a| a.add_part("cord")),
        ]),
        Group("Recovery", &[
            cmd("rocket.chute", "Parachute", "chute", "Add a parachute.", |a| a.add_part("chute")),
            cmd("rocket.streamer", "Streamer", "wind", "Add a streamer.", |a| a.add_part("streamer")),
        ]),
        Group("Arrange", &[
            cmd("rocket.up", "Move Up", "up", "Move the selected part before its neighbour.", |a| a.move_part(-1)),
            cmd("rocket.down", "Move Down", "down", "Move the selected part after its neighbour.", |a| a.move_part(1)),
            cmd("rocket.copy", "Duplicate", "copy", "Copy the selected part and its contents.", App::copy_part),
            cmd("rocket.delete", "Delete", "delete", "Remove the selected part and its contents.", App::delete_part),
        ]),
    ]),
    Tab("Motors", &[
        Group("Motors", &[
            cmd("rocket.curve", "Load .eng / .rse", "import", "Load commercial thrust curves.", |a| a.pick("Thrust curve", &["eng", "rse"])),
            cmd("rocket.design", "Design Motor", "motor", "Go to the motor workspace.", |a| a.doc().space = Space::Motor),
        ]),
        Group("Flight Configuration", &[
            cmd("config.add", "Add", "config", "Copy this flight configuration.", App::add_config),
            cmd("config.delete", "Delete", "delete", "Remove this flight configuration.", App::delete_config),
        ]),
    ]),
];

static FLIGHT: &[Tab] = &[Tab("Simulate", &[
    Group("Flights", &[
        cmd("sim.add", "New Flight", "flight", "Add a flight with the same launch conditions.", App::add_sim),
        cmd("sim.delete", "Delete", "delete", "Remove this flight.", App::delete_sim),
    ]),
    Group("Results", &[
        cmd("sim.plot", "Plots", "plot", "Show graphs of the flight.", |a| a.doc().path3d = false),
        cmd("sim.path", "3D Path", "path3d", "Show the flight path in 3D.", |a| a.doc().path3d = true),
    ]),
    Group("Export", &[cmd("sim.csv", "Flight CSV", "export", "Save the flight data.", App::export_flight)]),
])];

pub static FILE: &[Cmd] = &[
    cmd("file.new", "New", "new", "Start an empty project.", |a| a.open_doc(Doc::new("Untitled", Project::default()))),
    cmd("file.example", "Open Example", "rocket", "A motor and the rocket it flies in.", |a| a.open_doc(Doc::new("Example", Project::example()))),
    cmd("file.open", "Open...", "open", "Open a project, .ric, .ork, .eng, .rse or static test .csv file.",
        |a| a.pick("Motor, rocket or project", &["rcraft", "ric", "ork", "eng", "rse", "csv"])),
    cmd("file.save", "Save", "save", "Save the project.", |a| { a.save(false); }),
    cmd("file.saveas", "Save As...", "save", "Save the project under a new name.", |a| { a.save(true); }),
    cmd("file.update", "Check for Updates...", "import", "Look for a newer version of RocketCraft.", |a| a.updater.check()),
];

impl App {
    pub fn new(files: &[String]) -> App {
        let mut app = App {
            docs: vec![Doc::new("Example", Project::example())],
            current: 0,
            tab: [0; 3],
            search: None,
            toast: None,
            closing: None,
            about: None,
            updater: Updater::default(),
            quit: false,
            shot: None,
        };
        let mut files = files.iter();
        while let Some(f) = files.next() {
            match f.as_str() {
                "--screenshot" => app.shot = files.next().map(|p| (p.into(), 0)),
                "--workspace" => {
                    let w = files.next().map_or("", |s| s);
                    if let Some(s) = Space::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(w)) {
                        app.doc().space = s;
                    }
                }
                "--time" => app.doc().time = files.next().and_then(|t| t.parse().ok()),
                "--path" => app.doc().path3d = true,
                f => app.open(Path::new(f)),
            }
        }
        app
    }

    pub fn doc(&mut self) -> &mut Doc {
        &mut self.docs[self.current]
    }

    pub fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.toast = Some((text.into(), bad, f64::NAN));
    }

    pub fn open_doc(&mut self, d: Doc) {
        self.docs.push(d);
        self.current = self.docs.len() - 1;
    }

    // ---- files ----

    pub fn pick(&mut self, what: &str, ext: &[&str]) {
        if let Some(p) = rfd::FileDialog::new().add_filter(what, ext).pick_file() {
            self.open(&p);
        }
    }

    pub fn open(&mut self, path: &Path) {
        if let Err(e) = self.try_open(path) {
            let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            self.say(format!("{file}: {e}"), true);
        }
    }

    fn try_open(&mut self, path: &Path) -> Result<(), String> {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let read = || std::fs::read(path).map_err(|e| e.to_string());
        match ext.as_str() {
            "rcraft" => {
                if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(path)) {
                    self.current = i;
                } else {
                    self.open_doc(Doc::load(path)?);
                }
            }
            "ric" => {
                let text = String::from_utf8_lossy(&read()?).into_owned();
                let m = ric::parse(&text, &stem)?;
                self.add_motor(m);
                self.say(format!("Opened motor {stem}. 'Use in Rocket' flies it."), false);
            }
            "ork" => {
                let import = ork::load(&read()?)?;
                let notes = import.notes.join("\n");
                let d = self.doc();
                d.mark(format!("Open {stem}.ork"), "import");
                d.project.take_rocket(import);
                d.space = Space::Rocket;
                d.component = None;
                d.sim = 0;
                d.hidden.clear();
                d.config = d.project.rocket.configs[0].id.clone();
                d.views.iter_mut().for_each(|v| v.moved = false);
                if notes.is_empty() {
                    self.say(format!("Opened {stem}"), false);
                } else {
                    self.say(notes, true);
                }
            }
            "eng" | "rse" => {
                let text = String::from_utf8_lossy(&read()?).into_owned();
                let curves = if ext == "eng" { ThrustCurve::parse_eng(&text)? } else { ThrustCurve::parse_rse(&text)? };
                let n = curves.len();
                let d = self.doc();
                d.mark("Load thrust curves", "import");
                for c in curves {
                    d.project.rocket.motors.insert(format!("{} {}", c.manufacturer, c.name), c);
                }
                self.say(format!("Loaded {n} thrust curve(s). Choose one in a motor mount."), false);
            }
            "csv" | "txt" => {
                let mut test = StaticTest::parse(&String::from_utf8_lossy(&read()?), &stem)?;
                let d = self.doc();
                let x = d.project.designs.get_mut(d.design).ok_or("Add the motor that was tested first")?;
                test.fly = x.test.as_ref().is_some_and(|t| t.fly);
                x.test = Some(test);
                let name = x.motor.name.clone();
                d.mark(format!("Open static test {stem}"), "import");
                d.space = Space::Motor;
                self.show_test();
                self.say(format!("Static test of {name} loaded. 'Fly Measured' uses it in the rocket."), false);
            }
            _ => return Err("RocketCraft opens .rcraft, .ric, .ork, .eng, .rse and static test .csv files".into()),
        }
        Ok(())
    }

    pub fn save(&mut self, choose: bool) -> bool {
        let d = self.doc();
        let path = match (&d.path, choose) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("RocketCraft project", &["rcraft"])
                .set_file_name(format!("{}.rcraft", d.name))
                .save_file(),
        };
        let Some(path) = path else { return false };
        match d.save(&path) {
            Ok(()) => {
                self.say("Saved", false);
                true
            }
            Err(e) => {
                self.say(e, true);
                false
            }
        }
    }

    /// Ask where to write, and report how it went. True once the file exists.
    fn export(&mut self, ext: &str, name: &str, data: Result<impl AsRef<[u8]>, String>) -> bool {
        let data = match data {
            Ok(d) => d,
            Err(e) => {
                self.say(e, true);
                return false;
            }
        };
        let file = format!("{}.{ext}", name.replace(['/', '\\', ':'], "-"));
        if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(file).save_file() {
            match std::fs::write(&p, data) {
                Ok(()) => {
                    self.say(format!("Wrote {}", p.display()), false);
                    return true;
                }
                Err(e) => self.say(format!("Cannot write the file: {e}"), true),
            }
        }
        false
    }

    fn with_burn(&mut self, ext: &str, f: impl Fn(&rc_flight::project::Burn) -> Result<String, String>) {
        let d = self.doc();
        if d.stale() {
            return self.say("Still simulating. Try again in a moment.", true);
        }
        let Some(b) = d.burn().cloned() else { return self.say("There is no motor to export", true) };
        self.export(ext, &b.motor.name, f(&b));
    }
    fn export_ric(&mut self) {
        self.with_burn("ric", |b| Ok(ric::write(&b.motor)));
    }
    fn export_eng(&mut self) {
        self.with_burn("eng", |b| b.theory.as_ref().map(|c| c.to_eng()).map_err(Clone::clone));
    }
    fn export_burn(&mut self) {
        self.with_burn("csv", |b| Ok(b.result.csv()));
    }
    fn export_test(&mut self) {
        let none = || "This motor has no static test. Open its CSV file first.".to_string();
        self.with_burn("eng", |b| b.measured.clone().ok_or_else(none)?.map(|c| c.to_eng()));
    }
    fn export_ork(&mut self) {
        let d = self.doc();
        if d.stale() {
            return self.say("Still simulating. Try again in a moment.", true);
        }
        let (name, curves) = (d.project.rocket.name.clone(), d.curves());
        match ork_save::save(&d.project.rocket, &curves, &d.project.sims) {
            Err(e) => self.say(e, true),
            Ok(e) => {
                if self.export("ork", &name, Ok(e.bytes)) && !(e.notes.is_empty() && e.motors.is_empty()) {
                    let mut text = vec!["Wrote the OpenRocket design.".to_string()];
                    if !e.motors.is_empty() {
                        text.push(format!(
                            "OpenRocket 24.12 and earlier do not read thrust curves from .ork files: also give it the .eng file of {}.",
                            e.motors.join(", ")
                        ));
                    }
                    text.extend(e.notes);
                    self.say(text.join("\n"), true);
                }
            }
        }
    }
    fn export_flight(&mut self) {
        let d = self.doc();
        if d.stale() {
            return self.say("Still simulating. Try again in a moment.", true);
        }
        let name = d.project.sims.get(d.sim).map_or("flight".into(), |s| s.name.clone());
        match d.flight().cloned() {
            Some(f) => {
                self.export("csv", &name, f.map(|f| f.csv()));
            }
            None => self.say("There is no flight to export", true),
        }
    }

    // ---- static tests ----

    pub fn show_test(&mut self) {
        let d = self.doc();
        d.part = MotorPart::Test;
        d.motor_plot = 0;
    }
    fn delete_test(&mut self) {
        if self.design().is_some_and(|x| x.test.take().is_some()) {
            self.doc().mark("Remove static test", "delete");
        } else {
            self.say("This motor has no static test", true);
        }
    }
    fn fly_test(&mut self) {
        match self.design().and_then(|x| x.test.as_mut()) {
            None => self.say("This motor has no static test. Open its CSV file first.", true),
            Some(t) => {
                t.fly = true;
                self.install();
            }
        }
    }

    // ---- motors ----

    pub fn add_motor(&mut self, m: Motor) {
        let d = self.doc();
        d.mark(format!("Add motor {}", m.name), "motor");
        d.project.add_design(m);
        d.design = d.project.designs.len() - 1;
        d.part = MotorPart::Grain(0);
        d.space = Space::Motor;
        d.time = None;
        d.views[0].moved = false;
    }

    fn design(&mut self) -> Option<&mut Design> {
        let d = self.doc();
        let i = d.design;
        d.project.designs.get_mut(i)
    }

    fn add_grain(&mut self) {
        let at = if let MotorPart::Grain(i) = self.doc().part { i } else { usize::MAX };
        let Some(x) = self.design() else { return self.say("Add a motor first", true) };
        let m = &mut x.motor;
        let at = at.min(m.grains.len().saturating_sub(1));
        let g = m.grains.get(at).cloned().unwrap_or_else(|| Motor::example().grains.remove(0));
        // The case grows with the grain stack.
        if !m.grains.is_empty() {
            m.hardware.case_length += g.length;
        }
        let to = (at + 1).min(m.grains.len());
        m.grains.insert(to, g);
        let d = self.doc();
        d.part = MotorPart::Grain(to);
        d.mark("Add grain", "add-grain");
    }

    fn move_grain(&mut self, by: isize) {
        let MotorPart::Grain(i) = self.doc().part else { return self.say("Select a grain first", true) };
        let Some(x) = self.design() else { return };
        let j = i as isize + by;
        if j < 0 || j as usize >= x.motor.grains.len() {
            return;
        }
        x.motor.grains.swap(i, j as usize);
        let d = self.doc();
        d.part = MotorPart::Grain(j as usize);
        d.mark("Move grain", "grain");
    }

    fn delete_grain(&mut self) {
        let MotorPart::Grain(i) = self.doc().part else { return self.say("Select a grain first", true) };
        let Some(x) = self.design() else { return };
        if i < x.motor.grains.len() {
            let g = x.motor.grains.remove(i);
            if !x.motor.grains.is_empty() {
                x.motor.hardware.case_length = (x.motor.hardware.case_length - g.length).max(0.001);
            }
            self.doc().mark("Delete grain", "delete");
        }
    }

    fn copy_motor(&mut self) {
        if let Some(x) = self.design() {
            let (mut m, test) = (x.motor.clone(), x.test.clone());
            m.name += " copy";
            self.add_motor(m);
            self.design().unwrap().test = test;
        }
    }

    fn delete_motor(&mut self) {
        let Some(x) = self.design() else { return };
        let (key, name) = (x.key(), x.motor.name.clone());
        let d = self.doc();
        d.project.designs.remove(d.design);
        // Mounts must not point at a design that no longer exists.
        for s in &mut d.project.rocket.stages {
            s.walk_mut(&mut |c| {
                if let Some(Some(m)) = c.mount_slot() {
                    m.motors.retain(|_, v| v.motor != key);
                }
            });
        }
        d.mark(format!("Delete motor {name}"), "delete");
    }

    /// The bridge between the two halves: link the motor to a mount and go flying.
    pub fn install(&mut self) {
        let d = self.doc();
        let Some(x) = d.project.designs.get(d.design) else { return self.say("Add a motor first", true) };
        let (key, name, dia) = (x.key(), x.motor.name.clone(), x.motor.hardware.case_diameter);
        let measured = x.test.as_ref().is_some_and(|t| t.fly);
        let estimate = x.motor.hardware.has_estimated_mass().then_some(x.motor.hardware.mass);
        let chosen = d.component.filter(|c| d.project.rocket.find(*c).is_some_and(|c| c.mount().is_some()));
        let Some(mount) = chosen.or_else(|| d.project.suggest_mount(dia)) else {
            return self.say("The rocket has no motor mount. Add one in the Rocket workspace.", true);
        };
        let config = d.project.sims.get(d.sim).map_or(d.config.clone(), |s| s.config.clone());
        d.project.install(&key, mount, &config);
        // Results saved by OpenRocket belong to the previous motor.
        d.project.sims.iter_mut().filter(|s| s.config == config).for_each(|s| s.saved = None);
        d.config = config;
        d.mark(format!("Install {name}"), "install");
        d.space = Space::Flight;
        d.time = None;
        let place = d.project.rocket.find(mount).map_or(String::new(), |c| c.name.clone());
        match estimate {
            Some(kg) => self.say(
                format!("{name} is in '{place}' with an estimated case mass of {:.0} g. Enter the measured mass under Motor > Case.", kg * 1e3),
                true,
            ),
            None if measured => self.say(format!("{name} is in '{place}' and flies on its measured thrust."), false),
            None => self.say(format!("{name} is in '{place}'. Motor edits now update this flight."), false),
        }
    }

    // ---- rocket ----

    fn add_stage(&mut self) {
        let d = self.doc();
        let r = &mut d.project.rocket;
        let (id, tube) = (r.fresh_id(), r.fresh_id());
        let mut s = Component::new(id, "Booster", Kind::Stage { separation: Separation::default(), per_config: BTreeMap::new() }, 0.0);
        s.children.push(
            Component::new(tube, "Booster tube", Kind::BodyTube { radius: None, thickness: 0.0015, filled: false, mount: None }, 0.3)
                .at(Anchor::After, 0.0),
        );
        r.stages.push(s);
        d.component = Some(tube);
        d.mark("Add stage", "stage");
    }

    fn add_part(&mut self, what: &str) {
        let d = self.doc();
        let airframe = matches!(what, "nose" | "tube" | "transition");
        let Some(target) = insertion_point(&d.project.rocket, d.component, airframe, what == "nose") else {
            return self.say("Add a body tube first", true);
        };
        let radius = {
            let l = Layout::new(&d.project.rocket);
            let host = if airframe { None } else { l.parts.iter().find(|p| p.part.id == target.0) };
            host.map_or(0.025, |p| if p.inner > 0.0 { p.inner } else { p.fore })
        };
        let id = d.project.rocket.fresh_id();
        let (c, icon) = new_part(what, id, radius);
        let label = format!("Add {}", c.type_name().to_lowercase());
        d.project.rocket.edit(target.0, |p| p.children.insert(target.1.min(p.children.len()), c));
        d.component = Some(id);
        d.mark(label, icon);
    }

    fn move_part(&mut self, by: isize) {
        let d = self.doc();
        let Some(id) = d.component else { return self.say("Select a part first", true) };
        if let Some((list, i)) = d.project.rocket.siblings(id) {
            let j = i as isize + by;
            if j >= 0 && (j as usize) < list.len() {
                list.swap(i, j as usize);
                d.mark("Move part", "up");
            }
        }
    }

    fn copy_part(&mut self) {
        let d = self.doc();
        let Some(mut c) = d.component.and_then(|id| d.project.rocket.find(id)).cloned() else {
            return self.say("Select a part first", true);
        };
        let old = c.id;
        c.walk_mut(&mut |c| c.id = d.project.rocket.fresh_id());
        let (id, name) = (c.id, c.name.clone());
        if let Some((list, i)) = d.project.rocket.siblings(old) {
            list.insert(i + 1, c);
        }
        d.component = Some(id);
        d.mark(format!("Duplicate {name}"), "copy");
    }

    fn delete_part(&mut self) {
        let d = self.doc();
        let Some(id) = d.component else { return self.say("Select a part first", true) };
        if d.project.rocket.stages.len() == 1 && d.project.rocket.stages[0].id == id {
            return self.say("A rocket needs at least one stage", true);
        }
        if let Some(s) = d.project.rocket.stages.iter().position(|s| s.id == id) {
            for c in &mut d.project.rocket.configs {
                if s < c.stages.len() {
                    c.stages.remove(s);
                }
            }
        }
        if let Some((list, i)) = d.project.rocket.siblings(id) {
            let c = list.remove(i);
            d.mark(format!("Delete {}", c.name), "delete");
        }
        d.component = None;
    }

    fn add_config(&mut self) {
        let d = self.doc();
        let from = d.config.clone();
        let id = format!("config-{}", d.project.fresh());
        let Some(mut c) = d.project.rocket.configs.iter().find(|c| c.id == from).cloned() else { return };
        c.id = id.clone();
        c.name = format!("{} copy", c.name).trim_start().into();
        d.project.rocket.configs.push(c);
        // Motors, deployment and separation settings belong to the configuration.
        for s in &mut d.project.rocket.stages {
            s.walk_mut(&mut |c| {
                fn copy<T: Clone>(m: &mut BTreeMap<String, T>, from: &str, to: &str) {
                    if let Some(v) = m.get(from).cloned() {
                        m.insert(to.into(), v);
                    }
                }
                match &mut c.kind {
                    Kind::Stage { per_config, .. } => copy(per_config, &from, &id),
                    Kind::Recovery { device, .. } => copy(&mut device.per_config, &from, &id),
                    _ => {}
                }
                if let Some(Some(m)) = c.mount_slot() {
                    copy(&mut m.motors, &from, &id);
                }
            });
        }
        d.config = id;
        d.mark("Add configuration", "config");
    }

    fn delete_config(&mut self) {
        let d = self.doc();
        if d.project.rocket.configs.len() < 2 {
            return self.say("A rocket needs at least one flight configuration", true);
        }
        let gone = std::mem::take(&mut d.config);
        d.project.rocket.configs.retain(|c| c.id != gone);
        let first = d.project.rocket.configs[0].id.clone();
        d.project.sims.iter_mut().filter(|s| s.config == gone).for_each(|s| s.config = first.clone());
        d.config = first;
        d.mark("Delete configuration", "delete");
    }

    // ---- flights ----

    fn add_sim(&mut self) {
        let d = self.doc();
        let id = d.project.fresh();
        let (conditions, config) =
            d.project.sims.get(d.sim).map_or((Conditions::default(), d.config.clone()), |s| (s.conditions.clone(), s.config.clone()));
        let name = format!("Flight {}", d.project.sims.len() + 1);
        d.project.sims.push(Sim { id, name, config, conditions, saved: None });
        d.sim = d.project.sims.len() - 1;
        d.mark("Add flight", "flight");
    }

    fn delete_sim(&mut self) {
        let d = self.doc();
        if d.sim < d.project.sims.len() {
            d.project.sims.remove(d.sim);
            d.mark("Delete flight", "delete");
        }
    }

    // ---- frame ----

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let run = |id: &str| FILE.iter().find(|c| c.id == id).map(|c| c.run);
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            run("file.saveas").map(|f| f(self));
        }
        for (k, id) in [(Key::S, "file.save"), (Key::O, "file.open"), (Key::N, "file.new")] {
            if hit(Modifiers::COMMAND, k) {
                run(id).map(|f| f(self));
            }
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
            let d = self.doc();
            d.go(d.at + 1);
        } else if hit(Modifiers::COMMAND, Key::Z) {
            let d = self.doc();
            d.go(d.at.saturating_sub(1));
        }
        for (k, s) in [(Key::Num1, Space::Motor), (Key::Num2, Space::Rocket), (Key::Num3, Space::Flight)] {
            if hit(Modifiers::NONE, k) {
                self.doc().space = s;
            }
        }
        if self.search.is_none() && hit(Modifiers::NONE, Key::S) {
            self.search = Some(String::new());
        }
        if hit(Modifiers::NONE, Key::Space) {
            let d = self.doc();
            d.playing = !d.playing && d.duration() > 0.0;
        }
        if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
            match self.doc().space {
                Space::Motor => self.delete_grain(),
                Space::Rocket => self.delete_part(),
                Space::Flight => {}
            }
        }
    }

    pub fn frame(&mut self, ctx: &egui::Context) {
        self.shortcuts(ctx);
        update::tick(self, ctx);
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for p in dropped.into_iter().filter_map(|f| f.path) {
            self.open(&p);
        }
        self.doc().update(ctx);
        self.advance(ctx);

        chrome::title_bar(self, ctx);
        chrome::history_bar(self, ctx);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
            let full = ui.max_rect();
            let body = chrome::ribbon_bar(self, ui, full);
            let space = self.doc().space;
            let (left, right) = (250.0, 290.0);
            let m = 8.0;
            let browser = egui::Rect::from_min_size(body.min + egui::vec2(m, m), egui::vec2(left, body.height() - 2.0 * m));
            let inspector = egui::Rect::from_min_max(egui::pos2(body.right() - right - m, body.top() + m), body.max - egui::vec2(m, m));
            let stage = egui::Rect::from_min_max(
                egui::pos2(browser.right() + m, body.top() + m),
                egui::pos2(inspector.left() - m, body.bottom() - m),
            );
            // The stage goes first so that the panels lie on top of its grid.
            match space {
                Space::Motor => ui_motor::stage(self, ui, body, stage),
                Space::Rocket => ui_rocket::stage(self, ui, body, stage),
                Space::Flight => ui_flight::stage(self, ui, body, stage),
            }
            chrome::floating(ui, browser, "browser", |ui| match space {
                Space::Motor => ui_motor::browser(self, ui),
                Space::Rocket => ui_rocket::browser(self, ui),
                Space::Flight => ui_flight::browser(self, ui),
            });
            chrome::floating(ui, inspector, "inspector", |ui| match space {
                Space::Motor => ui_motor::inspector(self, ui),
                Space::Rocket => ui_rocket::inspector(self, ui),
                Space::Flight => ui_flight::inspector(self, ui),
            });
        });
        chrome::overlays(self, ctx);

        let editing = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
        self.doc().commit(editing);
        if self.doc().stale() {
            ctx.request_repaint();
        }
        self.window_close(ctx);
        self.screenshot(ctx);
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        let d = self.doc();
        let end = d.duration();
        if !d.playing || end <= 0.0 {
            d.playing = false;
            return;
        }
        // A burn plays in four seconds, a flight in ten.
        let rate = end / if d.space == Space::Motor { 4.0 } else { 10.0 };
        let t = d.time.unwrap_or(0.0) + dt * rate;
        d.playing = t < end;
        d.time = Some(t.min(end));
        ctx.request_repaint();
    }

    fn window_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            if let Some(i) = self.docs.iter().position(Doc::dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.current = i;
                self.closing = Some(i);
                self.quit = true;
            }
        }
    }

    /// Close document `i`, or the window when it is the last one or quitting.
    pub fn close(&mut self, ctx: &egui::Context, i: usize) {
        self.docs.remove(i);
        if self.docs.is_empty() || (self.quit && !self.docs.iter().any(Doc::dirty)) {
            self.quit = true;
            if self.docs.is_empty() {
                self.docs.push(Doc::new("Untitled", Project::default()));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.quit {
            self.closing = self.docs.iter().position(Doc::dirty);
        }
        self.current = self.closing.unwrap_or(self.current).min(self.docs.len() - 1);
    }
    pub fn keep_open(&mut self) {
        self.closing = None;
        self.quit = false;
        self.updater.relaunch = false;
    }

    /// Released builds look for updates by themselves, but not while taking a screenshot.
    pub fn watch_releases(&mut self) {
        self.updater = Updater::new(!cfg!(debug_assertions) && self.shot.is_none());
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let ready = !self.doc().stale();
        let Some((path, frames)) = &mut self.shot else { return };
        ctx.request_repaint();
        if ready {
            *frames += 1;
        }
        if *frames == 20 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None })
        });
        if let Some(img) = image {
            if let Err(e) = write_png(path, &img) {
                eprintln!("{}: {e}", path.display());
            }
            self.shot = None;
            self.quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

pub fn write_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), img.size[0] as u32, img.size[1] as u32);
    e.set_color(png::ColorType::Rgba);
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
    e.write_header().and_then(|mut w| w.write_image_data(&bytes)).map_err(|e| e.to_string())
}

/// Parent id and child index for a new part, following the selection.
fn insertion_point(r: &Rocket, selected: Option<u32>, airframe: bool, nose: bool) -> Option<(u32, usize)> {
    for s in &r.stages {
        for (i, c) in s.children.iter().enumerate() {
            let mut inside = false;
            c.walk(&mut |x| inside |= Some(x.id) == selected);
            if inside && airframe && !nose {
                return Some((s.id, i + 1));
            }
            if inside && !airframe {
                return Some((c.id, usize::MAX));
            }
        }
    }
    let stage = r.stages.iter().find(|s| Some(s.id) == selected).or(if nose { r.stages.first() } else { r.stages.last() })?;
    if airframe {
        return Some((stage.id, if nose { 0 } else { usize::MAX }));
    }
    let tube = |c: &&Component| matches!(c.kind, Kind::BodyTube { .. });
    stage.children.iter().rev().find(tube).map(|c| (c.id, usize::MAX))
}

/// A sensible new part for a host of inner radius `r`.
fn new_part(what: &str, id: u32, r: f64) -> (Component, &'static str) {
    let chute = |canopy| Kind::Recovery {
        device: Recovery {
            canopy,
            cd: None,
            deploy: Deployment { event: DeployEvent::Apogee, altitude: 150.0, delay: 0.0 },
            per_config: BTreeMap::new(),
        },
        radius: r * 0.8,
    };
    let part = |name, kind, l| Component::new(id, name, kind, l);
    match what {
        "nose" | "transition" => {
            let nose = what == "nose";
            let t = Transition {
                nose,
                shape: if nose { NoseShape::Ogive } else { NoseShape::Conical },
                param: if nose { 1.0 } else { 0.0 },
                clipped: false,
                fore: if nose { Some(0.0) } else { None },
                aft: None,
                thickness: 0.002,
                filled: false,
                fore_shoulder: Shoulder::default(),
                aft_shoulder: Shoulder::default(),
            };
            let name = if nose { "Nose cone" } else { "Transition" };
            (part(name, Kind::Transition(t), if nose { 0.2 } else { 0.06 }).at(Anchor::After, 0.0).of("Polystyrene", 1050.0), if nose { "nose" } else { "transition" })
        }
        "tube" => {
            let k = Kind::BodyTube { radius: None, thickness: 0.0015, filled: false, mount: None };
            (part("Body tube", k, 0.3).at(Anchor::After, 0.0), "tube")
        }
        "fins" => {
            let k = Kind::Fins(Fins {
                planform: Planform::Trapezoid { root: r * 3.5, tip: r * 1.6, sweep: r * 1.6, height: r * 2.0 },
                count: 3,
                thickness: 0.003,
                section: FinSection::Rounded,
                cant: 0.0,
                rotation: 0.0,
                tab_length: 0.0,
                tab_height: 0.0,
                tab_offset: 0.0,
                fillet_radius: 0.0,
                fillet_density: 0.0,
            });
            (part("Fins", k, r * 3.5).at(Anchor::Bottom, 0.0).of("Plywood (birch)", 630.0), "fins")
        }
        "lug" => (part("Launch lug", Kind::LaunchLug { radius: 0.0035, thickness: 0.0005, count: 1, spacing: 0.0 }, 0.05).at(Anchor::Middle, 0.0), "lug"),
        "button" => {
            let k = Kind::RailButton { outer: 0.0097, inner: 0.0058, height: 0.0097, base: 0.002, flange: 0.002, count: 2, spacing: 0.15 };
            (part("Rail buttons", k, 0.0).at(Anchor::Bottom, -0.16).of("Delrin", 1420.0), "button")
        }
        "inner" => {
            let k = Kind::InnerTube {
                radius: r * 0.8,
                thickness: 0.001,
                cluster: vec![[0.0, 0.0]],
                scale: 1.0,
                rotation: 0.0,
                mount: Some(Mount::default()),
            };
            (part("Motor mount", k, 0.15).at(Anchor::Bottom, 0.0), "inner")
        }
        "ring" => {
            let k = Kind::Ring { kind: RingKind::CenteringRing, outer: None, inner: None, thickness: 0.0, count: 1, spacing: 0.0 };
            (part("Centering ring", k, 0.004).at(Anchor::Bottom, -0.01).of("Plywood (birch)", 630.0), "ring")
        }
        "cord" => (part("Shock cord", Kind::ShockCord { cord_length: 2.0, radius: r * 0.5 }, 0.04).at(Anchor::Top, 0.05).of("Kevlar 4 mm", 0.0098), "cord"),
        "mass" => (part("Payload", Kind::Mass { mass: 0.1, radius: r * 0.7 }, 0.05).at(Anchor::Top, 0.05), "mass"),
        "streamer" => (part("Streamer", chute(Canopy::Streamer { length: 1.0, width: 0.08 }), 0.05).at(Anchor::Top, 0.03).of("Ripstop nylon", 0.067), "wind"),
        _ => {
            let c = Canopy::Parachute { diameter: 0.6, lines: 6, line_length: 0.6, line_density: 0.0018 };
            (part("Parachute", chute(c), 0.06).at(Anchor::Top, 0.03).of("Ripstop nylon", 0.067), "chute")
        }
    }
}

/// Shapes offered by the grain inspector.
pub fn grain_templates(g: &Grain) -> Vec<Grain> {
    Grain::templates(g.diameter).into_iter().map(|shape| Grain { shape, ..g.clone() }).collect()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frame(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.updater.exit();
    }
}
