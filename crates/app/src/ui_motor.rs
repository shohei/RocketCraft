//! Motor workspace: grains, nozzle, propellant, and the burn they produce.
use crate::app::{grain_templates, App};
use crate::chrome::{panel_title, tree_row, Row};
use crate::doc::{Doc, MotorPart};
use crate::{scene, theme, view};
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, Rect, RichText, Stroke, Ui};
use egui_plot::{AxisHints, GridMark, Legend, Line, Plot, PlotPoints, VLine};
use rc_flight::static_test::Figures;
use rc_motor::{CaseMaterial, Grain, Inhibit, Level, MotorResult, Propellant, Shape, Tab};

const PLOTS: [&str; 6] = ["Thrust", "Pressure", "Kn", "Mass flux", "Regression", "Propellant"];

pub fn browser(app: &mut App, ui: &mut Ui) {
    let d = app.doc();
    panel_title(ui, "Browser", &format!("{} motor{}", d.project.designs.len(), if d.project.designs.len() == 1 { "" } else { "s" }));
    if d.project.designs.is_empty() {
        ui.label(theme::dim("Add a motor, or open an openMotor .ric file."));
    }
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for i in 0..d.project.designs.len() {
            let (key, name) = (d.project.designs[i].key(), d.project.designs[i].motor.name.clone());
            let note = d.out.burns.get(&key).map_or(String::new(), |b| b.result.designation());
            let open = !d.collapsed.contains(&key);
            let hit = tree_row(ui, Row { icon: "motor", text: &name, note: &note, open: Some(open), selected: i == d.design && !open, ..Row::default() });
            if hit.toggled {
                if open { d.collapsed.insert(key.clone()) } else { d.collapsed.remove(&key) };
            } else if hit.clicked {
                select(d, i, d.part);
            }
            if !open {
                continue;
            }
            let on = |d: &Doc, p| d.design == i && d.part == p;
            for g in 0..d.project.designs[i].motor.grains.len() {
                let grain = &d.project.designs[i].motor.grains[g];
                let (text, note) = (format!("Grain {}", g + 1), grain.type_name());
                let part = MotorPart::Grain(g);
                if tree_row(ui, Row { depth: 1, icon: "grain", text: &text, note, selected: on(d, part), ..Row::default() }).clicked {
                    select(d, i, part);
                }
            }
            let prop = d.project.designs[i].motor.propellant.as_ref().map_or("None".into(), |p| p.name.clone());
            let test = match &d.project.designs[i].test {
                None => "None",
                Some(t) if t.fly => "Flies",
                Some(_) => "Loaded",
            };
            for (part, icon, text, note) in [
                (MotorPart::Nozzle, "nozzle", "Nozzle", ""),
                (MotorPart::Propellant, "propellant", "Propellant", prop.as_str()),
                (MotorPart::Case, "case", "Case", ""),
                (MotorPart::Limits, "limits", "Limits", ""),
                (MotorPart::Test, "flight", "Static test", test),
            ] {
                if tree_row(ui, Row { depth: 1, icon, text, note, selected: on(d, part), ..Row::default() }).clicked {
                    select(d, i, part);
                }
            }
        }
    });
}

fn select(d: &mut Doc, design: usize, part: MotorPart) {
    if d.design != design {
        d.time = None;
        d.views[0].moved = false;
    }
    d.design = design;
    d.part = part;
}

