//! The frame around every workspace: title bar, ribbon, floating panels, history.
use crate::app::{ribbon, App, Cmd, FILE};
use crate::doc::{Doc, Space};
use crate::{icons, theme};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Key, Layout, Rect, RichText, Sense, Stroke, Ui};
use rc_flight::project::Project;

/// Icon-only button. Returns whether it was clicked.
pub fn tool(ui: &mut Ui, icon: &str, title: &str, tip: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    if on || resp.hovered() {
        ui.painter().rect_filled(r, 4.0, if on { theme::ACCENT_DARK } else { theme::RAISED });
    }
    icons::draw(ui.painter(), Rect::from_center_size(r.center(), vec2(17.0, 17.0)), icon, theme::TEXT, theme::ACCENT);
    theme::tip(resp, title, tip).clicked()
}

pub fn floating(ui: &mut Ui, rect: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(id), |ui| {
        // Swallow clicks so they do not reach the viewport.
        ui.interact(rect, ui.id().with("panel"), Sense::click_and_drag());
        theme::panel().show(ui, |ui| {
            ui.set_width(rect.width() - 22.0);
            ui.set_max_height(rect.height() - 22.0);
            add(ui);
        });
    });
}

pub fn title_bar(app: &mut App, ctx: &egui::Context) {
    let frame = egui::Frame::new().fill(theme::BAR);
    egui::TopBottomPanel::top("title").exact_height(36.0).frame(frame).show_separator_line(false).show(ctx, |ui| {
        let bar = ui.max_rect();
        let move_window = ui.interact(bar, ui.id().with("move"), Sense::click_and_drag());
        if move_window.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if move_window.double_clicked() {
            let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        ui.horizontal_centered(|ui| {
            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ui.add_space(if cfg!(target_os = "macos") && !full { 78.0 } else { 10.0 });
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            icons::draw(ui.painter(), r, "logo", theme::TEXT, theme::ACCENT);
            ui.label(RichText::new("RocketCraft").strong().size(14.0));
            ui.separator();
            ui.menu_button("File", |ui| {
                for c in FILE {
                    if ui.button(c.label).on_hover_text(c.tip).clicked() {
                        ui.close();
                        (c.run)(app);
                    }
                }
                // macOS has its own in the app menu.
                if !cfg!(target_os = "macos") {
                    ui.separator();
                    if ui.button("About RocketCraft").clicked() {
                        ui.close();
                        open_about(app, ctx);
                    }
                }
            });
            if tool(ui, "save", "Save", "Save the project (Cmd/Ctrl+S).", false) {
                app.save(false);
            }
            let (at, n) = (app.doc().at, app.doc().history.len());
            ui.add_enabled_ui(at > 0, |ui| {
                if tool(ui, "undo", "Undo", "Cmd/Ctrl+Z", false) {
                    app.doc().go(at - 1);
                }
            });
            ui.add_enabled_ui(at + 1 < n, |ui| {
                if tool(ui, "redo", "Redo", "Cmd/Ctrl+Shift+Z", false) {
                    app.doc().go(at + 1);
                }
            });
            ui.separator();
            let mut close = None;
            for i in 0..app.docs.len() {
                let d = &app.docs[i];
                let text = format!("{}{}", d.name, if d.dirty() { " •" } else { "" });
                let on = i == app.current;
                let label = RichText::new(text).size(13.0).color(if on { theme::TEXT } else { theme::DIM });
                let b = ui.add(egui::Button::new(label).fill(if on { theme::RAISED } else { theme::BAR }).min_size(vec2(84.0, 26.0)));
                if b.clicked() {
                    app.current = i;
                }
                if on && ui.add(egui::Button::new(RichText::new("×").color(theme::DIM)).fill(theme::BAR)).on_hover_text("Close").clicked() {
                    close = Some(i);
                }
            }
            if ui.add(egui::Button::new("+").fill(theme::BAR)).on_hover_text("New project").clicked() {
                app.open_doc(Doc::new("Untitled", Project::default()));
            }
            if let Some(i) = close {
                if app.docs[i].dirty() {
                    app.closing = Some(i);
                } else if app.docs.len() > 1 {
                    app.close(ctx, i);
                } else {
                    app.docs[0] = Doc::new("Untitled", Project::default());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                ui.label(theme::dim(format!("v{}", env!("CARGO_PKG_VERSION"))).size(12.0));
                crate::update::pill(app, ui);
                if app.doc().stale() {
                    ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT));
                }
            });
        });
    });
}

