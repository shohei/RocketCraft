//! Original line icons on a 24x24 grid.
//!
//! Each icon is a list of shapes separated by `;`. A shape starts with `n`
//! (neutral) or `a` (accent), or `N`/`A` for filled, followed by
//! `o cx cy r` for a circle or by polyline points; a trailing `z` closes it.
use eframe::egui::{epaint::PathShape, pos2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub fn path(name: &str) -> &'static str {
    match name {
        "logo" => "A 12 2 16 8 16 16 8 16 8 8 z;A 7 12 3 18 7 18 z;A 17 12 21 18 17 18 z;N 10 18 14 18 12 23 z",
        "home" => "n 3 11 12 3 21 11;n 6 10 6 20 18 20 18 10",
        "save" => "n 4 4 17 4 20 7 20 20 4 20 z;n 8 4 8 9 15 9 15 4;n 8 20 8 14 16 14 16 20",
        "undo" => "n 9 5 4 10 9 15;n 4 10 16 10 20 14 20 19",
        "redo" => "n 15 5 20 10 15 15;n 20 10 8 10 4 14 4 19",
        "open" => "n 3 19 3 5 9 5 11 8 20 8 20 11;a 3 19 7 11 22 11 18 19 z",
        "new" => "n 6 3 14 3 19 8 19 21 6 21 z;n 14 3 14 8 19 8;a 12.5 11 12.5 18;a 9 14.5 16 14.5",
        "search" => "n o 10 10 6;n 14.5 14.5 21 21",
        "motor" => "n 4 7 15 7 15 17 4 17 z;a 15 10 21 7 21 17 15 14;a 4 12 15 12",
        "rocket" => "n 12 2 15.5 8 15.5 17 8.5 17 8.5 8 z;a 8.5 12 5 18 8.5 17;a 15.5 12 19 18 15.5 17;a 12 19 12 22",
        "flight" => "n 3 21 21 21;a 3 19 6 11 10 6 14 5 18 8 21 14;A o 14 5 2",
        "bates" => "n o 12 12 9;a o 12 12 3.5",
        "grain" => "n 3 8 21 8 21 16 3 16 z;a 9 8 9 16;a 15 8 15 16;n 3 12 21 12",
        "add-grain" => "n 3 8 15 8 15 16 3 16 z;n 3 12 15 12;a 19.5 8 19.5 16;a 15.5 12 23 12",
        "nozzle" => "n 4 5 10 11 10 13 4 19;a 20 4 10 11;a 20 20 10 13",
        "propellant" => "n 9 3 15 3;n 10 3 10 9 5 19 7 21 17 21 19 19 14 9 14 3;a 7.5 15 16.5 15",
        "case" => "n 3 7 21 7 21 17 3 17 z;a 5.5 9.5 18.5 9.5 18.5 14.5 5.5 14.5 z",
        "limits" => "n 4 19 6 12 12 8 18 12 20 19;a 12 18 17 10;A o 12 18 1.6",
        "install" => "n 3 6 21 6;n 3 18 21 18;a 22 12 8 12;a 12 8 8 12 12 16;n 3 6 3 18",
        "play" => "A 7 4 20 12 7 20 z",
        "pause" => "A 6 4 10 4 10 20 6 20 z;A 14 4 18 4 18 20 14 20 z",
        "first" => "n 5 5 5 19;N 19 5 8 12 19 19 z",
        "prev" => "N 17 5 6 12 17 19 z",
        "next" => "N 7 5 18 12 7 19 z",
        "last" => "n 19 5 19 19;N 5 5 16 12 5 19 z",
        "nose" => "n 8 21 8 14 12 3 16 14 16 21 z;a 8 14 16 14",
        "transition" => "n 9 3 15 3 19 21 5 21 z;a 9 3 15 3",
        "tube" => "n 8 3 16 3 16 21 8 21 z;a 12 3 12 21",
        "inner" => "n 5 3 5 21;n 19 3 19 21;a 9 8 15 8 15 21 9 21 z",
        "fins" => "n 10 3 10 21;n 14 3 14 21;a 10 11 4 18 4 21 10 20;a 14 11 20 18 20 21 14 20",
        "lug" => "n 5 3 5 21;a 9 8 13 8 13 16 9 16 z;n 11 3 11 8;n 11 16 11 21",
        "button" => "n 4 3 4 21;a 4 12 8 12;a 8 8 10 8 10 16 8 16 z;n 14 3 14 21;n 18 3 18 21",
        "ring" => "n o 12 12 9;a o 12 12 4.5",
        "chute" => "a 3 11 5 6 9 3.5 12 3 15 3.5 19 6 21 11 z;n 3 11 12 21 21 11;n 9 11 12 21 15 11",
        "cord" => "n 5 4 5 8 19 8 19 12 5 12 5 16 19 16 19 20",
        "mass" => "n 5 20 7 9 17 9 19 20 z;a o 12 6 3",
        "stage" => "n 8 3 16 3 16 9 8 9 z;n 8 15 16 15 16 21 8 21 z;a 5 12 19 12",
        "config" => "n 4 6 20 6;n 4 12 20 12;n 4 18 20 18;A o 9 6 2;A o 15 12 2;A o 8 18 2",
        "delete" => "n 5 7 19 7;n 9 7 9 4 15 4 15 7;n 7 7 8 20 16 20 17 7;a 10.5 10.5 10.5 17;a 13.5 10.5 13.5 17",
        "copy" => "n 4 4 15 4 15 15 4 15 z;a 9 9 20 9 20 20 9 20 z",
        "up" => "a 12 20 12 4;a 6 10 12 4 18 10",
        "down" => "a 12 4 12 20;a 6 14 12 20 18 14",
        "export" => "n 5 13 5 20 19 20 19 13;a 12 15 12 3;a 8 7 12 3 16 7",
        "import" => "n 5 13 5 20 19 20 19 13;a 12 3 12 15;a 8 11 12 15 16 11",
        "wind" => "n 3 9 14 9 16 7 15 4.5 12.5 5;a 3 13 19 13 21 15.5 19 18 17 17;n 3 17 11 17",
        "plot" => "n 4 4 4 20 20 20;a 6 16 10 9 14 12 19 5",
        "path3d" => "n 2 17 12 21 22 17 12 13 z;a 12 17 13 9 16 4 20 3",
        "section" => "n 8 3 16 3 16 21 8 21 z;a 5 21 19 3",
        "fit" => "n 4 9 4 4 9 4;n 15 4 20 4 20 9;n 20 15 20 20 15 20;n 9 20 4 20 4 15;A o 12 12 2.5",
        "orbit" => "n o 12 12 4;a 5 16 2.5 13 4 10 9 8;a 19 8 21.5 11 20 14 15 16",
        "side" => "n 3 8 15 8 21 12 15 16 3 16 z",
        "iso" => "n 12 3 20 7.5 20 16.5 12 21 4 16.5 4 7.5 z;a 4 7.5 12 12 20 7.5;a 12 12 12 21",
        "end" => "n o 12 12 8;n 12 4 12 1;n 12 20 12 23;n 4 12 1 12;n 20 12 23 12",
        "eye" => "n 2 12 7 7 12 5.5 17 7 22 12 17 17 12 18.5 7 17 z;N o 12 12 3",
        "folder" => "n 3 6 9 6 11 8.5 21 8.5 21 19 3 19 z",
        "edit" => "n 4 20 5 16 16 5 19 8 8 19 z;a 14 7 17 10",
        "warn" => "a 12 3 22 20 2 20 z;a 12 9 12 14;A o 12 17 1",
        _ => "n o 12 12 8",
    }
}

