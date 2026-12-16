//! Flight workspace: launch conditions, results, graphs and the 3D path.
use crate::app::App;
use crate::chrome::{panel_title, tree_row, Row};
use crate::doc::Doc;
use crate::ui_motor::chart;
use crate::{scene, theme, view};
use eframe::egui::{self, pos2, Rect, RichText, Ui};
use rc_flight::sim::{EventKind, Sample};

type Channel = (&'static str, &'static str, fn(&Sample) -> f64);
const CHANNELS: [Channel; 12] = [
    ("Altitude", "m", |p| p.altitude),
    ("Velocity", "m/s", |p| p.velocity),
    ("Vertical velocity", "m/s", |p| p.vertical_velocity),
    ("Acceleration", "m/s²", |p| p.acceleration),
    ("Thrust", "N", |p| p.thrust),
    ("Drag", "N", |p| p.drag),
    ("Mach", "", |p| p.mach),
    ("Stability", "cal", |p| p.stability),
    ("Angle of attack", "°", |p| p.aoa.to_degrees()),
    ("Drag coefficient", "", |p| p.cd),
    ("Mass", "g", |p| p.mass * 1e3),
    ("Roll rate", "°/s", |p| p.roll_rate.to_degrees()),
];

pub fn browser(app: &mut App, ui: &mut Ui) {
    let d = app.doc();
    let n = d.project.sims.len();
    panel_title(ui, "Browser", &format!("{n} flight{}", if n == 1 { "" } else { "s" }));
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for i in 0..n {
            let s = &d.project.sims[i];
            let note = match d.out.flights.get(&s.id) {
                Some(Ok(f)) => format!("{:.0} m", f.summary.apogee),
                Some(Err(_)) => "error".into(),
                None => String::new(),
            };
            let name = s.name.clone();
            if tree_row(ui, Row { icon: "flight", text: &name, note: &note, selected: i == d.sim, ..Row::default() }).clicked && i != d.sim {
                d.sim = i;
                d.time = None;
                d.views[2].moved = false;
            }
        }
        let Some(Ok(f)) = d.flight().cloned() else { return };
        for b in &f.branches {
            let key = format!("events {}", b.name);
            let open = !d.collapsed.contains(&key);
            if tree_row(ui, Row { icon: "stage", text: &b.name, note: "events", open: Some(open), ..Row::default() }).toggled {
                if open { d.collapsed.insert(key) } else { d.collapsed.remove(&key) };
            }
            if !open {
                continue;
            }
            for e in &b.events {
                let icon = match e.kind {
                    EventKind::Launch | EventKind::Liftoff | EventKind::RodClear => "up",
                    EventKind::Ignition | EventKind::Burnout | EventKind::Ejection => "motor",
                    EventKind::Separation => "stage",
                    EventKind::Deploy => "chute",
                    EventKind::Apogee => "flight",
                    EventKind::Tumble => "warn",
                    EventKind::GroundHit => "down",
                };
                let text = if e.detail.is_empty() { e.kind.name().to_string() } else { format!("{}: {}", e.kind.name(), e.detail) };
                let on = d.time == Some(e.time);
                if tree_row(ui, Row { depth: 1, icon, text: &text, note: &format!("{:.2} s", e.time), selected: on, ..Row::default() }).clicked {
                    d.time = Some(e.time);
                    d.playing = false;
                }
            }
        }
    });
}

pub fn inspector(app: &mut App, ui: &mut Ui) {
    let d = app.doc();
    let i = d.sim;
    panel_title(ui, "Flight", "");
    if i >= d.project.sims.len() {
        ui.label(theme::dim("Use 'New Flight' to add one."));
        return;
    }
    let before = d.project.sims[i].clone();
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        results(d, ui);
        let all = d.config_choices();
        let motors = d.config_motors(&before.config);
        let s = &mut d.project.sims[i];
        theme::heading(ui, "Set-up");
        theme::name(ui, "Name", &mut s.name);
        if theme::choice(ui, "Configuration", &mut s.config, &all) {
            d.config = s.config.clone();
        }
        theme::value(ui, "Motor", motors);
        let c = &mut s.conditions;
        theme::heading(ui, "Launch rod");
        theme::num(ui, "Rod length", &mut c.rod_length, 1.0, "m", 0.01, 1e3);
        theme::num(ui, "Tilt", &mut c.rod_angle, 1.0, "°", 0.0, 89.0);
        theme::row(ui, "Tilt into the wind", |ui| ui.checkbox(&mut c.into_wind, ""));
        if !c.into_wind {
            theme::num(ui, "Direction", &mut c.rod_direction, 1.0, "°", -360.0, 360.0);
        }
        theme::heading(ui, "Wind");
        theme::num(ui, "Average speed", &mut c.wind_speed, 1.0, "m/s", 0.0, 100.0);
        theme::num(ui, "Standard deviation", &mut c.wind_deviation, 1.0, "m/s", 0.0, 50.0);
        theme::num(ui, "Direction ", &mut c.wind_direction, 1.0, "°", -360.0, 360.0);
        let mut seed = c.seed as u32;
        theme::count(ui, "Gust pattern", &mut seed, 0, 1_000_000);
        if seed != c.seed as u32 {
            c.seed = seed as u64;
        }
        theme::heading(ui, "Launch site");
        theme::num(ui, "Altitude", &mut c.altitude, 1.0, "m", -500.0, 10_000.0);
        theme::num(ui, "Latitude", &mut c.latitude, 1.0, "°", -90.0, 90.0);
        let mut standard = c.temperature.is_none() && c.pressure.is_none();
        theme::row(ui, "Standard atmosphere", |ui| {
            if ui.checkbox(&mut standard, "").changed() {
                (c.temperature, c.pressure) = if standard { (None, None) } else { (Some(288.15), Some(101_325.0)) };
            }
        });
        if let Some(t) = &mut c.temperature {
            let mut celsius = *t - 273.15;
            if theme::num(ui, "Temperature", &mut celsius, 1.0, "°C", -80.0, 60.0) {
                *t = celsius + 273.15;
            }
        }
        if let Some(p) = &mut c.pressure {
            theme::num(ui, "Pressure", p, 1e-2, "hPa", 200.0, 1100.0);
        }
        theme::heading(ui, "Simulation");
        theme::num(ui, "Time step", &mut c.time_step, 1e3, "ms", 1.0, 100.0);
    });
    if d.project.sims[i] != before && d.pending.is_none() {
        d.mark("Edit flight", "flight");
    }
}