fn button(ui: &mut Ui, c: &Cmd) -> bool {
    let font = FontId::proportional(12.0);
    let text = ui.painter().layout_no_wrap(c.label.into(), font, theme::TEXT);
    let (r, resp) = ui.allocate_exact_size(vec2((text.size().x + 14.0).max(56.0), 54.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, c.label));
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, theme::RAISED);
    }
    let main = c.id == "motor.install";
    if main {
        ui.painter().rect(r, 4.0, theme::ACCENT_DARK.gamma_multiply(0.6), Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
    }
    icons::draw(ui.painter(), Rect::from_center_size(pos2(r.center().x, r.top() + 19.0), vec2(25.0, 25.0)), c.icon, theme::TEXT, theme::ACCENT);
    ui.painter().galley(pos2(r.center().x - text.size().x / 2.0, r.bottom() - 17.0), text, theme::TEXT);
    theme::tip(resp, c.label, c.tip).clicked()
}

/// Draws the ribbon and returns the area below it.
pub fn ribbon_bar(app: &mut App, ui: &mut Ui, full: Rect) -> Rect {
    let bar = Rect::from_min_size(full.min + vec2(8.0, 6.0), vec2(full.width() - 16.0, 116.0));
    let switch = Rect::from_min_size(bar.min, vec2(92.0, bar.height()));
    let rest = Rect::from_min_max(pos2(switch.right() + 6.0, bar.top()), bar.max);
    for r in [switch, rest] {
        ui.painter().rect(r, 6.0, theme::PANEL, Stroke::new(1.0_f32, theme::LINE), egui::StrokeKind::Inside);
    }
    let space = app.doc().space;

    // Workspace switcher.
    let resp = ui.interact(switch, ui.id().with("workspace"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Workspace"));
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(switch.shrink(1.0), 6.0, theme::RAISED);
    }
    p.rect_filled(Rect::from_min_size(switch.min + vec2(8.0, 1.0), vec2(switch.width() - 16.0, 3.0)), 1.5, theme::ACCENT);
    let mid = switch.center();
    icons::draw(p, Rect::from_center_size(mid - vec2(0.0, 22.0), vec2(32.0, 32.0)), space.icon(), theme::TEXT, theme::ACCENT);
    p.text(mid + vec2(0.0, 13.0), Align2::CENTER_CENTER, space.name(), FontId::proportional(14.0), theme::TEXT);
    p.text(mid + vec2(0.0, 33.0), Align2::CENTER_CENTER, "Workspace", FontId::proportional(11.0), theme::DIM);
    let o = mid + vec2(34.0, 33.0);
    p.line(vec![o + vec2(-3.0, -1.5), o + vec2(0.0, 1.5), o + vec2(3.0, -1.5)], Stroke::new(1.2_f32, theme::DIM));
    egui::Popup::menu(&resp).show(|ui| {
        for (i, s) in Space::ALL.into_iter().enumerate() {
            if ui.selectable_label(s == space, format!("{}   {}", i + 1, s.name())).clicked() {
                app.doc().space = s;
            }
        }
    });

    ui.scope_builder(egui::UiBuilder::new().max_rect(rest.shrink2(vec2(6.0, 4.0))).id_salt("ribbon"), |ui| {
        let tabs = ribbon(space);
        ui.horizontal(|ui| {
            for (i, t) in tabs.iter().enumerate() {
                let on = app.tab[space as usize] == i;
                let text = RichText::new(t.0).size(13.0).color(if on { theme::TEXT } else { theme::DIM });
                let fill = if on { theme::ACCENT_DARK } else { theme::PANEL };
                if ui.add(egui::Button::new(text).fill(fill).min_size(vec2(62.0, 24.0))).clicked() {
                    app.tab[space as usize] = i;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = egui::Button::new(theme::dim("Search commands        S")).min_size(vec2(170.0, 24.0)).stroke(Stroke::new(1.0_f32, theme::LINE));
                if ui.add(b).clicked() {
                    app.search = Some(String::new());
                }
            });
        });
        let y = ui.min_rect().bottom() + 2.0;
        ui.painter().hline(rest.x_range(), y, Stroke::new(1.0_f32, theme::LINE));
        ui.add_space(2.0);
        let mut run = None;
        egui::ScrollArea::horizontal().id_salt("groups").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for g in tabs[app.tab[space as usize]].1 {
                    let start = ui.cursor().left();
                    for c in g.1 {
                        if button(ui, c) {
                            run = Some(c.run);
                        }
                    }
                    let end = ui.cursor().left();
                    ui.painter().text(pos2((start + end) / 2.0, rest.bottom() - 13.0), Align2::CENTER_CENTER, g.0, FontId::proportional(11.5), theme::DIM);
                    ui.add_space(4.0);
                    let x = ui.cursor().left();
                    ui.painter().vline(x, rest.top() + 36.0..=rest.bottom() - 6.0, Stroke::new(1.0_f32, theme::LINE));
                    ui.add_space(5.0);
                }
            });
        });
        if let Some(f) = run {
            f(app);
        }
    });
    Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max)
}

