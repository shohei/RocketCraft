//! An open document: the project, its edit history and background results.
use crate::render::Camera;
use crate::scene::FieldCache;
use eframe::egui;
use rc_flight::project::{Burn, Computed, Project, Statics};
use rc_flight::{FlightResult, ThrustCurve};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Space {
    Motor,
    Rocket,
    Flight,
}

impl Space {
    pub const ALL: [Space; 3] = [Space::Motor, Space::Rocket, Space::Flight];
    pub fn name(self) -> &'static str {
        match self {
            Space::Motor => "Motor",
            Space::Rocket => "Rocket",
            Space::Flight => "Flight",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Space::Motor => "motor",
            Space::Rocket => "rocket",
            Space::Flight => "flight",
        }
    }
}

/// What the motor workspace is editing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MotorPart {
    Grain(usize),
    Nozzle,
    Propellant,
    Case,
    Limits,
    /// Thrust measured on a test stand.
    Test,
}

pub struct Step {
    pub label: String,
    pub icon: &'static str,
    pub project: Project,
}

pub struct View {
    pub camera: Option<Camera>,
    /// The user has moved the camera, so it no longer follows the model's size.
    pub moved: bool,
    pub texture: Option<egui::TextureHandle>,
    /// Everything the current image depends on.
    pub drawn: String,
}

pub struct Doc {
    pub path: Option<PathBuf>,
    pub name: String,
    pub project: Project,
    pub history: Vec<Step>,
    pub at: usize,
    saved_at: Project,
    /// Label for the change in progress, set by whoever makes it.
    pub pending: Option<(String, &'static str)>,

    pub space: Space,
    pub design: usize,
    pub part: MotorPart,
    pub component: Option<u32>,
    pub config: String,
    pub sim: usize,
    pub hidden: HashSet<u32>,
    pub collapsed: HashSet<String>,
    pub cut: bool,
    pub path3d: bool,
    /// Seconds into the burn or flight; `None` shows the state before ignition.
    pub time: Option<f64>,
    /// Workspace `time` belongs to: a moment of the flight means nothing in the burn.
    time_of: Option<Space>,
    pub playing: bool,
    pub motor_plot: usize,
    pub flight_plot: usize,
    pub views: [View; 3],
    pub fields: FieldCache,
    /// Grain cross-section image, with what it shows.
    pub preview: Option<(String, egui::TextureHandle)>,

    pub out: Computed,
    pub out_of: Option<Arc<Project>>,
    /// Bumped with every result, for caches that depend on it.
    pub generation: u64,
    job: Option<mpsc::Receiver<(Arc<Project>, Computed)>>,
}

impl Doc {
    pub fn new(name: &str, project: Project) -> Doc {
        let view = || View { camera: None, moved: false, texture: None, drawn: String::new() };
        Doc {
            path: None,
            name: name.into(),
            saved_at: project.clone(),
            history: vec![Step { label: "Start".into(), icon: "new", project: project.clone() }],
            at: 0,
            pending: None,
            space: if project.designs.is_empty() { Space::Rocket } else { Space::Motor },
            design: 0,
            part: MotorPart::Grain(0),
            component: None,
            config: project.rocket.configs[0].id.clone(),
            sim: 0,
            hidden: HashSet::new(),
            collapsed: HashSet::new(),
            cut: true,
            path3d: false,
            time: None,
            time_of: None,
            playing: false,
            motor_plot: 0,
            flight_plot: 0,
            views: [view(), view(), view()],
            fields: FieldCache::new(),
            preview: None,
            out: Computed::default(),
            out_of: None,
            generation: 0,
            job: None,
            project,
        }
    }

    pub fn dirty(&self) -> bool {
        self.project != self.saved_at
    }

    /// Name the edit being made, for the history bar.
    pub fn mark(&mut self, label: impl Into<String>, icon: &'static str) {
        self.pending = Some((label.into(), icon));
    }

    /// Record a finished edit. Drags and typing arrive as one step.
    pub fn commit(&mut self, editing: bool) {
        self.keep_selection_valid();
        if editing || self.history[self.at].project == self.project {
            return;
        }
        let (label, icon) = self.pending.take().unwrap_or(("Edit".into(), "edit"));
        self.history.truncate(self.at + 1);
        self.history.push(Step { label, icon, project: self.project.clone() });
        if self.history.len() > 200 {
            self.history.remove(0);
        }
        self.at = self.history.len() - 1;
    }

    pub fn go(&mut self, step: usize) {
        if step < self.history.len() && step != self.at {
            self.at = step;
            self.project = self.history[step].project.clone();
            self.pending = None;
            self.keep_selection_valid();
        }
    }

    fn keep_selection_valid(&mut self) {
        let p = &self.project;
        self.design = self.design.min(p.designs.len().saturating_sub(1));
        self.sim = self.sim.min(p.sims.len().saturating_sub(1));
        if let MotorPart::Grain(i) = self.part {
            let n = p.designs.get(self.design).map_or(0, |d| d.motor.grains.len());
            self.part = MotorPart::Grain(i.min(n.saturating_sub(1)));
        }
        if self.component.is_some_and(|c| p.rocket.find(c).is_none()) {
            self.component = None;
        }
        if !p.rocket.configs.iter().any(|c| c.id == self.config) {
            self.config = p.rocket.configs[0].id.clone();
        }
    }

