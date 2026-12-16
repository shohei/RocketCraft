//! RocketCraft's palette and the small set of widgets every panel uses.
use eframe::egui::{self, vec2, Align, Color32, CornerRadius, FontId, Layout, Response, RichText, Sense, Stroke, Ui};

pub const BG: Color32 = Color32::from_rgb(34, 37, 41);
pub const BAR: Color32 = Color32::from_rgb(22, 24, 27);
pub const PANEL: Color32 = Color32::from_rgb(30, 33, 37);
pub const RAISED: Color32 = Color32::from_rgb(43, 47, 53);
pub const LINE: Color32 = Color32::from_rgb(60, 65, 72);
pub const GRID: Color32 = Color32::from_rgb(52, 57, 63);
pub const TEXT: Color32 = Color32::from_rgb(226, 228, 230);
pub const DIM: Color32 = Color32::from_rgb(156, 163, 171);
pub const ACCENT: Color32 = Color32::from_rgb(240, 124, 62);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(112, 58, 32);
pub const TEAL: Color32 = Color32::from_rgb(76, 190, 178);
pub const WARN: Color32 = Color32::from_rgb(236, 190, 84);
pub const BAD: Color32 = Color32::from_rgb(236, 96, 92);

/// Series colours, ordered to stay apart for colour-blind readers.
pub const SERIES: [Color32; 6] = [
    ACCENT,
    TEAL,
    Color32::from_rgb(126, 164, 240),
    Color32::from_rgb(224, 196, 88),
    Color32::from_rgb(206, 130, 206),
    Color32::from_rgb(168, 176, 184),
];

pub fn apply(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Rocket and component names may be Japanese, Chinese or Korean.
    const SYSTEM: [&str; 5] = [
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "C:\\Windows\\Fonts\\YuGothM.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    ];
    if let Some(data) = SYSTEM.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert("cjk".into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
        for f in fonts.families.values_mut() {
            f.push("cjk".into());
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.spacing.button_padding = vec2(7.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0_f32, LINE);
        v.extreme_bg_color = Color32::from_rgb(24, 26, 29);
        v.faint_bg_color = RAISED;
        v.override_text_color = None;
        v.selection.bg_fill = ACCENT_DARK;
        v.selection.stroke = Stroke::new(1.0_f32, TEXT);
        v.hyperlink_color = ACCENT;
        for (w, fill) in [
            (&mut v.widgets.noninteractive, PANEL),
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, Color32::from_rgb(56, 61, 68)),
            (&mut v.widgets.active, ACCENT_DARK),
            (&mut v.widgets.open, RAISED),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0_f32, TEXT);
            w.corner_radius = CornerRadius::same(4);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE);
    });
}

pub fn panel() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(6).inner_margin(10)
}

pub fn dim(s: impl Into<String>) -> RichText {
    RichText::new(s).color(DIM)
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().color(TEXT).size(13.5));
    ui.add_space(1.0);
}

/// A property row: caption on the left, editor filling the right.
pub fn row<T>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> T) -> T {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w * 0.46, 22.0), Sense::hover());
        let galley = ui.painter().layout(label.into(), FontId::proportional(12.5), DIM, r.width());
        ui.painter().galley(r.left_center() - vec2(0.0, galley.size().y / 2.0), galley, DIM);
        ui.with_layout(Layout::left_to_right(Align::Center), add).inner
    })
    .inner
}

/// Edit a value stored in SI as `value * per_unit` with the unit shown.
pub fn num(ui: &mut Ui, label: &str, v: &mut f64, per_unit: f64, unit: &str, lo: f64, hi: f64) -> bool {
    row(ui, label, |ui| field(ui, label, v, per_unit, unit, lo, hi))
}

pub fn field(ui: &mut Ui, label: &str, v: &mut f64, per_unit: f64, unit: &str, lo: f64, hi: f64) -> bool {
    let mut shown = *v * per_unit;
    let before = shown;
    let speed = (shown.abs() * 0.005).max(0.01);
    let drag = egui::DragValue::new(&mut shown)
        .range(lo..=hi)
        .clamp_existing_to_range(false)
        .speed(speed)
        .custom_formatter(|x, _| significant(x))
        .suffix(if unit.is_empty() { String::new() } else { format!(" {unit}") });
    let size = vec2(ui.available_width().min(140.0), 22.0);
    let r = ui.add_sized(size, drag);
    let id = r.id;
    ui.ctx().accesskit_node_builder(id, |n| n.set_label(label));
    let changed = r.changed() && shown != before;
    if changed {
        *v = shown / per_unit;
    }
    changed
}

/// Five significant digits without trailing zeros.
pub fn significant(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".into();
    }
    let digits = (4 - x.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let s = format!("{x:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

pub fn count(ui: &mut Ui, label: &str, v: &mut u32, lo: u32, hi: u32) {
    row(ui, label, |ui| {
        let r = ui.add_sized(vec2(ui.available_width().min(140.0), 22.0), egui::DragValue::new(v).range(lo..=hi).speed(0.05));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(label));
    });
}

pub fn choice<T: PartialEq + Clone>(ui: &mut Ui, label: &str, v: &mut T, all: &[(T, String)]) -> bool {
    row(ui, label, |ui| {
        let now = all.iter().find(|a| a.0 == *v).map_or("—", |a| a.1.as_str());
        let mut changed = false;
        egui::ComboBox::from_id_salt(label).selected_text(now).truncate().width(ui.available_width().min(140.0)).show_ui(ui, |ui| {
            for (item, name) in all {
                if ui.selectable_label(item == v, name).clicked() && item != v {
                    *v = item.clone();
                    changed = true;
                }
            }
        });
        changed
    })
}

pub fn name(ui: &mut Ui, label: &str, v: &mut String) {
    name_or(ui, label, v, "");
}

/// A text row that says what an empty value means.
pub fn name_or(ui: &mut Ui, label: &str, v: &mut String, empty: &str) {
    row(ui, label, |ui| {
        let r = ui.add(egui::TextEdit::singleline(v).hint_text(empty).desired_width(ui.available_width().min(140.0)));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(label));
    });
}

pub fn value(ui: &mut Ui, label: &str, text: impl Into<String>) {
    row(ui, label, |ui| ui.add(egui::Label::new(RichText::new(text).color(TEXT).size(12.5)).wrap()));
}

pub fn notice(ui: &mut Ui, color: Color32, text: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(3.0, 16.0), Sense::hover());
        ui.painter().rect_filled(r, 1.5, color);
        ui.add(egui::Label::new(RichText::new(text).color(TEXT).size(12.0)).wrap());
    });
}

/// `BodyTube` -> `Body tube`
pub fn words(debug: &str) -> String {
    let mut s = String::new();
    for (i, c) in debug.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            s.push(' ');
            s.extend(c.to_lowercase());
        } else {
            s.push(c);
        }
    }
    s
}

pub fn options<T: Copy + std::fmt::Debug>(all: &[T]) -> Vec<(T, String)> {
    all.iter().map(|t| (*t, words(&format!("{t:?}")))).collect()
}

pub fn tip(r: Response, title: &str, text: &str) -> Response {
    r.on_hover_ui(|ui| {
        ui.set_max_width(240.0);
        ui.label(RichText::new(title).strong());
        if !text.is_empty() {
            ui.label(dim(text));
        }
    })
}