/// Every edit as an icon; click one to return to it.
pub fn history_bar(app: &mut App, ctx: &egui::Context) {
    let frame = egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 6 });
    egui::TopBottomPanel::bottom("history").exact_height(48.0).frame(frame).show_separator_line(false).show(ctx, |ui| {
        let r = ui.max_rect();
        ui.painter().rect(r, 6.0, theme::PANEL, Stroke::new(1.0_f32, theme::LINE), egui::StrokeKind::Inside);
        ui.horizontal_centered(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new("History").strong().size(13.0));
            ui.add_space(6.0);
            let d = app.doc();
            let last = d.history.len() - 1;
            for (icon, title, to) in [
                ("first", "First step", 0),
                ("prev", "Previous step", d.at.saturating_sub(1)),
                ("next", "Next step", (d.at + 1).min(last)),
                ("last", "Last step", last),
            ] {
                if tool(ui, icon, title, "", false) {
                    d.go(to);
                }
            }
            ui.add_space(6.0);
            let mut go = None;
            egui::ScrollArea::horizontal().stick_to_right(true).id_salt("steps").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    for (i, s) in d.history.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                        let (now, future) = (i == d.at, i > d.at);
                        let fill = if resp.hovered() { theme::LINE } else { theme::RAISED };
                        ui.painter().rect(r, 4.0, fill, if now { Stroke::new(1.5_f32, theme::ACCENT) } else { Stroke::NONE }, egui::StrokeKind::Inside);
                        let f = if future { 0.35 } else { 1.0 };
                        icons::draw(ui.painter(), r.shrink(6.0), s.icon, theme::TEXT.gamma_multiply(f), theme::ACCENT.gamma_multiply(f));
                        if resp.on_hover_text(&s.label).clicked() {
                            go = Some(i);
                        }
                    }
                });
            });
            if let Some(i) = go {
                d.go(i);
            }
        });
    });
}

