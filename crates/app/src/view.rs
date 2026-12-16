//! The 3D viewport: camera control, ground grid, axis gizmo and the navigation bar.
use crate::doc::{Doc, Space};
use crate::render::{render, Camera, Scene, P3};
use crate::{chrome, theme};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, PointerButton, Rect, Sense, Stroke, Ui};

/// Draw `build`'s scene over `paint`, centred in `hit`, where the mouse also works.
/// `key` names everything the scene depends on besides the project.
pub fn viewport(d: &mut Doc, ui: &mut Ui, paint: Rect, hit: Rect, key: String, build: impl FnOnce(&mut Doc) -> Scene) {
    let slot = d.space as usize;
    let resp = ui.interact(hit, ui.id().with(("viewport", slot)), Sense::click_and_drag());
    let units = paint.height().max(1.0);
    let before = d.views[slot].camera;
    let mut moving = false;
    if let Some(cam) = &mut d.views[slot].camera {
        let drag = resp.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        let pan = resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Secondary) || shift;
        if drag != egui::Vec2::ZERO {
            moving = true;
            if pan {
                let [r, u, _] = cam.axes();
                for k in 0..3 {
                    cam.target[k] += (-r[k] * drag.x + u[k] * drag.y) * cam.height / units;
                }
            } else {
                cam.yaw -= drag.x * 0.008;
                cam.pitch = (cam.pitch + drag.y * 0.008).clamp(-1.57, 1.57);
            }
        }
        if let Some(at) = resp.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let zoom = (-scroll * 0.004).exp() / pinch;
            if zoom != 1.0 {
                moving = true;
                // Keep the point under the cursor still.
                let off = (at - paint.center()) / units * cam.height * (1.0 - zoom);
                let [r, u, _] = cam.axes();
                for k in 0..3 {
                    cam.target[k] += r[k] * off.x - u[k] * off.y;
                }
                cam.height *= zoom;
            }
        }
    }
    if moving {
        d.views[slot].moved = true;
    }
    if resp.double_clicked() {
        d.views[slot].moved = false;
    }

    let ppp = ui.ctx().pixels_per_point();
    let size = [(paint.width() * ppp) as usize, (paint.height() * ppp) as usize];
    if size[0] < 8 || size[1] < 8 {
        return;
    }
    let smooth = !moving && !d.playing && size[0] * size[1] < 6_000_000;
    let view = &d.views[slot];
    let state = format!("{key}|{size:?}|{smooth}|{}|{}", d.generation, d.at);
    let same = view.drawn == state && before == view.camera && view.moved && d.pending.is_none();
    if !same || view.texture.is_none() {
        let scene = build(d);
        let view = &mut d.views[slot];
        let bounds = scene.bounds();
        // Flames and burnt grains change the extent, so hold the camera while time runs.
        if view.camera.is_none() || (!view.moved && (d.time.is_none() || view.drawn.is_empty())) || resp.double_clicked() {
            let mut cam = view.camera.unwrap_or(Camera { yaw: Camera::ISO.0, pitch: Camera::ISO.1, target: [0.0; 3], height: 1.0 });
            cam.fit(bounds, hit.width() / hit.height());
            cam.height *= paint.height() / hit.height();
            let off = (hit.center() - paint.center()) / units * cam.height;
            let [r, u, _] = cam.axes();
            for k in 0..3 {
                cam.target[k] += -r[k] * off.x + u[k] * off.y;
            }
            view.camera = Some(cam);
        }
        let full = format!("{state}|{:?}|{}|{:?}", view.camera, scene.tris.len(), bounds);
        // A fitted camera recomputes the same picture; skip the pixels then.
        if view.texture.is_none() || view.drawn != full || d.pending.is_some() {
            let img = render(&scene, view.camera.as_ref().unwrap(), size, smooth);
            match &mut view.texture {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => view.texture = Some(ui.ctx().load_texture(format!("view{slot}"), img, egui::TextureOptions::LINEAR)),
            }
            view.drawn = if view.moved { state } else { full };
        }
        if !smooth && !d.playing {
            ui.ctx().request_repaint();
        }
    }
    let view = &d.views[slot];
    let (Some(cam), Some(tex)) = (&view.camera, &view.texture) else { return };
    let painter = ui.painter_at(paint);
    grid(&painter, paint, cam, d.space == Space::Flight);
    painter.image(tex.id(), paint, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

fn screen(paint: Rect, cam: &Camera, p: P3) -> egui::Pos2 {
    let q = cam.project(p);
    paint.center() + vec2(q[0], q[1]) * paint.height()
}

fn grid(p: &egui::Painter, paint: Rect, cam: &Camera, ground: bool) {
    let [_, _, eye] = cam.axes();
    if eye[2].abs() < 0.12 {
        return;
    }
    // Follow the camera horizontally; the plane height is fixed at the ground or the axis.
    let z = if ground { 0.0 } else { -cam.height * 0.12 };
    let lift = (z - cam.target[2]) / eye[2];
    let c = [cam.target[0] + eye[0] * lift, cam.target[1] + eye[1] * lift];
    let step = 10f32.powf((cam.height / 5.0).log10().floor());
    let reach = (cam.height * paint.aspect_ratio().max(1.0) / eye[2].abs().max(0.25) / step).ceil().min(160.0) as i32;
    let (cx, cy) = ((c[0] / step).round(), (c[1] / step).round());
    for i in -reach..=reach {
        let major = |v: f32| (v as i64).rem_euclid(10) == 0;
        let e = reach as f32 * step;
        for (along_x, v) in [(false, cx + i as f32), (true, cy + i as f32)] {
            let w = v * step;
            let (a, b) = if along_x {
                ([cx * step - e, w, z], [cx * step + e, w, z])
            } else {
                ([w, cy * step - e, z], [w, cy * step + e, z])
            };
            let color = if major(v) { theme::GRID } else { theme::GRID.gamma_multiply(0.42) };
            p.line_segment([screen(paint, cam, a), screen(paint, cam, b)], Stroke::new(1.0_f32, color));
        }
    }
}

/// Axis gizmo. Clicking a ball looks along that axis.
pub fn gizmo(d: &mut Doc, ui: &mut Ui, stage: Rect) {
    let slot = d.space as usize;
    let Some(cam) = d.views[slot].camera else { return };
    let c = stage.right_top() + vec2(-42.0, 42.0);
    ui.painter().circle_filled(c, 36.0, theme::PANEL.gamma_multiply(0.7));
    let [r, u, f] = cam.axes();
    let colors = [Color32::from_rgb(226, 92, 88), Color32::from_rgb(112, 186, 96), Color32::from_rgb(92, 138, 232)];
    let mut balls: Vec<(f32, usize, f32)> = (0..3).flat_map(|k| [(f[k], k, 1.0), (-f[k], k, -1.0)]).collect();
    balls.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, k, s) in balls {
        let at = c + vec2(r[k], -u[k]) * 25.0 * s;
        let hit = ui.interact(Rect::from_center_size(at, vec2(16.0, 16.0)), ui.id().with(("axis", k, s as i32)), Sense::click());
        if s > 0.0 {
            ui.painter().line_segment([c, at], Stroke::new(2.0_f32, colors[k]));
            ui.painter().circle_filled(at, 8.0, colors[k]);
            ui.painter().text(at, Align2::CENTER_CENTER, ["X", "Y", "Z"][k], FontId::proportional(10.0), Color32::WHITE);
        } else {
            ui.painter().circle(at, 5.5, theme::PANEL, Stroke::new(1.5_f32, colors[k].gamma_multiply(0.7)));
        }
        if hit.clicked() {
            use std::f32::consts::FRAC_PI_2;
            let (yaw, pitch) = match (k, s > 0.0) {
                (0, p) => (if p { FRAC_PI_2 } else { -FRAC_PI_2 }, 0.0),
                (1, p) => (if p { 2.0 * FRAC_PI_2 } else { 0.0 }, 0.0),
                (_, p) => (0.0, if p { 1.57 } else { -1.57 }),
            };
            look(d, yaw, pitch);
        }
    }
}

