//! Rocket workspace: the component tree, its properties and stability.
use crate::app::App;
use crate::chrome::{panel_title, tree_row, Row};
use crate::doc::Doc;
use crate::{scene, theme, view};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui};
use rc_flight::*;

fn icon(c: &Component) -> &'static str {
    match &c.kind {
        Kind::Stage { .. } => "stage",
        Kind::Transition(t) => if t.nose { "nose" } else { "transition" },
        Kind::BodyTube { .. } => "tube",
        Kind::InnerTube { .. } => "inner",
        Kind::Fins(_) => "fins",
        Kind::LaunchLug { .. } => "lug",
        Kind::RailButton { .. } => "button",
        Kind::Ring { .. } => "ring",
        Kind::Recovery { .. } => "chute",
        Kind::ShockCord { .. } => "cord",
        Kind::Mass { .. } => "mass",
    }
}

pub fn browser(app: &mut App, ui: &mut Ui) {
    let d = app.doc();
    let mut parts = 0;
    d.project.rocket.stages.iter().for_each(|s| s.walk(&mut |_| parts += 1));
    panel_title(ui, "Browser", &format!("{parts} parts"));
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let name = d.project.rocket.name.clone();
        if tree_row(ui, Row { icon: "rocket", text: &name, selected: d.component.is_none(), ..Row::default() }).clicked {
            d.component = None;
        }
        let stages = d.project.rocket.stages.clone();
        for s in &stages {
            branch(d, ui, s, 1);
        }
    });
}

fn branch(d: &mut Doc, ui: &mut Ui, c: &Component, depth: usize) {
    let key = format!("part{}", c.id);
    let open = !d.collapsed.contains(&key);
    let motor = c.mount().and_then(|m| m.motors.get(&d.config)).map(|m| d.motor_label(&m.motor));
    let hit = tree_row(ui, Row {
        depth,
        icon: icon(c),
        text: &c.name,
        selected: d.component == Some(c.id),
        open: (!c.children.is_empty()).then_some(open),
        eye: Some(!d.hidden.contains(&c.id)),
        ..Row::default()
    });
    if hit.eye {
        if !d.hidden.remove(&c.id) {
            d.hidden.insert(c.id);
        }
    } else if hit.toggled {
        if open { d.collapsed.insert(key) } else { d.collapsed.remove(&key) };
    } else if hit.clicked {
        d.component = Some(c.id);
    }
    if let Some(m) = motor {
        if tree_row(ui, Row { depth: depth + 1, icon: "motor", text: &m, ..Row::default() }).clicked {
            d.component = Some(c.id);
        }
    }
    if open {
        for k in &c.children {
            branch(d, ui, k, depth + 1);
        }
    }
}

pub fn inspector(app: &mut App, ui: &mut Ui) {
    let d = app.doc();
    let before = d.project.rocket.clone();
    let title = d.component.and_then(|c| before.find(c)).map_or(("Rocket".to_string(), "rocket"), |c| (c.type_name().into(), icon(c)));
    panel_title(ui, &title.0, "");
    let mut go_design = None;
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| match d.component {
        None => overview(d, ui),
        Some(id) => {
            let choices = d.motor_choices();
            let config = d.config.clone();
            let designs: Vec<String> = d.project.designs.iter().map(|x| x.key()).collect();
            let size = {
                let l = Layout::new(&before);
                l.index_of(id).map(|i| (2.0 * l.parts[i].fore, 2.0 * l.parts[i].aft, l.parts[i].parent.is_some(), mass::part(&l, i).m))
            };
            d.project.rocket.edit(id, |c| {
                component(ui, c, size, &config);
                if let Some(slot) = c.mount_slot() {
                    go_design = mount(ui, slot, &config, &choices, &designs);
                }
                common(ui, c);
            });
        }
    });
    if d.project.rocket != before && d.pending.is_none() {
        d.mark(format!("Edit {}", title.0.to_lowercase()), title.1);
    }
    if let Some(i) = go_design {
        d.design = i;
        d.space = crate::doc::Space::Motor;
    }
}