pub fn overlays(app: &mut App, ctx: &egui::Context) {
    about(app, ctx);
    crate::update::window(app, ctx);
    search(app, ctx);
    // Unsaved changes.
    if let Some(i) = app.closing {
        let name = app.docs[i].name.clone();
        egui::Modal::new("closing".into()).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(RichText::new(format!("Save changes to {name}?")).strong().size(15.0));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    app.current = i;
                    if app.save(false) {
                        app.closing = None;
                        app.close(ctx, i);
                    }
                }
                if ui.button("Discard").clicked() {
                    app.closing = None;
                    app.close(ctx, i);
                }
                if ui.button("Cancel").clicked() {
                    app.keep_open();
                }
            });
        });
    }
    // Messages.
    let now = ctx.input(|i| i.time);
    if let Some((text, bad, until)) = &mut app.toast {
        if until.is_nan() {
            *until = now + if *bad { 10.0 } else { 5.0 };
        }
        let (text, color, over) = (text.clone(), if *bad { theme::WARN } else { theme::TEAL }, now > *until);
        let area = egui::Area::new("toast".into()).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, [0.0, -108.0]);
        let r = area.show(ctx, |ui| {
            theme::panel().stroke(Stroke::new(1.0_f32, color)).show(ui, |ui| {
                ui.set_max_width(520.0);
                theme::notice(ui, color, &text);
            });
        });
        if over || r.response.interact(Sense::click()).clicked() {
            app.toast = None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
}

pub fn open_about(app: &mut App, ctx: &egui::Context) {
    let icon = crate::icon();
    let image = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
    app.about = Some(ctx.load_texture("about", image, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))));
}

fn about(app: &mut App, ctx: &egui::Context) {
    let Some(icon) = &app.about else { return };
    let modal = egui::Modal::new("about".into()).show(ctx, |ui| {
        ui.set_width(280.0);
        ui.vertical_centered(|ui| {
            ui.image((icon.id(), vec2(112.0, 112.0)));
            ui.label(RichText::new("RocketCraft").strong().size(18.0));
            ui.label(theme::dim(concat!("Version ", env!("CARGO_PKG_VERSION"))));
            ui.add_space(8.0);
            ui.label("(c) 2026 Shohei Aoki");
            ui.label(theme::dim("License: GPL-3.0"));
            ui.add_space(10.0);
            ui.button("Close").clicked()
        })
        .inner
    });
    if modal.inner || modal.should_close() {
        app.about = None;
    }
}

fn search(app: &mut App, ctx: &egui::Context) {
    let Some(mut query) = app.search.take() else { return };
    let space = app.doc().space;
    let spaces = [space].into_iter().chain(Space::ALL.into_iter().filter(move |s| *s != space));
    let all = spaces.flat_map(|s| ribbon(s).iter().flat_map(move |t| t.1.iter().flat_map(move |g| g.1.iter().map(move |c| (Some(s), g.0, c)))));
    let files = FILE.iter().map(|c| (None, "File", c));
    let q = query.to_lowercase();
    let mut seen = std::collections::HashSet::new();
    let hits: Vec<(Option<Space>, &str, &Cmd)> = all
        .chain(files)
        // Some commands sit on two tabs.
        .filter(|(_, _, c)| seen.insert(c.id))
        .filter(|(_, g, c)| q.split_whitespace().all(|w| format!("{} {g} {}", c.label, c.tip).to_lowercase().contains(w)))
        .take(10)
        .collect();
    let mut chosen = None;
    let mut open = true;
    let modal = egui::Modal::new("search".into()).show(ctx, |ui| {
        ui.set_width(440.0);
        let field = ui.add(egui::TextEdit::singleline(&mut query).hint_text("Search commands").desired_width(f32::INFINITY).font(FontId::proportional(16.0)));
        field.request_focus();
        ui.add_space(4.0);
        for (k, (s, g, c)) in hits.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(440.0, 32.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Run {}", c.label)));
            if resp.hovered() || k == 0 {
                ui.painter().rect_filled(r, 4.0, theme::RAISED);
            }
            icons::draw(ui.painter(), Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), vec2(19.0, 19.0)), c.icon, theme::TEXT, theme::ACCENT);
            ui.painter().text(r.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, c.label, FontId::proportional(13.5), theme::TEXT);
            let place = s.map_or(g.to_string(), |s| format!("{} › {g}", s.name()));
            ui.painter().text(r.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, place, FontId::proportional(11.5), theme::DIM);
            if resp.clicked() {
                chosen = Some((*s, c.run));
            }
        }
        if hits.is_empty() {
            ui.label(theme::dim("No command matches."));
        }
        ui.input(|i| {
            if i.key_pressed(Key::Enter) {
                chosen = chosen.or(hits.first().map(|h| (h.0, h.2.run)));
            }
            open &= !i.key_pressed(Key::Escape);
        });
    });
    if let Some((s, run)) = chosen {
        if let Some(s) = s {
            app.doc().space = s;
        }
        run(app);
    } else if open && !modal.should_close() {
        app.search = Some(query);
    }
}