pub fn inspector(app: &mut App, ui: &mut Ui) {
    let d = app.doc();
    let i = d.design;
    if i >= d.project.designs.len() {
        return panel_title(ui, "Motor", "");
    }
    let title = match d.part {
        MotorPart::Grain(g) => format!("Grain {}", g + 1),
        MotorPart::Nozzle => "Nozzle".into(),
        MotorPart::Propellant => "Propellant".into(),
        MotorPart::Case => "Case".into(),
        MotorPart::Limits => "Limits".into(),
        MotorPart::Test => "Static test".into(),
    };
    panel_title(ui, &title, "");
    let design = d.project.designs[i].clone();
    let before = &design.motor;
    let mut load = false;
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        match d.part {
            MotorPart::Grain(g) if g < before.grains.len() => grain(d, ui, i, g),
            MotorPart::Grain(_) => {
                ui.label(theme::dim("This motor has no grains. Use 'Add Grain'."));
            }
            MotorPart::Nozzle => nozzle(d, ui, i),
            MotorPart::Propellant => propellant(d, ui, i),
            MotorPart::Case => case(d, ui, i),
            MotorPart::Limits => limits(d, ui, i),
            MotorPart::Test => load = static_test(d, ui, i),
        }
        alerts(d, ui);
    });
    if d.project.designs[i] != design && d.pending.is_none() {
        let icon = match d.part {
            MotorPart::Grain(_) => "grain",
            MotorPart::Nozzle => "nozzle",
            MotorPart::Propellant => "propellant",
            MotorPart::Case => "case",
            MotorPart::Limits => "limits",
            MotorPart::Test => "flight",
        };
        d.mark(format!("Edit {}", title.to_lowercase()), icon);
    }
    if load {
        app.pick("Static test", &["csv", "txt"]);
    }
}

/// Measured against simulated numbers, and how the recording is read. True to open a file.
fn static_test(d: &mut Doc, ui: &mut Ui, i: usize) -> bool {
    let burn = d.burn().cloned();
    let Some(t) = &mut d.project.designs[i].test else {
        ui.label(theme::dim("Open the thrust recorded on a test stand to compare it with this motor. The file needs a time and a thrust column."));
        return ui.button("Open CSV file").clicked();
    };
    let measured = burn.as_ref().and_then(|b| b.measured.as_ref());
    match measured {
        Some(Err(e)) => theme::notice(ui, theme::BAD, e),
        Some(Ok(m)) => {
            let b = burn.as_ref().unwrap();
            let theory = b.theory.as_ref().ok();
            let loaded = b.result.propellant_mass();
            let (x, y) = (theory.map(|t| Figures::of(t, loaded)), Figures::of(m, loaded));
            ui.columns(4, |c| {
                for (c, head) in c.iter_mut().zip(["", "Theory", "Measured", "Diff."]) {
                    c.label(theme::dim(head).size(11.5));
                }
            });
            let mut line = |name: &str, tip: &str, a: String, b: String, diff: String| {
                let r = ui.columns(4, |c| {
                    let r = c[0].label(theme::dim(name).size(11.5));
                    for (c, v) in c[1..].iter_mut().zip([a, b, diff]) {
                        c.label(RichText::new(v).size(12.0));
                    }
                    r
                });
                theme::tip(r, name, tip);
            };
            line("Class", "Class letter and average thrust.", b.result.designation(), m.name.clone(), String::new());
            let rows: [(&str, &str, &str, usize, fn(&Figures) -> f64); 6] = [
                ("Impulse", "Total impulse.", "N·s", 0, |f| f.impulse),
                ("Burn", "Time above 5% of the peak thrust, for both curves.", "s", 2, |f| f.burn_time),
                ("Average", "Mean thrust over that burn time.", "N", 0, |f| f.average),
                ("Peak", "Highest thrust.", "N", 0, |f| f.peak),
                ("Peak at", "Time of the highest thrust.", "s", 2, |f| f.peak_time),
                ("Isp", "Specific impulse with the propellant mass of this design.", "s", 0, |f| f.isp),
            ];
            for (name, tip, unit, digits, f) in rows {
                let text = |f: f64| format!("{f:.digits$} {unit}");
                // A share of a time near zero would mean nothing.
                let diff = x.as_ref().map(|x| if name == "Peak at" { format!("{:+.2} s", f(&y) - f(x)) } else { format!("{:+.1}%", (f(&y) / f(x) - 1.0) * 100.0) });
                line(name, tip, x.as_ref().map_or("–".into(), |x| text(f(x))), text(f(&y)), diff.unwrap_or_default());
            }
        }
        None => {}
    }
    theme::heading(ui, "Flight");
    theme::choice(ui, "Fly on", &mut t.fly, &[(false, "Simulated thrust".into()), (true, "Measured thrust".into())]);
    theme::heading(ui, "Recording");
    theme::value(ui, "File", t.source.clone());
    let (first, last) = (t.time[0], t.time[t.time.len() - 1]);
    theme::num(ui, "Burn starts at", &mut t.start, 1.0, "s", first, last);
    theme::num(ui, "Burn ends at", &mut t.end, 1.0, "s", first, last);
    theme::num(ui, "Unloaded reading", &mut t.zero, 1.0, "N", -1e7, 1e7);
    let mut load = false;
    ui.horizontal(|ui| {
        if ui.button("Find burn").clicked() {
            let _ = t.find_burn();
        }
        load = ui.button("Open another file").clicked();
    });
    ui.label(theme::dim("Propellant mass, case and nozzle come from this design.").size(11.5));
    load
}