pub fn draw(p: &Painter, r: Rect, name: &str, neutral: Color32, accent: Color32) {
    let s = r.width().min(r.height()) / 24.0;
    let origin = r.center() - eframe::egui::vec2(12.0 * s, 12.0 * s);
    let at = |x: f32, y: f32| -> Pos2 { pos2(origin.x + x * s, origin.y + y * s) };
    let w = (1.7 * s).max(1.1);
    for shape in path(name).split(';') {
        let mut it = shape.split_whitespace();
        let style = it.next().unwrap_or("n");
        let color = if style.eq_ignore_ascii_case("a") { accent } else { neutral };
        let filled = style.chars().all(|c| c.is_uppercase());
        let rest: Vec<&str> = it.collect();
        let nums: Vec<f32> = rest.iter().filter_map(|t| t.parse().ok()).collect();
        if rest.first() == Some(&"o") {
            let (c, rad) = (at(nums[0], nums[1]), nums[2] * s);
            p.add(if filled { Shape::circle_filled(c, rad, color) } else { Shape::circle_stroke(c, rad, Stroke::new(w, color)) });
            continue;
        }
        let pts: Vec<Pos2> = nums.chunks_exact(2).map(|c| at(c[0], c[1])).collect();
        if filled {
            p.add(PathShape::convex_polygon(pts, color, Stroke::NONE));
        } else if rest.last() == Some(&"z") {
            p.add(PathShape::closed_line(pts, Stroke::new(w, color)));
        } else {
            p.add(PathShape::line(pts, Stroke::new(w, color)));
        }
    }
}
