//! Propellant grain geometry as a function of regression depth.
use crate::field::Field;
use crate::nozzle::circle_area;
use crate::sim::{Alert, Level};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Inhibit {
    Neither,
    Top,
    Bottom,
    Both,
}

impl Inhibit {
    pub const ALL: [Inhibit; 4] = [Inhibit::Neither, Inhibit::Top, Inhibit::Bottom, Inhibit::Both];
    pub fn name(self) -> &'static str {
        match self {
            Inhibit::Neither => "Neither",
            Inhibit::Top => "Top",
            Inhibit::Bottom => "Bottom",
            Inhibit::Both => "Both",
        }
    }
    pub fn top_burns(self) -> bool {
        matches!(self, Inhibit::Neither | Inhibit::Bottom)
    }
    pub fn bottom_burns(self) -> bool {
        matches!(self, Inhibit::Neither | Inhibit::Top)
    }
    fn faces(self) -> f64 {
        self.top_burns() as u8 as f64 + self.bottom_burns() as u8 as f64
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Bates { core: f64 },
    EndBurner,
    Finocyl { core: f64, fins: u32, fin_width: f64, fin_length: f64, inverted: bool },
    MoonBurner { core: f64, offset: f64 },
    Star { points: u32, point_length: f64, point_width: f64 },
    XCore { slot_width: f64, slot_length: f64 },
    CGrain { slot_width: f64, slot_offset: f64 },
    DGrain { slot_offset: f64 },
    RodTube { core: f64, rod: f64, support: f64 },
    Conical { forward_core: f64, aft_core: f64 },
    /// Polygons in the given DXF unit, as stored by openMotor.
    Custom { polygons: Vec<Vec<[f64; 2]>>, unit: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grain {
    pub diameter: f64,
    pub length: f64,
    pub inhibit: Inhibit,
    pub shape: Shape,
}

/// A grain with any expensive geometry already computed.
pub struct Prepared<'a> {
    pub grain: &'a Grain,
    pub field: Option<Field>,
}

fn unit_to_m(u: &str) -> f64 {
    match u {
        "cm" => 0.01,
        "mm" => 0.001,
        "in" => 0.0254,
        "ft" => 0.3048,
        _ => 1.0,
    }
}

impl Grain {
    pub fn type_name(&self) -> &'static str {
        match self.shape {
            Shape::Bates { .. } => "BATES",
            Shape::EndBurner => "End Burner",
            Shape::Finocyl { .. } => "Finocyl",
            Shape::MoonBurner { .. } => "Moon Burner",
            Shape::Star { .. } => "Star Grain",
            Shape::XCore { .. } => "X Core",
            Shape::CGrain { .. } => "C Grain",
            Shape::DGrain { .. } => "D Grain",
            Shape::RodTube { .. } => "Rod and Tube",
            Shape::Conical { .. } => "Conical",
            Shape::Custom { .. } => "Custom Grain",
        }
    }

    /// Every shape, scaled to grain diameter `d`, for "change type" menus.
    pub fn templates(d: f64) -> Vec<Shape> {
        vec![
            Shape::Bates { core: d * 0.38 },
            Shape::EndBurner,
            Shape::Finocyl { core: d * 0.3, fins: 6, fin_width: d * 0.05, fin_length: d * 0.12, inverted: false },
            Shape::MoonBurner { core: d * 0.3, offset: d * 0.25 },
            Shape::Star { points: 5, point_length: d * 0.32, point_width: d * 0.2 },
            Shape::XCore { slot_width: d * 0.1, slot_length: d * 0.3 },
            Shape::CGrain { slot_width: d * 0.15, slot_offset: 0.0 },
            Shape::DGrain { slot_offset: d * 0.15 },
            Shape::RodTube { core: d * 0.6, rod: d * 0.35, support: d * 0.05 },
            Shape::Conical { forward_core: d * 0.3, aft_core: d * 0.45 },
            Shape::Custom {
                polygons: vec![[(-0.2, -0.2), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2)]
                    .iter()
                    .map(|p| [p.0 * d * 1000.0, p.1 * d * 1000.0])
                    .collect()],
                unit: "mm".into(),
            },
        ]
    }

    /// Whether the point (grain radius = 1) is open core before ignition.
    pub fn is_core(&self, x: f64, y: f64) -> bool {
        let nz = |v: f64| v / (0.5 * self.diameter);
        let r2 = x * x + y * y;
        match &self.shape {
            Shape::Bates { core } => r2 < (nz(*core) / 2.0).powi(2),
            Shape::EndBurner => false,
            Shape::RodTube { core, rod, support } => {
                let inside = |d: f64| r2 < (nz(d) / 2.0).powi(2);
                (inside(*core) && !inside(*rod)) || inside(*support)
            }
            Shape::Conical { aft_core, .. } => r2 < (nz(*aft_core) / 2.0).powi(2),
            Shape::Finocyl { core, fins, fin_width, fin_length, inverted } => {
                let (rc, w, l) = (nz(*core) / 2.0, nz(*fin_width), nz(*fin_length));
                let (from, to) = if *inverted { (rc - l, rc) } else { (0.0, rc + l) };
                let in_fin = (0..*fins).any(|i| {
                    let (s, c) = (2.0 * PI * i as f64 / *fins as f64).sin_cos();
                    let along = s * x - c * y;
                    (c * x + s * y).abs() < w / 2.0 && along > from && along < to
                });
                if *inverted { r2 < rc * rc && !in_fin } else { r2 < rc * rc || in_fin }
            }
            Shape::MoonBurner { core, offset } => {
                (x - nz(*offset)).powi(2) + y * y < (nz(*core) / 2.0).powi(2)
            }
            Shape::Star { points, point_length, point_width } => {
                let width = nz(*point_width) / 2.0 * (1.0 - r2.sqrt() / nz(*point_length));
                (0..*points).any(|i| {
                    let (s, c) = (2.0 * PI * i as f64 / *points as f64).sin_cos();
                    (c * x + s * y).abs() < width && s * x - c * y > -0.025
                })
            }
            Shape::XCore { slot_width, slot_length } => {
                let (w, l) = (nz(*slot_width) / 2.0, nz(*slot_length));
                (y.abs() < w && x.abs() < l) || (x.abs() < w && y.abs() < l)
            }
            Shape::CGrain { slot_width, slot_offset } => {
                y.abs() < nz(*slot_width) / 2.0 && x > nz(*slot_offset)
            }
            Shape::DGrain { slot_offset } => x > nz(*slot_offset),
            Shape::Custom { polygons, unit } => {
                let k = nz(unit_to_m(unit));
                // The DXF y axis points up; the map's points down.
                polygons.iter().any(|p| point_in_polygon(p, x / k, -y / k))
            }
        }
    }

    fn needs_field(&self) -> bool {
        !matches!(
            self.shape,
            Shape::Bates { .. } | Shape::EndBurner | Shape::RodTube { .. } | Shape::Conical { .. }
        )
    }

    pub fn prepare(&self, dim: usize) -> Result<Prepared<'_>, String> {
        let field = if self.needs_field() {
            Some(Field::build(dim, |x, y| self.is_core(x, y)).ok_or("The core shape leaves nothing to burn")?)
        } else {
            None
        };
        Ok(Prepared { grain: self, field })
    }

    /// Regression field for display, also for shapes the simulation solves analytically.
    pub fn preview_field(&self, dim: usize) -> Option<Field> {
        Field::build(dim, |x, y| self.is_core(x, y))
    }

    pub fn bounding_volume(&self) -> f64 {
        circle_area(self.diameter) * self.length
    }

    pub fn check(&self) -> Vec<Alert> {
        let mut out = Vec::new();
        let mut err = |bad: bool, level: Level, text: &str| {
            if bad {
                out.push(Alert::new(level, text, ""));
            }
        };
        use Level::{Error, Warning};
        let d = self.diameter;
        err(d <= 0.0, Error, "Grain diameter must be greater than 0");
        err(self.length <= 0.0, Error, "Grain length must be greater than 0");
        match &self.shape {
            Shape::Bates { core } => {
                err(*core <= 0.0, Error, "Core diameter must be greater than 0");
                err(*core >= d, Error, "Core must be smaller than the grain");
            }
            Shape::EndBurner => {}
            Shape::Finocyl { core, fins, fin_width, fin_length, inverted } => {
                err(*core <= 0.0, Error, "Core diameter must be greater than 0");
                err(*core >= d, Error, "Core must be smaller than the grain");
                err(*fin_length <= 0.0 || *fin_width <= 0.0, Error, "Fin width and length must be greater than 0");
                err(!inverted && core + 2.0 * fin_length > d, Warning, "Fins reach past the grain wall");
                err(*inverted && *fins > 0 && *fin_length > *core / 2.0, Error, "Inverted fins cross the core centre");
            }
            Shape::MoonBurner { core, offset } => {
                err(*core <= 0.0, Error, "Core diameter must be greater than 0");
                err(*core >= d, Error, "Core must be smaller than the grain");
                err(offset * 2.0 > d, Warning, "Core centre lies outside the grain");
            }
            Shape::Star { points, point_length, point_width } => {
                err(*points == 0, Error, "Star needs at least one point");
                err(*point_length <= 0.0 || *point_width <= 0.0, Error, "Point width and length must be greater than 0");
                err(point_length * 2.0 > d, Warning, "Points reach past the grain wall");
            }
            Shape::XCore { slot_width, slot_length } => {
                err(*slot_width <= 0.0 || *slot_length <= 0.0, Error, "Slot width and length must be greater than 0");
                err(slot_length * 2.0 > d, Warning, "Slots reach past the grain wall");
            }
            Shape::CGrain { slot_width, slot_offset } => {
                err(*slot_width <= 0.0, Error, "Slot width must be greater than 0");
                err(slot_offset.abs() > d / 2.0, Warning, "Slot offset lies outside the grain");
            }
            Shape::DGrain { slot_offset } => {
                err(slot_offset.abs() > d / 2.0, Error, "Slot offset lies outside the grain");
            }
            Shape::RodTube { core, rod, .. } => {
                err(*core <= 0.0, Error, "Core diameter must be greater than 0");
                err(*core >= d, Error, "Core must be smaller than the grain");
                err(*rod >= *core, Error, "Rod must be smaller than the core");
            }
            Shape::Conical { forward_core, aft_core } => {
                err(forward_core == aft_core, Error, "Core ends are equal; use a BATES grain instead");
                err(*forward_core > d || *aft_core > d, Error, "Core must be smaller than the grain");
            }
            Shape::Custom { polygons, .. } => {
                err(polygons.is_empty(), Error, "Custom grain has no core polygon");
                err(polygons.len() > 1, Warning, "Several separate cores are only approximately modelled");
            }
        }
        out
    }
}