fn overview(d: &mut Doc, ui: &mut Ui) {
    let s = d.statics().copied().unwrap_or_default();
    let r = &mut d.project.rocket;
    theme::name(ui, "Name", &mut r.name);
    theme::heading(ui, "Flight configuration");
    let all: Vec<_> = r.configs.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
    theme::choice(ui, "Configuration", &mut d.config, &all);
    let stages: Vec<String> = r.stages.iter().map(|s| s.name.clone()).collect();
    if let Some(c) = r.configs.iter_mut().find(|c| c.id == d.config) {
        theme::name(ui, "Name ", &mut c.name);
        if stages.len() > 1 {
            c.stages.resize(stages.len(), true);
            for (on, name) in c.stages.iter_mut().zip(&stages) {
                theme::row(ui, name, |ui| ui.checkbox(on, "Flies"));
            }
        }
    }
    theme::heading(ui, "On the pad");
    for (k, v) in [
        ("Length", format!("{:.0} mm", s.length * 1e3)),
        ("Diameter", format!("{:.1} mm", s.diameter * 1e3)),
        ("Mass with motor", format!("{:.0} g", s.mass * 1e3)),
        ("Mass without motor", format!("{:.0} g", s.dry_mass * 1e3)),
        ("CG from nose", format!("{:.0} mm", s.cg * 1e3)),
        ("CG after burnout", format!("{:.0} mm", s.cg_burnout * 1e3)),
        ("CP at Mach 0.3", format!("{:.0} mm", s.cp * 1e3)),
        ("Drag coefficient", format!("{:.3}", s.cd)),
    ] {
        theme::value(ui, k, v);
    }
    theme::heading(ui, "Surface");
    theme::row(ui, "Laminar flow", |ui| ui.checkbox(&mut d.project.rocket.perfect_finish, "Perfect finish"));
}

const BIG: f64 = 1e5;

fn mm(ui: &mut Ui, label: &str, v: &mut f64) {
    theme::num(ui, label, v, 1e3, "mm", 0.0, BIG);
}

/// Radii are stored; diameters are shown.
fn diameter(ui: &mut Ui, label: &str, r: &mut f64) {
    theme::num(ui, label, r, 2e3, "mm", 0.0, BIG);
}

fn auto_diameter(ui: &mut Ui, label: &str, v: &mut Auto, now: f64) {
    let mut auto = v.is_none();
    let mut r = v.unwrap_or(now / 2.0);
    if auto {
        theme::value(ui, label, format!("{} mm", theme::significant(now * 1e3)));
    } else {
        diameter(ui, label, &mut r);
        *v = Some(r);
    }
    theme::row(ui, "", |ui| {
        if ui.checkbox(&mut auto, "Automatic").changed() {
            *v = if auto { None } else { Some(r) };
        }
    });
}