fn results(d: &Doc, ui: &mut Ui) {
    let f = match d.flight() {
        None => return,
        Some(Err(e)) => return theme::notice(ui, theme::BAD, e),
        Some(Ok(f)) => f,
    };
    let s = &f.summary;
    ui.label(theme::dim("Apogee").size(11.5));
    ui.label(RichText::new(format!("{:.1} m", s.apogee)).size(26.0).strong().color(theme::ACCENT));
    let saved = d.project.sims[d.sim].saved;
    if let Some(a) = saved.and_then(|x| x.apogee) {
        ui.label(theme::dim(format!("OpenRocket saved {a:.1} m ({:+.2} %)", (s.apogee / a - 1.0) * 100.0)).size(11.5));
        if saved.is_some_and(|x| x.uses_extensions) {
            theme::notice(ui, theme::WARN, "That flight used OpenRocket extensions, which RocketCraft does not run.");
        }
    }
    for (k, v) in [
        ("Time to apogee", format!("{:.2} s", s.time_to_apogee)),
        ("Max velocity", format!("{:.1} m/s (M {:.2})", s.max_velocity, s.max_mach)),
        ("Max acceleration", format!("{:.0} m/s²", s.max_acceleration)),
        ("Speed off rod", format!("{:.1} m/s", s.rod_velocity)),
        ("Stability off rod", format!("{:.2} cal", s.rod_stability)),
        ("Speed at deployment", format!("{:.1} m/s", s.deployment_velocity)),
        ("Landing speed", format!("{:.1} m/s", s.landing_velocity)),
        ("Landing distance", format!("{:.0} m", s.drift)),
        ("Flight time", format!("{:.1} s", s.flight_time)),
        ("Optimum delay", format!("{:.1} s", s.optimum_delay)),
    ] {
        theme::value(ui, k, v);
    }
    for w in &f.warnings {
        theme::notice(ui, theme::WARN, w);
    }
}

pub fn stage(app: &mut App, ui: &mut Ui, body: Rect, stage: Rect) {
    let d = app.doc();
    let Some(Ok(f)) = d.flight().cloned() else {
        let text = match d.flight() {
            Some(Err(e)) => e.clone(),
            _ if d.stale() => "Simulating…".into(),
            _ => "No flight selected.".into(),
        };
        ui.painter().text(stage.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(15.0), theme::DIM);
        return;
    };
    if d.path3d {
        let free = Rect::from_min_max(stage.min, pos2(stage.right(), stage.bottom() - 48.0));
        let key = format!("{}|{:?}", d.sim, d.time.map(|t| (t * 50.0) as i64));
        view::viewport(d, ui, body, free, key, |d| scene::trajectory(&f, d.time));
        view::gizmo(d, ui, stage);
        view::nav_bar(d, ui, stage, true);
        return;
    }
    let panel = Rect::from_min_max(stage.min, pos2(stage.right(), stage.bottom() - 46.0));
    crate::chrome::floating(ui, panel, "flight plots", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (i, c) in CHANNELS.iter().enumerate() {
                if ui.selectable_label(d.flight_plot == i, c.0).clicked() {
                    d.flight_plot = i;
                }
            }
        });
        let (name, unit, get) = CHANNELS[d.flight_plot];
        let one = f.branches.len() == 1;
        let lines = f
            .branches
            .iter()
            .map(|b| {
                let step = (b.samples.len() / 3000).max(1);
                let pts = b.samples.iter().step_by(step).chain(b.samples.last()).map(|p| [p.time, get(p)]).collect();
                (if one { name.to_string() } else { b.name.clone() }, pts)
            })
            .collect();
        let marks: Vec<(f64, String)> = f.branches[0]
            .events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Burnout | EventKind::Apogee | EventKind::Deploy | EventKind::Separation))
            .map(|e| (e.time, String::new()))
            .collect();
        let now = d.time.and_then(|t| f.branches[0].samples.iter().find(|p| p.time >= t)).map(get);
        let mut label = if unit.is_empty() { name.to_string() } else { format!("{name} ({unit})") };
        if let Some(v) = now {
            label += &format!("   at {:.2} s: {}", d.time.unwrap_or(0.0), theme::significant(v));
        }
        chart(ui, ("flight", d.flight_plot, d.sim), &label, lines, d.time, &marks);
    });
    view::nav_bar(d, ui, stage, false);
}