fn grain(d: &mut Doc, ui: &mut Ui, design: usize, index: usize) {
    let depth = now(d).and_then(|(_, r, _)| r.get(index).copied()).unwrap_or(0.0);
    preview(d, ui, design, index, depth);
    let g = &mut d.project.designs[design].motor.grains[index];
    let mut kind = g.type_name().to_string();
    let templates = grain_templates(g);
    let names: Vec<(String, String)> = templates.iter().map(|t| (t.type_name().into(), t.type_name().into())).collect();
    if theme::choice(ui, "Shape", &mut kind, &names) {
        if let Some(t) = templates.into_iter().find(|t| t.type_name() == kind) {
            *g = t;
        }
    }
    let mm = |ui: &mut Ui, l: &str, v: &mut f64| theme::num(ui, l, v, 1e3, "mm", 0.0, 1e5);
    mm(ui, "Diameter", &mut g.diameter);
    mm(ui, "Length", &mut g.length);
    if !matches!(g.shape, Shape::EndBurner) {
        let all: Vec<_> = Inhibit::ALL.iter().map(|i| (*i, i.name().to_string())).collect();
        theme::choice(ui, "Inhibited ends", &mut g.inhibit, &all);
    }
    match &mut g.shape {
        Shape::Bates { core } => {
            mm(ui, "Core diameter", core);
        }
        Shape::EndBurner => {}
        Shape::Finocyl { core, fins, fin_width, fin_length, inverted } => {
            mm(ui, "Core diameter", core);
            theme::count(ui, "Fins", fins, 1, 64);
            mm(ui, "Fin width", fin_width);
            mm(ui, "Fin length", fin_length);
            theme::row(ui, "Inverted", |ui| ui.checkbox(inverted, ""));
        }
        Shape::MoonBurner { core, offset } => {
            mm(ui, "Core diameter", core);
            mm(ui, "Core offset", offset);
        }
        Shape::Star { points, point_length, point_width } => {
            theme::count(ui, "Points", points, 1, 64);
            mm(ui, "Point length", point_length);
            mm(ui, "Point width", point_width);
        }
        Shape::XCore { slot_width, slot_length } => {
            mm(ui, "Slot width", slot_width);
            mm(ui, "Slot length", slot_length);
        }
        Shape::CGrain { slot_width, slot_offset } => {
            mm(ui, "Slot width", slot_width);
            theme::num(ui, "Slot offset", slot_offset, 1e3, "mm", -1e5, 1e5);
        }
        Shape::DGrain { slot_offset } => {
            theme::num(ui, "Slot offset", slot_offset, 1e3, "mm", -1e5, 1e5);
        }
        Shape::RodTube { core, rod, support } => {
            mm(ui, "Core diameter", core);
            mm(ui, "Rod diameter", rod);
            mm(ui, "Support diameter", support);
        }
        Shape::Conical { forward_core, aft_core } => {
            mm(ui, "Forward core", forward_core);
            mm(ui, "Aft core", aft_core);
        }
        Shape::Custom { polygons, unit } => {
            let points: usize = polygons.iter().map(Vec::len).sum();
            theme::value(ui, "Outline", format!("{} shapes, {points} points ({unit})", polygons.len()));
            ui.label(theme::dim("Custom outlines come from openMotor files."));
        }
    }
}