fn component(ui: &mut Ui, c: &mut Component, size: Option<(f64, f64, bool, f64)>, config: &str) {
    theme::name(ui, "Name", &mut c.name);
    let (fore, aft, _, _) = size.unwrap_or_default();
    let has_length = !matches!(c.kind, Kind::Stage { .. } | Kind::Fins(_) | Kind::RailButton { .. });
    if has_length {
        mm(ui, "Length", &mut c.length);
    }
    match &mut c.kind {
        Kind::Stage { separation, per_config } => {
            let s = per_config.get_mut(config).unwrap_or(separation);
            theme::heading(ui, "Separates from the stage above");
            theme::choice(ui, "When", &mut s.event, &theme::options(&SeparationEvent::ALL));
            theme::num(ui, "Delay", &mut s.delay, 1.0, "s", 0.0, 1e4);
            if matches!(s.event, SeparationEvent::AltitudeAscending | SeparationEvent::AltitudeDescending) {
                theme::num(ui, "Altitude", &mut s.altitude, 1.0, "m", 0.0, BIG);
            }
        }
        Kind::Transition(t) => {
            if theme::choice(ui, "Shape", &mut t.shape, &theme::options(&NoseShape::ALL)) {
                t.param = t.shape.default_param();
            }
            let top = match t.shape {
                NoseShape::Conical | NoseShape::Ellipsoid => 0.0,
                NoseShape::Haack => 1.0 / 3.0,
                _ => 1.0,
            };
            if top > 0.0 {
                theme::num(ui, "Shape parameter", &mut t.param, 1.0, "", 0.0, top);
            }
            if t.nose {
                auto_diameter(ui, "Base diameter", &mut t.aft, aft);
            } else {
                auto_diameter(ui, "Forward diameter", &mut t.fore, fore);
                auto_diameter(ui, "Aft diameter", &mut t.aft, aft);
            }
            theme::row(ui, "Solid", |ui| ui.checkbox(&mut t.filled, ""));
            if !t.filled {
                mm(ui, "Wall thickness", &mut t.thickness);
            }
            let shoulder = |ui: &mut Ui, name: &str, s: &mut Shoulder| {
                ui.push_id(name, |ui| {
                    theme::heading(ui, name);
                    diameter(ui, "Diameter", &mut s.radius);
                    mm(ui, "Length", &mut s.length);
                    mm(ui, "Thickness", &mut s.thickness);
                    theme::row(ui, "End capped", |ui| ui.checkbox(&mut s.capped, ""));
                });
            };
            if !t.nose {
                shoulder(ui, "Forward shoulder", &mut t.fore_shoulder);
            }
            shoulder(ui, "Aft shoulder", &mut t.aft_shoulder);
        }
        Kind::BodyTube { radius, thickness, filled, .. } => {
            auto_diameter(ui, "Outer diameter", radius, fore);
            theme::row(ui, "Solid", |ui| ui.checkbox(filled, ""));
            if !*filled {
                mm(ui, "Wall thickness", thickness);
            }
        }
        Kind::InnerTube { radius, thickness, cluster, scale, rotation, .. } => {
            diameter(ui, "Outer diameter", radius);
            mm(ui, "Wall thickness", thickness);
            theme::heading(ui, "Cluster");
            const NAMES: [&str; 14] = [
                "single", "double", "3-row", "4-row", "3-ring", "4-ring", "5-ring", "6-ring", "3-star", "4-star", "5-star", "6-star", "9-star", "9-grid",
            ];
            let all: Vec<_> = NAMES.iter().map(|n| (ork::cluster(n), n.to_string())).collect();
            theme::choice(ui, "Arrangement", cluster, &all);
            if cluster.len() > 1 {
                theme::num(ui, "Spacing", scale, 100.0, "%", 1.0, 1e3);
                theme::num(ui, "Rotation", rotation, 180.0 / std::f64::consts::PI, "°", -360.0, 360.0);
            }
        }
        Kind::Fins(f) => {
            theme::count(ui, "Number of fins", &mut f.count, 1, 16);
            let mut shape = match f.planform {
                Planform::Trapezoid { .. } => 0,
                Planform::Elliptical { .. } => 1,
                Planform::Freeform { .. } => 2,
            };
            let all = ["Trapezoid", "Elliptical", "Freeform"].iter().enumerate().map(|(i, n)| (i, n.to_string())).collect::<Vec<_>>();
            if theme::choice(ui, "Planform", &mut shape, &all) {
                let (root, height) = (f.planform.root(), f.planform.span());
                f.planform = match shape {
                    0 => Planform::Trapezoid { root, tip: root * 0.4, sweep: root * 0.5, height },
                    1 => Planform::Elliptical { root, height },
                    _ => Planform::Freeform { points: f.planform.points() },
                };
            }
            match &mut f.planform {
                Planform::Trapezoid { root, tip, sweep, height } => {
                    mm(ui, "Root chord", root);
                    mm(ui, "Tip chord", tip);
                    mm(ui, "Height", height);
                    theme::num(ui, "Sweep", sweep, 1e3, "mm", -BIG, BIG);
                }
                Planform::Elliptical { root, height } => {
                    mm(ui, "Root chord", root);
                    mm(ui, "Height", height);
                }
                Planform::Freeform { points } => freeform(ui, points),
            }
            mm(ui, "Thickness", &mut f.thickness);
            theme::choice(ui, "Cross-section", &mut f.section, &theme::options(&FinSection::ALL));
            let deg = 180.0 / std::f64::consts::PI;
            theme::num(ui, "Cant", &mut f.cant, deg, "°", -15.0, 15.0);
            theme::num(ui, "Rotation", &mut f.rotation, deg, "°", -360.0, 360.0);
            theme::heading(ui, "Through-the-wall tab");
            mm(ui, "Tab length", &mut f.tab_length);
            mm(ui, "Tab height", &mut f.tab_height);
            mm(ui, "Tab offset", &mut f.tab_offset);
        }
        Kind::LaunchLug { radius, thickness, count, spacing } => {
            diameter(ui, "Outer diameter", radius);
            mm(ui, "Wall thickness", thickness);
            theme::count(ui, "Count", count, 1, 16);
            mm(ui, "Spacing", spacing);
        }
        Kind::RailButton { outer, inner, height, base, flange, count, spacing } => {
            mm(ui, "Outer diameter", outer);
            mm(ui, "Inner diameter", inner);
            mm(ui, "Height", height);
            mm(ui, "Base height", base);
            mm(ui, "Flange height", flange);
            theme::count(ui, "Count", count, 1, 16);
            mm(ui, "Spacing", spacing);
        }
        Kind::Ring { kind, outer, inner, thickness, count, spacing } => {
            let all = [RingKind::CenteringRing, RingKind::Bulkhead, RingKind::EngineBlock, RingKind::Coupler];
            theme::choice(ui, "Type", kind, &theme::options(&all));
            auto_diameter(ui, "Outer diameter", outer, fore);
            match kind {
                RingKind::CenteringRing => ui.push_id("inner", |ui| auto_diameter(ui, "Inner diameter", inner, 0.0)).inner,
                RingKind::Bulkhead => {}
                _ => mm(ui, "Wall thickness", thickness),
            }
            theme::count(ui, "Count", count, 1, 16);
            if *count > 1 {
                mm(ui, "Spacing", spacing);
            }
        }
        Kind::Recovery { device, radius } => {
            diameter(ui, "Packed diameter", radius);
            match &mut device.canopy {
                Canopy::Parachute { diameter, lines, line_length, .. } => {
                    mm(ui, "Canopy diameter", diameter);
                    theme::count(ui, "Lines", lines, 0, 64);
                    mm(ui, "Line length", line_length);
                }
                Canopy::Streamer { length, width } => {
                    mm(ui, "Strip length", length);
                    mm(ui, "Strip width", width);
                }
            }
            let mut custom = device.cd.is_some();
            let standard = device.drag_coefficient(c.density);
            theme::row(ui, "Drag coefficient", |ui| {
                if ui.checkbox(&mut custom, "").changed() {
                    device.cd = custom.then_some(standard);
                }
                match &mut device.cd {
                    Some(cd) => {
                        theme::field(ui, "Drag coefficient", cd, 1.0, "", 0.0, 10.0);
                    }
                    None => {
                        ui.label(format!("{standard:.2} (standard)"));
                    }
                }
            });
            theme::heading(ui, "Deployment");
            let p = device.per_config.get_mut(config).unwrap_or(&mut device.deploy);
            theme::choice(ui, "When", &mut p.event, &theme::options(&DeployEvent::ALL));
            if p.event == DeployEvent::Altitude {
                theme::num(ui, "Altitude", &mut p.altitude, 1.0, "m", 0.0, BIG);
            }
            theme::num(ui, "Delay", &mut p.delay, 1.0, "s", 0.0, 1e4);
        }
        Kind::ShockCord { cord_length, radius } => {
            mm(ui, "Cord length", cord_length);
            diameter(ui, "Packed diameter", radius);
        }
        Kind::Mass { mass, radius } => {
            theme::num(ui, "Mass", mass, 1e3, "g", 0.0, 1e8);
            diameter(ui, "Diameter", radius);
        }
    }
    if let Some((_, _, true, _)) = size {
        theme::heading(ui, "Position");
        theme::choice(ui, "Relative to", &mut c.anchor, &theme::options(&Anchor::ALL));
        theme::num(ui, "Offset", &mut c.offset, 1e3, "mm", -BIG, BIG);
    }
    if let Some((_, _, _, m)) = size {
        theme::value(ui, "Part mass", format!("{:.1} g", m * 1e3));
    }
}