fn point_in_polygon(p: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut j = p.len().wrapping_sub(1);
    for i in 0..p.len() {
        let (a, b) = (p[i], p[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Core of a conical grain: (forward diameter, aft diameter, length).
type Frustum = (f64, f64, f64);

fn frustum_volume((a, b, l): Frustum) -> f64 {
    PI * l / 12.0 * (a * a + a * b + b * b)
}

impl Prepared<'_> {
    fn ends(&self, reg: f64) -> (f64, f64) {
        let g = self.grain;
        match g.shape {
            Shape::EndBurner => (0.0, g.length - reg),
            _ => (
                if g.inhibit.top_burns() { reg } else { 0.0 },
                g.length - if g.inhibit.bottom_burns() { reg } else { 0.0 },
            ),
        }
    }

    fn regressed_length(&self, reg: f64) -> f64 {
        let (a, b) = self.ends(reg);
        b - a
    }

    fn web(&self) -> f64 {
        let g = self.grain;
        match &g.shape {
            Shape::Bates { core } => (g.diameter - core) / 2.0,
            Shape::RodTube { core, rod, support } => ((g.diameter - core) / 2.0).max((rod - support) / 2.0),
            _ => self.field.as_ref().map_or(0.0, |f| f.max * g.diameter / 2.0),
        }
    }

    fn core_perimeter(&self, reg: f64) -> f64 {
        let g = self.grain;
        match &g.shape {
            Shape::Bates { core } => PI * (core + 2.0 * reg),
            Shape::RodTube { core, rod, support } => {
                let tube = if reg < (g.diameter - core) / 2.0 { PI * (core + 2.0 * reg) } else { 0.0 };
                let rod = if reg < (rod - support) / 2.0 { PI * (rod - 2.0 * reg) } else { 0.0 };
                tube + rod
            }
            _ => self.field.as_ref().map_or(0.0, |f| {
                f.perimeter_cells(reg / (0.5 * g.diameter)) * g.diameter / f.dim as f64
            }),
        }
    }

    fn face_area(&self, reg: f64) -> f64 {
        let g = self.grain;
        match &g.shape {
            Shape::Bates { core } => circle_area(g.diameter) - circle_area(core + 2.0 * reg),
            Shape::RodTube { core, rod, support } => {
                let tube = if reg < (g.diameter - core) / 2.0 {
                    circle_area(g.diameter) - circle_area(core + 2.0 * reg)
                } else {
                    0.0
                };
                let rod = if reg < (rod - support) / 2.0 {
                    circle_area(rod - 2.0 * reg) - circle_area(*support)
                } else {
                    0.0
                };
                tube + rod
            }
            _ => self.field.as_ref().map_or(0.0, |f| {
                f.face_fraction(reg / (0.5 * g.diameter)) * g.diameter * g.diameter
            }),
        }
    }

    fn frustum(&self, forward: f64, aft: f64, reg: f64) -> Frustum {
        let g = self.grain;
        let inverted = forward > aft;
        let (major, minor) = if inverted { (forward, aft) } else { (aft, forward) };
        let (major_burns, minor_burns) = if inverted {
            (g.inhibit.top_burns(), g.inhibit.bottom_burns())
        } else {
            (g.inhibit.bottom_burns(), g.inhibit.top_burns())
        };
        let angle = ((major - minor) / (2.0 * g.length)).atan();
        let radial = 2.0 * reg * angle.cos();
        let axial = 2.0 * reg * angle.tan();
        let major = (major + radial - if major_burns { axial } else { 0.0 }).min(g.diameter);
        let minor = minor + radial + if minor_burns { axial } else { 0.0 };
        let length = (major - minor) / (2.0 * angle.tan());
        if inverted { (major, minor, length) } else { (minor, major, length) }
    }

    fn cone(&self, reg: f64) -> Option<Frustum> {
        match self.grain.shape {
            Shape::Conical { forward_core, aft_core } => Some(self.frustum(forward_core, aft_core, reg)),
            _ => None,
        }
    }

    pub fn surface_area(&self, reg: f64) -> f64 {
        let g = self.grain;
        if let Some((a, b, l)) = self.cone(reg) {
            let side = PI * (a + b) / 2.0 * ((a - b).powi(2) / 4.0 + l * l).sqrt();
            let full = circle_area(g.diameter);
            let top = if g.inhibit.top_burns() { full - circle_area(a) } else { 0.0 };
            let bottom = if g.inhibit.bottom_burns() { full - circle_area(b) } else { 0.0 };
            return side + top + bottom;
        }
        if g.shape == Shape::EndBurner {
            return circle_area(g.diameter);
        }
        self.core_perimeter(reg) * self.regressed_length(reg) + g.inhibit.faces() * self.face_area(reg)
    }

    pub fn volume(&self, reg: f64) -> f64 {
        let g = self.grain;
        if let Some(f) = self.cone(reg) {
            return circle_area(g.diameter) * f.2 - frustum_volume(f);
        }
        if g.shape == Shape::EndBurner {
            return circle_area(g.diameter) * self.regressed_length(reg);
        }
        self.face_area(reg) * self.regressed_length(reg)
    }

    pub fn web_left(&self, reg: f64) -> f64 {
        let g = self.grain;
        if let Some((a, b, l)) = self.cone(reg) {
            let wall = (g.diameter - a.min(b)) / 2.0;
            return if g.inhibit == Inhibit::Both { wall } else { wall.min(l) };
        }
        match g.shape {
            Shape::EndBurner => self.regressed_length(reg),
            _ if g.inhibit == Inhibit::Both => self.web() - reg,
            _ => (self.web() - reg).min(self.regressed_length(reg)),
        }
    }

    /// Port area at the aft end; `None` for grains without a port.
    pub fn port_area(&self, reg: f64) -> Option<f64> {
        let g = self.grain;
        if let Some((_, aft, _)) = self.cone(reg) {
            return Some(circle_area(aft));
        }
        match g.shape {
            Shape::EndBurner => None,
            _ => Some(circle_area(g.diameter) - self.face_area(reg)),
        }
    }

    /// Mass flux leaving the aft port, kg/(m²·s).
    pub fn peak_mass_flux(&self, mass_in: f64, dt: f64, reg: f64, d_reg: f64, density: f64) -> f64 {
        let g = self.grain;
        if let (Some(before), Some(after)) = (self.cone(reg), self.cone(reg + d_reg)) {
            let burned = (self.volume(reg) - self.volume(reg + d_reg)).max(0.0) * density / dt;
            let _ = before;
            return (mass_in / circle_area(after.0)).max((mass_in + burned) / circle_area(after.1));
        }
        let Some(port) = self.port_area(reg + d_reg) else { return 0.0 };
        let (start, end) = self.ends(reg);
        let (top, core_length) = if g.inhibit.top_burns() {
            (self.face_area(reg + d_reg) * d_reg * density, end - (start + d_reg))
        } else {
            (0.0, end)
        };
        let core = (port - self.port_area(reg).unwrap_or(0.0)) * core_length * density;
        (mass_in + (top + core) / dt) / port
    }
}