fn preview(d: &mut Doc, ui: &mut Ui, design: usize, index: usize, depth: f64) {
    let g: Grain = d.project.designs[design].motor.grains[index].clone();
    let key = format!("{g:?}{depth:.5}");
    if d.preview.as_ref().is_none_or(|p| p.0 != key) {
        let img = match scene::field_for(&mut d.fields, &g) {
            Some(f) => {
                let n = f.dim;
                let level = depth / (g.diameter / 2.0);
                let band = (f.max / 9.0).max(1e-6);
                let px = (0..n * n)
                    .map(|k| {
                        let (x, y) = ((k % n) as f64 + 0.5 - n as f64 / 2.0, (k / n) as f64 + 0.5 - n as f64 / 2.0);
                        let v = f.dist[k];
                        if x.hypot(y) > n as f64 / 2.0 || v.is_nan() {
                            Color32::TRANSPARENT
                        } else if v <= level {
                            Color32::from_rgb(22, 24, 27)
                        } else {
                            let t = 0.55 + 0.45 * (v / f.max) as f32;
                            // Antialiased regression contours, one pixel wide.
                            let off = (v / band - (v / band).round()).abs() * band * n as f64 / 2.0;
                            let edge = 1.0 - 0.35 * (1.2 - off).clamp(0.0, 1.0) as f32;
                            scene::lighten(Color32::from_rgb(208, 124, 88), t * edge)
                        }
                    })
                    .collect();
                ColorImage::new([n, n], px)
            }
            None => ColorImage::filled([2, 2], Color32::TRANSPARENT),
        };
        let tex = ui.ctx().load_texture("grain", img, egui::TextureOptions::LINEAR);
        d.preview = Some((key, tex));
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 138.0), egui::Sense::hover());
    let s = Rect::from_center_size(r.center(), vec2(130.0, 130.0));
    if let Some((_, t)) = &d.preview {
        ui.painter().image(t.id(), s, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    ui.painter().circle_stroke(s.center(), 65.0, Stroke::new(1.5_f32, theme::DIM));
}

fn nozzle(d: &mut Doc, ui: &mut Ui, i: usize) {
    let n = &mut d.project.designs[i].motor.nozzle;
    let mm = |ui: &mut Ui, l: &str, v: &mut f64| theme::num(ui, l, v, 1e3, "mm", 0.0, 1e4);
    mm(ui, "Throat diameter", &mut n.throat);
    mm(ui, "Exit diameter", &mut n.exit);
    mm(ui, "Throat length", &mut n.throat_length);
    theme::num(ui, "Divergence half angle", &mut n.div_angle, 1.0, "°", 0.0, 90.0);
    theme::num(ui, "Convergence half angle", &mut n.conv_angle, 1.0, "°", 0.0, 90.0);
    theme::num(ui, "Efficiency", &mut n.efficiency, 100.0, "%", 1.0, 100.0);
    theme::value(ui, "Expansion ratio", format!("{:.2}", (n.exit / n.throat.max(1e-9)).powi(2)));
    theme::heading(ui, "Throat change");
    theme::num(ui, "Erosion", &mut n.erosion_coeff, 1e12, "µm/(s·MPa)", 0.0, 1e9);
    theme::num(ui, "Slag build-up", &mut n.slag_coeff, 1.0, "(m·Pa)/s", 0.0, 1e9);
}

fn propellant(d: &mut Doc, ui: &mut Ui, i: usize) {
    let slot = &mut d.project.designs[i].motor.propellant;
    let library = Propellant::library();
    ui.menu_button("Choose a starting formula", |ui| {
        for p in library {
            if ui.button(&p.name).clicked() {
                *slot = Some(p);
                ui.close();
            }
        }
    });
    ui.label(theme::dim("Generic values. Measure your own propellant before relying on the result.").size(11.5));
    let Some(p) = slot else { return };
    theme::name(ui, "Name", &mut p.name);
    theme::num(ui, "Density", &mut p.density, 1.0, "kg/m³", 1.0, 2e4);
    let many = p.tabs.len() > 1;
    let mut gone = None;
    for (k, t) in p.tabs.iter_mut().enumerate() {
        ui.push_id(k, |ui| {
            ui.horizontal(|ui| {
                theme::heading(ui, &format!("Pressure range {}", k + 1));
                if many && ui.small_button("Remove").clicked() {
                    gone = Some(k);
                }
            });
            theme::num(ui, "From", &mut t.min_pressure, 1e-6, "MPa", 0.0, 1e4);
            theme::num(ui, "To", &mut t.max_pressure, 1e-6, "MPa", 0.0, 1e4);
            // a in mm/s at 1 MPa reads better, but must follow n.
            let scale = 1e3 * 1e6f64.powf(t.n);
            theme::num(ui, "Burn rate at 1 MPa", &mut t.a, scale, "mm/s", 0.0, 1e4);
            let held = t.a * 1e6f64.powf(t.n);
            if theme::num(ui, "Exponent n", &mut t.n, 1.0, "", -5.0, 0.99) {
                t.a = held / 1e6f64.powf(t.n);
            }
            theme::num(ui, "Heat ratio k", &mut t.k, 1.0, "", 1.001, 2.0);
            theme::num(ui, "Flame temperature", &mut t.t, 1.0, "K", 1.0, 1e4);
            theme::num(ui, "Exhaust molar mass", &mut t.m, 1.0, "g/mol", 1.0, 500.0);
        });
    }
    if let Some(k) = gone {
        p.tabs.remove(k);
    }
    if ui.button("Add pressure range").clicked() {
        let last = p.tabs.last().unwrap().clone();
        p.tabs.push(Tab { min_pressure: last.max_pressure, max_pressure: last.max_pressure * 2.0, ..last });
    }
}

fn case(d: &mut Doc, ui: &mut Ui, i: usize) {
    let m = &mut d.project.designs[i].motor;
    theme::name(ui, "Motor name", &mut m.name);
    let h = &mut m.hardware;
    theme::num(ui, "Case diameter", &mut h.case_diameter, 1e3, "mm", 0.1, 1e5);
    theme::num(ui, "Case length", &mut h.case_length, 1e3, "mm", 0.1, 1e6);
    if theme::num(ui, "Hardware mass", &mut h.mass, 1e3, "g", 0.0, 1e8) {
        h.estimated = false;
    }
    theme::num(ui, "First grain offset", &mut h.forward_offset, 1e3, "mm", 0.0, 1e6);
    theme::heading(ui, "Estimate");
    let guess = h.has_estimated_mass();
    if theme::choice(ui, "Case material", &mut h.material, &theme::options(&CaseMaterial::ALL)) && guess {
        // A measured mass stays until the button is pressed.
        h.mass = h.estimated_mass();
        h.estimated = true;
    }
    if ui.button("Estimate from grains").clicked() {
        *h = rc_motor::Hardware::estimate(&m.grains, h.material);
    }
    if h.has_estimated_mass() {
        theme::notice(ui, theme::WARN, "The hardware mass is an estimate.");
    }
    ui.label(theme::dim("openMotor files do not contain the case. Enter the real size and mass: the flight uses them.").size(11.5));
}

fn limits(d: &mut Doc, ui: &mut Ui, i: usize) {
    let c = &mut d.project.designs[i].motor.config;
    theme::num(ui, "Max pressure", &mut c.max_pressure, 1e-6, "MPa", 0.0, 1e4);
    theme::num(ui, "Max mass flux", &mut c.max_mass_flux, 1.0, "kg/(m²·s)", 0.0, 1e6);
    theme::num(ui, "Max core Mach", &mut c.max_mach, 1.0, "", 0.0, 1.0);
    theme::num(ui, "Min port/throat", &mut c.min_port_throat, 1.0, "", 0.0, 100.0);
    theme::heading(ui, "Simulation");
    theme::num(ui, "Ambient pressure", &mut c.ambient_pressure, 1e-3, "kPa", 0.0, 1e4);
    theme::num(ui, "Time step", &mut c.timestep, 1e3, "ms", 0.1, 100.0);
    theme::num(ui, "Burnout web", &mut c.burnout_web, 1e3, "mm", 0.001, 10.0);
    theme::num(ui, "Burnout thrust", &mut c.burnout_thrust, 1.0, "%", 0.0, 50.0);
    let mut dim = c.map_dim as u32;
    theme::count(ui, "Grain map size", &mut dim, 100, 2000);
    c.map_dim = dim as usize;
}

fn alerts(d: &Doc, ui: &mut Ui) {
    let Some(b) = d.burn() else { return };
    if b.result.alerts.is_empty() {
        return;
    }
    theme::heading(ui, "Checks");
    for a in &b.result.alerts {
        let color = if a.level == Level::Error { theme::BAD } else { theme::WARN };
        let text = if a.location.is_empty() { a.text.clone() } else { format!("{}: {}", a.location, a.text) };
        theme::notice(ui, color, &text);
    }
}

/// Result row for the timeline: step index, regression, and whether it is thrusting.
fn now(d: &Doc) -> Option<(usize, Vec<f64>, bool)> {
    let r = &d.burn()?.result;
    let t = d.time?;
    let i = r.time.partition_point(|x| *x <= t).saturating_sub(1);
    Some((i, r.regression.get(i)?.clone(), r.force.get(i).is_some_and(|f| *f > 0.0) && t < r.burn_time()))
}

pub fn stage(app: &mut App, ui: &mut Ui, body: Rect, stage: Rect) {
    let d = app.doc();
    // Small windows give the summary and chart the room they need first.
    let split = stage.bottom() - (stage.height() * 0.48).max(285.0).min(stage.height() * 0.64);
    let upper = Rect::from_min_max(stage.min, pos2(stage.right(), split - 6.0));
    let lower = Rect::from_min_max(pos2(stage.left(), split), stage.max);
    let state = now(d);
    if d.design < d.project.designs.len() {
        let free = Rect::from_min_max(upper.min, pos2(upper.right(), upper.bottom() - 40.0));
        let key = format!("{}|{:?}|{}|{:?}", d.design, d.part, d.cut, state.as_ref().map(|s| s.0));
        view::viewport(d, ui, body, free, key, |d| {
            let m = d.project.designs[d.design].motor.clone();
            let selected = if let MotorPart::Grain(i) = d.part { Some(i) } else { None };
            scene::motor(&m, state.as_ref().map(|s| (s.1.as_slice(), s.2)), selected, d.cut, &mut d.fields)
        });
        view::gizmo(d, ui, upper);
        view::nav_bar(d, ui, upper, true);
    }
    crate::chrome::floating(ui, lower, "plots", |ui| plots(d, ui));
}

fn plots(d: &mut Doc, ui: &mut Ui) {
    let Some(b) = d.burn().cloned() else {
        ui.label(theme::dim("No motor selected."));
        return;
    };
    let r = &b.result;
    summary(ui, r);
    ui.horizontal_wrapped(|ui| {
        for (i, n) in PLOTS.iter().enumerate() {
            if ui.selectable_label(d.motor_plot == i, *n).clicked() {
                d.motor_plot = i;
            }
        }
    });
    let mut lines = series(r, d.motor_plot);
    let mut marks = vec![];
    if let (0, Some(t)) = (d.motor_plot, &b.test) {
        lines[0].0 = "Theory".into();
        lines.push(("Measured".into(), t.trace()));
        marks = vec![(0.0, String::new()), (t.end - t.start, String::new())];
    }
    let unit = ["N", "MPa", "", "kg/(m²·s)", "mm", "g"][d.motor_plot];
    let label = if unit.is_empty() { PLOTS[d.motor_plot].to_string() } else { format!("{} ({unit})", PLOTS[d.motor_plot]) };
    chart(ui, ("motor", d.motor_plot, d.design), &label, lines, d.time, &marks);
}

/// Every headline number of the burn, in as many aligned columns as fit.
fn summary(ui: &mut Ui, r: &MotorResult) {
    let ported = |text: String| if r.port_ratio.is_some() { text } else { "–".into() };
    let flux_grain = r.peak_mass_flux_grain().map_or(String::new(), |g| format!(" Highest in grain {}.", g + 1));
    let cells: [(&str, String, &str); 12] = [
        ("Impulse", format!("{:.0} N·s", r.impulse()), "Total impulse."),
        ("Average thrust", format!("{:.0} N", r.average_thrust()), "Mean thrust over the burn."),
        ("Burn", format!("{:.2} s", r.burn_time()), "Burn time."),
        ("Isp", format!("{:.0} s", r.isp()), "Delivered specific impulse."),
        ("Propellant", format!("{:.0} g", r.propellant_mass() * 1e3), "Propellant mass before the burn."),
        ("Volume loading", format!("{:.2}%", r.initial_volume_loading()), "Share of the grains' outer volume that is propellant before the burn."),
        ("Average pressure", format!("{:.2} MPa", r.average_pressure() / 1e6), "Mean chamber pressure over the burn."),
        ("Peak pressure", format!("{:.2} MPa", r.peak_pressure() / 1e6), "Highest chamber pressure."),
        ("Kn initial / peak", format!("{:.0} / {:.0}", r.initial_kn(), r.peak_kn()), "Burning area over throat area."),
        ("Port/throat", ported(format!("{:.2}", r.port_ratio.unwrap_or(0.0))), "Aft grain's port area over throat area before the burn."),
        ("Cf ideal / actual", format!("{:.2} / {:.2}", r.ideal_cf, r.delivered_cf), "Thrust coefficient at the average pressure, without and with nozzle losses."),
        ("Peak mass flux", ported(format!("{:.0} kg/(m²·s)", r.peak_mass_flux())), &format!("Highest mass flux in any core.{flux_grain}")),
    ];
    ui.horizontal_top(|ui| {
        let space = ui.spacing().item_spacing.x;
        let name = r.designation();
        let class: String = name.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let cell = ui.allocate_ui(vec2(74.0, 30.0), |ui| {
            ui.set_width(74.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(&name).strong().size(18.0).color(theme::ACCENT));
                if r.impulse() >= 1.25 {
                    ui.label(theme::dim(format!("{:.0}% of {class}", r.class_fraction() * 100.0)).size(10.5));
                }
            });
        });
        theme::tip(cell.response, &name, "Class letter and average thrust. The percentage is how far the impulse lies between the bottom and top of the class.");
        let columns = [6, 4, 3, 2].into_iter().find(|n| ui.available_width() / *n as f32 >= 98.0).unwrap_or(2);
        let w = ui.available_width() / columns as f32 - space;
        ui.vertical(|ui| {
            for line in cells.chunks(columns) {
                ui.horizontal(|ui| {
                    for (name, v, text) in line {
                        let cell = ui.allocate_ui(vec2(w, 28.0), |ui| {
                            ui.set_width(w);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(theme::dim(*name).size(10.5));
                                ui.label(RichText::new(v).size(13.0));
                            });
                        });
                        theme::tip(cell.response, name, text);
                    }
                });
            }
        });
    });
}