/// Motor choice for this mount. Returns a design to open in the motor workspace.
fn mount(ui: &mut Ui, slot: &mut Option<Mount>, config: &str, choices: &[(String, String)], designs: &[String]) -> Option<usize> {
    theme::heading(ui, "Motor mount");
    let mut on = slot.is_some();
    theme::row(ui, "Holds a motor", |ui| {
        if ui.checkbox(&mut on, "").changed() {
            *slot = on.then(Mount::default);
        }
    });
    let m = slot.as_mut()?;
    theme::num(ui, "Overhang", &mut m.overhang, 1e3, "mm", -BIG, BIG);
    let mut key = m.motors.get(config).map_or(String::new(), |x| x.motor.clone());
    let mut all = vec![(String::new(), "None".to_string())];
    all.extend_from_slice(choices);
    if !key.is_empty() && !all.iter().any(|c| c.0 == key) {
        all.push((key.clone(), format!("{key} (missing)")));
    }
    if theme::choice(ui, "Motor", &mut key, &all) {
        if key.is_empty() {
            m.motors.remove(config);
        } else {
            m.motors
                .entry(config.into())
                .and_modify(|x| x.motor = key.clone())
                .or_insert(MountedMotor { motor: key.clone(), delay: None, ignition: Ignition::Automatic, ignition_delay: 0.0 });
        }
    }
    let x = m.motors.get_mut(config)?;
    let mut charge = x.delay.is_some();
    theme::row(ui, "Ejection charge", |ui| {
        if ui.checkbox(&mut charge, "").changed() {
            x.delay = charge.then_some(5.0);
        }
        if let Some(t) = &mut x.delay {
            theme::field(ui, "Ejection delay", t, 1.0, "s", 0.0, 1e3);
        }
    });
    theme::choice(ui, "Ignition", &mut x.ignition, &theme::options(&Ignition::ALL));
    theme::num(ui, "Ignition delay", &mut x.ignition_delay, 1.0, "s", 0.0, 1e3);
    let design = designs.iter().position(|k| *k == x.motor)?;
    ui.button("Edit this motor").clicked().then_some(design)
}