    /// Keep results up to date: one background job at a time, always on the newest state.
    pub fn update(&mut self, ctx: &egui::Context) {
        if self.time_of.replace(self.space).is_some_and(|s| s != self.space) {
            self.time = None;
            self.playing = false;
        }
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok((of, out)) => {
                    self.out = out;
                    self.out_of = Some(of);
                    self.generation += 1;
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    // The job panicked; do not retry the same state for ever.
                    self.out_of = Some(Arc::new(self.project.clone()));
                    self.out = Computed::default();
                    self.generation += 1;
                    self.job = None;
                }
            }
        }
        if self.stale() {
            let (tx, rx) = mpsc::channel();
            let (project, before, ctx) = (Arc::new(self.project.clone()), self.out.clone(), ctx.clone());
            std::thread::spawn(move || {
                let out = project.compute(&before);
                let _ = tx.send((project, out));
                ctx.request_repaint();
            });
            self.job = Some(rx);
        }
    }

    pub fn stale(&self) -> bool {
        self.out_of.as_deref() != Some(&self.project)
    }
    pub fn burn(&self) -> Option<&Arc<Burn>> {
        self.out.burns.get(&self.project.designs.get(self.design)?.key())
    }
    pub fn flight(&self) -> Option<&Result<Arc<FlightResult>, String>> {
        self.out.flights.get(&self.project.sims.get(self.sim)?.id)
    }
    pub fn statics(&self) -> Option<&Statics> {
        self.out.statics.get(&self.config)
    }
    /// Curves of the designed motors, as last computed.
    pub fn curves(&self) -> BTreeMap<String, ThrustCurve> {
        self.out.burns.iter().filter_map(|(k, b)| Some((k.clone(), b.curve().as_ref().ok()?.clone()))).collect()
    }
    /// Every motor a mount can take, designs first.
    pub fn motor_choices(&self) -> Vec<(String, String)> {
        let designs = self.project.designs.iter().map(|d| {
            let label = self.out.burns.get(&d.key()).map_or(String::new(), |b| format!("  {}", b.designation()));
            (d.key(), format!("{}{label}", d.motor.name))
        });
        let curves = self.project.rocket.motors.iter().map(|(k, c)| (k.clone(), format!("{} {}", c.manufacturer, c.name)));
        designs.chain(curves).collect()
    }
    pub fn motor_label(&self, key: &str) -> String {
        self.motor_choices().into_iter().find(|c| c.0 == key).map_or(key.into(), |c| c.1)
    }

    /// The motors a configuration flies, as last computed.
    pub fn config_motors(&self, config: &str) -> String {
        let mounts = self.project.rocket.mounts();
        let motors: Vec<String> = mounts.iter().filter_map(|m| m.mount()?.motors.get(config)).map(|m| self.motor_label(&m.motor)).collect();
        if motors.is_empty() { "No motor".into() } else { motors.join(" + ") }
    }
    /// Every flight configuration with its own name, if any, and its motors.
    pub fn config_choices(&self) -> Vec<(String, String)> {
        let label = |c: &rc_flight::model::FlightConfig| {
            let motors = self.config_motors(&c.id);
            if c.name.trim().is_empty() { motors } else { format!("{} · {motors}", c.name) }
        };
        self.project.rocket.configs.iter().map(|c| (c.id.clone(), label(c))).collect()
    }

    /// Length of the timeline in the current workspace.
    pub fn duration(&self) -> f64 {
        match self.space {
            Space::Motor => self.burn().map_or(0.0, |b| b.result.burn_time()),
            Space::Rocket => 0.0,
            Space::Flight => self.flight().and_then(|f| f.as_ref().ok()).map_or(0.0, |f| f.summary.flight_time),
        }
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.project).map_err(|e| e.to_string())?;
        // Write beside the target first, so a failure cannot destroy the old file.
        let temp = path.with_extension("rcraft.tmp");
        std::fs::write(&temp, text).and_then(|_| std::fs::rename(&temp, path)).map_err(|e| format!("Cannot save: {e}"))?;
        self.path = Some(path.into());
        self.name = path.file_stem().map_or("Untitled".into(), |s| s.to_string_lossy().into_owned());
        self.saved_at = self.project.clone();
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Doc, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut project: Project = serde_json::from_slice(&bytes).map_err(|e| format!("Not a RocketCraft project: {e}"))?;
        project.check()?;
        project.rocket.unname_motor_configs();
        let name = path.file_stem().map_or("Untitled".into(), |s| s.to_string_lossy());
        let mut d = Doc::new(&name, project);
        d.path = Some(path.into());
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_groups_and_branches() {
        let mut d = Doc::new("t", Project::example());
        let throat = |d: &Doc| d.project.designs[0].motor.nozzle.throat;
        let start = throat(&d);
        for k in 1..4 {
            d.project.designs[0].motor.nozzle.throat = start + k as f64 * 1e-3;
            d.mark("Edit nozzle", "nozzle");
            d.commit(k < 3);
        }
        assert_eq!((d.history.len(), d.at), (2, 1), "a drag is one step");
        assert!(d.dirty());
        d.go(0);
        assert_eq!(throat(&d), start);
        assert!(!d.dirty());
        d.project.designs[0].motor.name = "Other".into();
        d.commit(false);
        assert_eq!(d.history.len(), 2, "editing after undo replaces the redo branch");
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("rocketcraft-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.rcraft");
        let mut d = Doc::new("t", Project::example());
        d.save(&path).unwrap();
        assert!(Doc::load(&path).unwrap().project == d.project, "saving must not change a value");
        std::fs::write(&path, "{}").unwrap();
        assert!(Doc::load(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