/// One line of a browser tree.
pub struct Row<'a> {
    pub depth: usize,
    pub icon: &'a str,
    pub text: &'a str,
    pub note: &'a str,
    pub selected: bool,
    /// `Some(open)` shows a disclosure triangle.
    pub open: Option<bool>,
    /// `Some(visible)` shows an eye.
    pub eye: Option<bool>,
}

impl Default for Row<'_> {
    fn default() -> Self {
        Row { depth: 0, icon: "folder", text: "", note: "", selected: false, open: None, eye: None }
    }
}

#[derive(Default)]
pub struct Hit {
    pub clicked: bool,
    pub toggled: bool,
    pub eye: bool,
}

pub fn tree_row(ui: &mut Ui, row: Row) -> Hit {
    let mut hit = Hit::default();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, row.selected, row.text));
    if row.selected || resp.hovered() {
        ui.painter().rect_filled(r, 4.0, if row.selected { theme::ACCENT_DARK } else { theme::RAISED });
    }
    let mut x = r.left() + 4.0 + row.depth as f32 * 13.0;
    let cell = |x: f32, s: f32| Rect::from_center_size(pos2(x + 7.0, r.center().y), vec2(s, s));
    if let Some(open) = row.open {
        let c = cell(x, 14.0);
        let t = ui.interact(c, resp.id.with("open"), Sense::click());
        let o = c.center();
        let pts = if open { vec![o + vec2(-3.5, -2.0), o + vec2(0.0, 2.0), o + vec2(3.5, -2.0)] } else { vec![o + vec2(-2.0, -3.5), o + vec2(2.0, 0.0), o + vec2(-2.0, 3.5)] };
        ui.painter().line(pts, Stroke::new(1.3_f32, theme::DIM));
        hit.toggled = t.clicked();
    }
    x += 17.0;
    let shown = row.eye.unwrap_or(true);
    if row.eye.is_some() {
        let c = cell(x, 14.0);
        let t = ui.interact(c, resp.id.with("eye"), Sense::click());
        icons::draw(ui.painter(), c, "eye", if shown { theme::DIM } else { theme::LINE }, theme::ACCENT);
        hit.eye = t.clicked();
        x += 18.0;
    }
    let f = if shown { 1.0 } else { 0.45 };
    icons::draw(ui.painter(), cell(x, 16.0), row.icon, theme::TEXT.gamma_multiply(f), theme::ACCENT.gamma_multiply(f));
    let note = ui.painter().layout_no_wrap(row.note.into(), FontId::proportional(11.5), theme::DIM);
    let room = r.right() - x - 28.0 - note.size().x;
    let mut job = egui::text::LayoutJob::simple_singleline(row.text.into(), FontId::proportional(13.0), theme::TEXT.gamma_multiply(f));
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(20.0));
    let text = ui.painter().layout_job(job);
    ui.painter().galley(pos2(x + 20.0, r.center().y - text.size().y / 2.0), text, Color32::WHITE);
    ui.painter().galley(pos2(r.right() - 6.0 - note.size().x, r.center().y - note.size().y / 2.0), note, theme::DIM);
    hit.clicked = resp.clicked();
    hit
}

/// Panel title with a count on the right.
pub fn panel_title(ui: &mut Ui, title: &str, note: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(14.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(theme::dim(note).size(12.0)));
    });
    ui.separator();
}