/// Material, finish, colour and overrides.
fn common(ui: &mut Ui, c: &mut Component) {
    if !matches!(c.kind, Kind::Stage { .. }) {
        theme::heading(ui, "Material");
        if !matches!(c.kind, Kind::Mass { .. }) {
            let (unit, scale) = match c.kind {
                Kind::Recovery { .. } => ("g/m²", 1e3),
                Kind::ShockCord { .. } => ("g/m", 1e3),
                _ => ("kg/m³", 1.0),
            };
            if scale == 1.0 {
                const LIST: [(&str, f64); 12] = [
                    ("Cardboard", 680.0), ("Kraft phenolic", 950.0), ("Blue tube", 1300.0), ("Fiberglass", 1850.0), ("Carbon fiber", 1780.0),
                    ("Balsa", 170.0), ("Plywood (birch)", 630.0), ("Polystyrene", 1050.0), ("PLA", 1250.0), ("ABS", 1050.0), ("Delrin", 1420.0), ("Aluminum", 2700.0),
                ];
                let mut now = c.material.clone();
                let mut all: Vec<_> = LIST.iter().map(|m| (m.0.to_string(), m.0.to_string())).collect();
                if !all.iter().any(|a| a.0 == now) {
                    all.push((now.clone(), now.clone()));
                }
                if theme::choice(ui, "Material", &mut now, &all) {
                    c.density = LIST.iter().find(|m| m.0 == now).map_or(c.density, |m| m.1);
                    c.material = now;
                }
            } else {
                theme::name(ui, "Material", &mut c.material);
            }
            theme::num(ui, "Density", &mut c.density, scale, unit, 0.0, 1e6);
        }
        const FINISH: [(f64, &str); 9] = [
            (500e-6, "Rough"), (250e-6, "Rough unfinished"), (150e-6, "Unfinished"), (60e-6, "Regular paint"), (20e-6, "Smooth paint"),
            (5e-6, "Optimum paint"), (2e-6, "Polished"), (0.5e-6, "Finely polished"), (0.0, "Mirror"),
        ];
        if c.is_airframe() || matches!(c.kind, Kind::Fins(_) | Kind::LaunchLug { .. }) {
            let all: Vec<_> = FINISH.iter().map(|f| (f.0, f.1.to_string())).collect();
            theme::choice(ui, "Finish", &mut c.roughness, &all);
        }
        theme::row(ui, "Colour", |ui| ui.color_edit_button_srgb(&mut c.color));
    }
    theme::heading(ui, "Overrides");
    for (label, o, scale, unit, start) in [
        ("Mass", &mut c.mass_override, 1e3, "g", 0.1),
        ("CG from front", &mut c.cg_override, 1e3, "mm", 0.0),
        ("Drag coefficient ", &mut c.cd_override, 1.0, "", 0.5),
    ] {
        ui.push_id(label, |ui| {
            let mut on = o.value.is_some();
            theme::row(ui, label, |ui| {
                if ui.checkbox(&mut on, "").changed() {
                    o.value = on.then_some(start);
                }
                if let Some(v) = &mut o.value {
                    theme::field(ui, label, v, scale, unit, 0.0, 1e8);
                }
            });
            if on {
                theme::row(ui, "", |ui| ui.checkbox(&mut o.with_children, "Include contents"));
            }
        });
    }
}