/// Shared chart style: one y axis, a legend only when there is something to tell apart.
pub fn chart(ui: &mut Ui, id: impl std::hash::Hash, y: &str, lines: Vec<(String, Vec<[f64; 2]>)>, cursor: Option<f64>, marks: &[(f64, String)]) {
    let fit = ui
        .horizontal(|ui| {
            ui.label(theme::dim(y).size(11.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.small_button("Fit chart");
                theme::tip(r, "Fit chart", "Show the whole curve. Drag with the right button to zoom into a part of it.").clicked()
            })
            .inner
        })
        .inner;
    let many = lines.len() > 1;
    // A cursor outside the data would stretch the axis.
    let xs = || lines.iter().flat_map(|l| &l.1).map(|q| q[0]);
    let (first, last) = (xs().fold(f64::INFINITY, f64::min), xs().fold(f64::NEG_INFINITY, f64::max));
    let cursor = cursor.filter(|t| (first..=last).contains(t));
    let mut plot = Plot::new(egui::Id::new(id))
        .allow_scroll(false)
        .allow_drag(false)
        .allow_boxed_zoom(true)
        .show_background(false)
        .set_margin_fraction(vec2(0.01, 0.08))
        // Few enough lines that each keeps its number, even in a small window.
        .y_grid_spacer(|g| {
            let rough = (g.bounds.1 - g.bounds.0).max(1e-12) / 5.0;
            let ten = 10f64.powf(rough.log10().floor());
            let step = ten * [1.0, 2.0, 5.0].into_iter().find(|k| k * ten >= rough).unwrap_or(10.0);
            let (from, to) = ((g.bounds.0 / step).ceil() as i64, (g.bounds.1 / step).floor() as i64);
            (from..=to).map(|i| GridMark { value: i as f64 * step, step_size: step }).collect()
        })
        .custom_y_axes(vec![AxisHints::new_y().label_spacing(egui::Rangef::new(11.0, 18.0))])
        .x_axis_label("Time (s)")
        .label_formatter(move |name, p| {
            let v = format!("{:.2} s\n{}", p.x, theme::significant(p.y));
            if name.is_empty() { v } else { format!("{name}\n{v}") }
        });
    if many {
        plot = plot.legend(Legend::default());
    }
    // Grid lines take their colour from the text; keep them behind the data.
    let text = ui.visuals().text_color();
    ui.visuals_mut().override_text_color = Some(text.gamma_multiply(0.62));
    plot.show(ui, |p| {
        if fit {
            p.set_auto_bounds(true);
        }
        for (t, name) in marks {
            p.vline(VLine::new(name.clone(), *t).color(theme::LINE).width(1.0_f32).allow_hover(false));
        }
        for (i, (name, pts)) in lines.into_iter().enumerate() {
            let low = pts.iter().all(|q| q[1] >= 0.0);
            let mut line = Line::new(name, PlotPoints::from(pts)).color(theme::SERIES[i % theme::SERIES.len()]).width(2.0_f32);
            if !many && low {
                line = line.fill(0.0_f32).fill_alpha(0.12_f32);
            }
            p.line(line);
        }
        if let Some(t) = cursor {
            p.vline(VLine::new("", t).color(theme::TEXT).width(1.0_f32).allow_hover(false));
        }
    });
}

fn series(r: &MotorResult, which: usize) -> Vec<(String, Vec<[f64; 2]>)> {
    let one = |v: &[f64], k: f64| r.time.iter().zip(v).map(|(t, v)| [*t, v * k]).collect::<Vec<_>>();
    let each = |v: &[Vec<f64>], k: f64| {
        let grains = v.first().map_or(0, Vec::len);
        (0..grains)
            .map(|g| (format!("Grain {}", g + 1), r.time.iter().zip(v).map(|(t, s)| [*t, s[g] * k]).collect()))
            .collect()
    };
    match which {
        0 => vec![("Thrust".into(), one(&r.force, 1.0))],
        1 => vec![("Pressure".into(), one(&r.pressure, 1e-6))],
        2 => vec![("Kn".into(), one(&r.kn, 1.0))],
        3 => each(&r.mass_flux, 1.0),
        4 => each(&r.regression, 1e3),
        _ => each(&r.mass, 1e3),
    }
}