fn look(d: &mut Doc, yaw: f32, pitch: f32) {
    let v = &mut d.views[d.space as usize];
    if let Some(c) = &mut v.camera {
        (c.yaw, c.pitch) = (yaw, pitch);
    }
    // Refit in the new direction.
    v.moved = false;
    v.drawn.clear();
}

/// Floating bar with views, section toggle and, where there is one, the time line.
pub fn nav_bar(d: &mut Doc, ui: &mut Ui, stage: Rect, three_d: bool) {
    let end = d.duration();
    let timed = end > 0.0;
    let width: f32 = if three_d { if d.space == Space::Flight { 142.0_f32 } else { 174.0 } } else { 0.0 } + if timed { 330.0 } else { 0.0 };
    if width == 0.0 {
        return;
    }
    let rect = Rect::from_center_size(pos2(stage.center().x, stage.bottom() - 20.0), vec2(width.min(stage.width()), 34.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt("nav"), |ui| {
        ui.painter().rect(rect, 6.0, theme::PANEL, Stroke::new(1.0_f32, theme::LINE), egui::StrokeKind::Inside);
        ui.row_in(rect.shrink2(vec2(6.0, 4.0)), |ui| {
            if three_d {
                if chrome::tool(ui, "fit", "Fit", "Show everything. Double-click the view does the same.", false) {
                    d.views[d.space as usize].moved = false;
                    d.views[d.space as usize].drawn.clear();
                }
                if chrome::tool(ui, "iso", "Perspective corner", "Look from the standard angle.", false) {
                    look(d, Camera::ISO.0, Camera::ISO.1);
                }
                if chrome::tool(ui, "side", "Side view", "Look from the side.", false) {
                    look(d, 0.0, 0.0);
                }
                if chrome::tool(ui, "end", "End view", "Look from the nozzle end.", false) {
                    look(d, -std::f32::consts::FRAC_PI_2, 0.0);
                }
                if d.space != Space::Flight && chrome::tool(ui, "section", "Section", "Cut the model open.", d.cut) {
                    d.cut = !d.cut;
                }
            }
            if timed {
                let icon = if d.playing { "pause" } else { "play" };
                if chrome::tool(ui, icon, "Play", "Run the burn or flight. Space does the same.", d.playing) {
                    d.playing = !d.playing;
                    if d.playing && d.time.is_none_or(|t| t >= end) {
                        d.time = Some(0.0);
                    }
                }
                let mut t = d.time.unwrap_or(0.0);
                ui.spacing_mut().slider_width = (ui.available_width() - 74.0).max(60.0);
                let s = ui.add(egui::Slider::new(&mut t, 0.0..=end).show_value(false));
                if s.changed() {
                    d.time = Some(t);
                    d.playing = false;
                }
                ui.label(egui::RichText::new(format!("{t:.2} s")).monospace().size(11.5).color(theme::DIM));
            }
        });
    });
}

/// A horizontal child area.
trait RowIn {
    fn row_in<R>(&mut self, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R;
}
impl RowIn for Ui {
    fn row_in<R>(&mut self, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.scope_builder(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)), f).inner
    }
}