fn freeform(ui: &mut Ui, points: &mut Vec<[f64; 2]>) {
    // Outline preview.
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
    let w = points.iter().map(|p| p[0]).fold(1e-6, f64::max) - points.iter().map(|p| p[0]).fold(0.0, f64::min);
    let h = points.iter().map(|p| p[1]).fold(1e-6, f64::max);
    let k = ((r.width() - 16.0) as f64 / w).min((r.height() - 12.0) as f64 / h);
    let at = |p: &[f64; 2]| pos2(r.left() + 8.0 + (p[0] * k) as f32, r.bottom() - 6.0 - (p[1] * k) as f32);
    let pts: Vec<_> = points.iter().map(at).collect();
    ui.painter().add(egui::Shape::closed_line(pts.clone(), Stroke::new(1.5_f32, theme::ACCENT)));
    pts.iter().for_each(|p| {
        ui.painter().circle_filled(*p, 2.5, theme::TEXT);
    });
    let n = points.len();
    let (mut add, mut gone) = (None, None);
    for (i, p) in points.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                for k in 0..2 {
                    // The outline starts and ends on the body.
                    let fixed = (k == 1 && (i == 0 || i == n - 1)) || i == 0;
                    let mut v = p[k] * 1e3;
                    let w = egui::DragValue::new(&mut v).speed(0.2).suffix(" mm").custom_formatter(|x, _| theme::significant(x));
                    if ui.add_enabled_ui(!fixed, |ui| ui.add_sized(vec2(78.0, 20.0), w)).inner.changed() {
                        p[k] = if k == 1 { v.max(0.0) } else { v } / 1e3;
                    }
                }
                if i + 1 < n && ui.small_button("+").on_hover_text("Insert a point after this one").clicked() {
                    add = Some(i);
                }
                if i > 0 && i + 1 < n && n > 3 && ui.small_button("×").on_hover_text("Remove this point").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = add {
        let (a, b) = (points[i], points[i + 1]);
        points.insert(i + 1, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    }
    if let Some(i) = gone {
        points.remove(i);
    }
}

pub fn stage(app: &mut App, ui: &mut Ui, body: Rect, stage: Rect) {
    let d = app.doc();
    let card = 60.0;
    let free = Rect::from_min_max(pos2(stage.left(), stage.top() + card + 8.0), pos2(stage.right(), stage.bottom() - 48.0));
    let mut hidden: Vec<u32> = d.hidden.iter().copied().collect();
    hidden.sort();
    let key = format!("{:?}|{}|{}|{hidden:?}", d.component, d.cut, d.config);
    view::viewport(d, ui, body, free, key, |d| {
        let curves = d.curves();
        scene::rocket(&scene::RocketView {
            rocket: &d.project.rocket,
            config: &d.config,
            curves: &curves,
            selected: d.component,
            hidden: &d.hidden,
            cut: d.cut,
        })
    });
    markers(d, ui, body, free);
    stability(d, ui, Rect::from_min_size(stage.min, vec2((stage.width() - 96.0).min(560.0), card)));
    view::gizmo(d, ui, stage);
    view::nav_bar(d, ui, stage, true);
}

/// CG and CP on the rocket axis.
fn markers(d: &Doc, ui: &Ui, body: Rect, clip: Rect) {
    let (Some(s), Some(cam)) = (d.statics(), &d.views[1].camera) else { return };
    let p = ui.painter_at(clip);
    for (x, name, color, dy) in [(s.cg, "CG", theme::TEAL, -1.0), (s.cp, "CP", theme::ACCENT, 1.0)] {
        let q = cam.project([(-x * 1e3) as f32, 0.0, 0.0]);
        let at = body.center() + vec2(q[0], q[1]) * body.height();
        let tip = at + vec2(0.0, dy * 62.0);
        p.line_segment([at, tip], Stroke::new(1.5_f32, color));
        p.circle(at, 5.0, theme::BG, Stroke::new(2.0_f32, color));
        p.circle_filled(at, 1.8, color);
        let g = p.layout_no_wrap(format!("{name}  {:.0} mm", x * 1e3), FontId::proportional(12.0), theme::TEXT);
        let r = Align2::CENTER_CENTER.anchor_size(tip + vec2(0.0, dy * 10.0), g.size() + vec2(12.0, 6.0));
        p.rect(r, 4.0, theme::PANEL, Stroke::new(1.0_f32, color), egui::StrokeKind::Inside);
        p.galley(r.min + vec2(6.0, 3.0), g, Color32::WHITE);
    }
}

/// Stability at a glance: the margin and whether it is enough.
fn stability(d: &Doc, ui: &mut Ui, rect: Rect) {
    let Some(s) = d.statics() else { return };
    ui.painter().rect(rect, 6.0, theme::PANEL, Stroke::new(1.0_f32, theme::LINE), egui::StrokeKind::Inside);
    let (word, color) = match s.stability {
        x if x < 0.0 => ("Unstable", theme::BAD),
        x if x < 1.0 => ("Marginal", theme::WARN),
        x if x > 4.0 => ("Overstable", theme::WARN),
        _ => ("Stable", theme::TEAL),
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(14.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        let item = |ui: &mut Ui, name: &str, v: String, color: Color32, big: f32| {
            ui.vertical(|ui| {
                ui.add_space(if big > 16.0 { 2.0 } else { 6.0 });
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(theme::dim(name).size(11.0));
                ui.label(RichText::new(v).size(big).strong().color(color));
            });
            ui.add_space(14.0);
        };
        item(ui, word, format!("{:.2} cal", s.stability), color, 22.0);
        item(ui, "Mass", format!("{:.0} g", s.mass * 1e3), theme::TEXT, 15.0);
        item(ui, "Length", format!("{:.0} mm", s.length * 1e3), theme::TEXT, 15.0);
        item(ui, "Diameter", format!("{:.1} mm", s.diameter * 1e3), theme::TEXT, 15.0);
        let motors: Vec<String> =
            d.project.rocket.mounts().iter().filter_map(|m| m.mount()?.motors.get(&d.config)).map(|m| d.motor_label(&m.motor)).collect();
        item(ui, "Motor", if motors.is_empty() { "None".into() } else { motors.join(", ") }, theme::TEXT, 13.0);
    });
}
