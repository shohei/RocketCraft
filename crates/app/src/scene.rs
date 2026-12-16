//! Turns motors, rockets and trajectories into 3D scenes. Millimetres, z up.
use crate::render::{Scene, P3};
use crate::theme;
use eframe::egui::Color32;
use rc_flight::{Kind, Layout, Rocket, ThrustCurve};
use rc_motor::{field::Field, Grain, Motor, Shape};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

const EDGE: Color32 = Color32::from_rgb(16, 17, 19);
const METAL: Color32 = Color32::from_rgb(150, 157, 166);
const GRAPHITE: Color32 = Color32::from_rgb(86, 90, 97);
const PROPELLANT: Color32 = Color32::from_rgb(186, 118, 92);
const BURNING: Color32 = Color32::from_rgb(250, 160, 74);

/// Maps part coordinates (axis position, two lateral) to the world.
/// Motors and rockets lie along x with the nose or bulkhead towards +x.
fn axis(x: f32, u: f32, v: f32) -> P3 {
    [-x, u, v]
}

/// Surface of revolution of `profile` (axial position, radius) around an offset axis.
struct Lathe<'a> {
    scene: &'a mut Scene,
    center: [f32; 2],
    /// Keep only the half away from the default camera.
    cut: bool,
    edges: bool,
}

impl Lathe<'_> {
    fn angles(&self) -> (f32, f32) {
        if self.cut { (0.0, PI) } else { (0.0, TAU) }
    }
    fn at(&self, p: (f32, f32), a: f32) -> P3 {
        axis(p.0, self.center[0] + p.1 * a.sin(), self.center[1] + p.1 * a.cos())
    }
    fn surface(&mut self, profile: &[(f32, f32)], color: Color32) {
        let (a0, a1) = self.angles();
        let n = if self.cut { 40 } else { 56 };
        for w in profile.windows(2) {
            for i in 0..n {
                let (p, q) = (a0 + (a1 - a0) * i as f32 / n as f32, a0 + (a1 - a0) * (i + 1) as f32 / n as f32);
                let (a, b, c, d) = (self.at(w[0], p), self.at(w[0], q), self.at(w[1], q), self.at(w[1], p));
                self.scene.quad(a, b, c, d, color);
            }
        }
    }
    fn circle(&mut self, x: f32, r: f32) {
        if !self.edges || r < 1e-3 {
            return;
        }
        let (a0, a1) = self.angles();
        for i in 0..48 {
            let f = |i: usize| a0 + (a1 - a0) * i as f32 / 48.0;
            let (p, q) = (self.at((x, r), f(i)), self.at((x, r), f(i + 1)));
            self.scene.line(p, q, EDGE, 1.2);
        }
    }
    /// A solid ring whose closed cross-section is `outline`.
    fn ring(&mut self, outline: &[(f32, f32)], color: Color32) {
        let mut closed = outline.to_vec();
        closed.push(outline[0]);
        self.surface(&closed, color);
        let n = outline.len();
        for i in 0..n {
            let (p, q, r) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
            let (a, b) = ((q.0 - p.0, q.1 - p.1), (r.0 - q.0, r.1 - q.1));
            let turn = (a.0 * b.1 - a.1 * b.0).abs() / (a.0.hypot(a.1) * b.0.hypot(b.1)).max(1e-9);
            if turn > 0.35 {
                self.circle(q.0, q.1);
            }
        }
        if self.cut {
            let (a0, a1) = self.angles();
            for a in [a0, a1] {
                let pts: Vec<P3> = outline.iter().map(|p| self.at(*p, a)).collect();
                for t in triangulate(outline) {
                    self.scene.tri(pts[t[0]], pts[t[1]], pts[t[2]], lighten(color, 1.12));
                }
                for i in 0..n {
                    self.scene.line(pts[i], pts[(i + 1) % n], EDGE, 1.2);
                }
            }
        }
    }
}

pub fn lighten(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).min(255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Ear clipping for a simple polygon of either orientation.
pub fn triangulate(p: &[(f32, f32)]) -> Vec<[usize; 3]> {
    let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let area: f32 = (0..p.len()).map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1).sum();
    let sign = if area < 0.0 { -1.0 } else { 1.0 };
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            let convex = sign * cross(p[a], p[b], p[c]) > 0.0;
            convex
                && left.iter().all(|&q| {
                    q == a || q == b || q == c || {
                        let s = [cross(p[a], p[b], p[q]), cross(p[b], p[c], p[q]), cross(p[c], p[a], p[q])];
                        s.iter().any(|v| v * sign <= 0.0)
                    }
                })
        });
        // Degenerate outlines still terminate.
        let i = ear.unwrap_or(0);
        out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        left.remove(i);
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

/// Where each grain sits and how much of it is left.
pub struct GrainState {
    pub start: f32,
    pub end: f32,
    pub depth: f64,
}

pub fn grain_states(m: &Motor, regression: Option<&[f64]>) -> Vec<GrainState> {
    let mut x = m.hardware.forward_offset;
    m.grains
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let depth = regression.and_then(|r| r.get(i)).copied().unwrap_or(0.0);
            let aft_only = matches!(g.shape, Shape::EndBurner);
            let top = if g.inhibit.top_burns() && !aft_only { depth } else { 0.0 };
            let bottom = if g.inhibit.bottom_burns() || aft_only { depth } else { 0.0 };
            let s = GrainState {
                start: ((x + top) * 1e3) as f32,
                end: ((x + g.length - bottom) * 1e3) as f32,
                depth,
            };
            x += g.length;
            s
        })
        .collect()
}

pub type FieldCache = BTreeMap<String, Option<Field>>;

pub fn field_for<'a>(cache: &'a mut FieldCache, g: &Grain) -> Option<&'a Field> {
    let key = format!("{:?}{}", g.shape, g.diameter);
    if !cache.contains_key(&key) && cache.len() > 24 {
        cache.clear();
    }
    cache.entry(key).or_insert_with(|| g.preview_field(128)).as_ref()
}

fn grain(scene: &mut Scene, g: &Grain, s: &GrainState, cache: &mut FieldCache, cut: bool, selected: bool) {
    let r = (g.diameter * 500.0) as f32;
    let (x0, x1) = (s.start, s.end);
    if x1 - x0 < 1e-3 {
        return;
    }
    let depth = (s.depth * 1e3) as f32;
    let color = if selected { lighten(PROPELLANT, 1.25) } else { PROPELLANT };
    let mut lathe = Lathe { scene, center: [0.0; 2], cut, edges: true };
    let core = |d: f64| (d * 500.0) as f32 + depth;
    match &g.shape {
        Shape::EndBurner => lathe.ring(&[(x0, 0.0), (x0, r), (x1, r), (x1, 0.0)], color),
        Shape::Bates { core: c } if core(*c) < r => {
            lathe.ring(&[(x0, core(*c)), (x0, r), (x1, r), (x1, core(*c))], color)
        }
        Shape::Conical { forward_core, aft_core } => {
            let (a, b) = (core(*forward_core).min(r), core(*aft_core).min(r));
            lathe.ring(&[(x0, a), (x0, r), (x1, r), (x1, b)], color)
        }
        Shape::RodTube { core: c, rod, support } => {
            if core(*c) < r {
                lathe.ring(&[(x0, core(*c)), (x0, r), (x1, r), (x1, core(*c))], color);
            }
            let (out, hole) = ((rod * 500.0) as f32 - depth, (support * 500.0) as f32);
            if out > hole {
                lathe.ring(&[(x0, hole), (x0, out), (x1, out), (x1, hole)], color);
            }
        }
        Shape::Bates { .. } => {}
        _ => {
            if let Some(f) = field_for(cache, g) {
                extruded(scene, f, s.depth / (g.diameter / 2.0), r, (x0, x1), color, cut);
            }
        }
    }
}

/// Extrude the unburned part of a regression field.
fn extruded(scene: &mut Scene, f: &Field, level: f64, r: f32, (x0, x1): (f32, f32), color: Color32, cut: bool) {
    let n = f.dim;
    let cell = 2.0 * r / n as f32;
    let pos = |c: f32| (c + 0.5) * cell - r;
    // Solid where positive: unburned, and inside the case wall.
    let value = |c: usize, l: usize| -> f32 {
        let (x, y) = (pos(c as f32), pos(l as f32));
        let wall = (r * 0.999 - x.hypot(y)) / r;
        let d = f.dist[l * n + c];
        if d.is_nan() { wall.min(0.0) - 1e-3 } else { ((d - level) as f32).min(wall) }
    };
    // Image rows run downwards; `cut` keeps the far half.
    let put = |x: f32, c: f32, l: f32| axis(x, pos(l), pos(c));
    let first = if cut { n / 2 } else { 0 };
    for l in first..n - 1 {
        let mut run: Option<usize> = None;
        for c in 0..n {
            let q = if c + 1 < n { [value(c, l), value(c + 1, l), value(c + 1, l + 1), value(c, l + 1)] } else { [-1.0; 4] };
            let inside = q.iter().filter(|v| **v > 0.0).count();
            if inside == 4 {
                run.get_or_insert(c);
                continue;
            }
            let (a, b) = (l as f32, l as f32 + 1.0);
            if let Some(s) = run.take() {
                for x in [x0, x1] {
                    scene.quad(put(x, s as f32, a), put(x, c as f32, a), put(x, c as f32, b), put(x, s as f32, b), color);
                }
            }
            if inside == 0 {
                continue;
            }
            let corner = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
            let (mut poly, mut cross) = (Vec::new(), Vec::new());
            for e in 0..4 {
                let (p, s) = (corner[e], corner[(e + 1) % 4]);
                let (u, v) = (q[e], q[(e + 1) % 4]);
                if u > 0.0 {
                    poly.push(p);
                }
                if (u > 0.0) != (v > 0.0) {
                    let k = u / (u - v);
                    let m = (p.0 + k * (s.0 - p.0), p.1 + k * (s.1 - p.1));
                    poly.push(m);
                    cross.push(m);
                }
            }
            let at = |x: f32, p: (f32, f32)| put(x, c as f32 + p.0, l as f32 + p.1);
            for x in [x0, x1] {
                for i in 1..poly.len().saturating_sub(1) {
                    scene.tri(at(x, poly[0]), at(x, poly[i]), at(x, poly[i + 1]), color);
                }
            }
            for s in cross.chunks_exact(2) {
                scene.quad(at(x0, s[0]), at(x0, s[1]), at(x1, s[1]), at(x1, s[0]), color);
                for x in [x0, x1] {
                    scene.line(at(x, s[0]), at(x, s[1]), EDGE, 1.2);
                }
            }
        }
    }
    if cut {
        // Cut face along the middle row.
        let l = first;
        let mut start: Option<f32> = None;
        let close = |scene: &mut Scene, a: f32, b: f32| {
            let m = l as f32;
            let k = [put(x0, a, m), put(x0, b, m), put(x1, b, m), put(x1, a, m)];
            scene.quad(k[0], k[1], k[2], k[3], lighten(color, 1.12));
            (0..4).for_each(|i| scene.line(k[i], k[(i + 1) % 4], EDGE, 1.2));
        };
        for c in 0..n - 1 {
            let (a, b) = (value(c, l), value(c + 1, l));
            let x = c as f32 + a / (a - b);
            if a <= 0.0 && b > 0.0 {
                start = Some(x);
            } else if a > 0.0 && b <= 0.0 {
                if let Some(s) = start.take() {
                    close(scene, s, x);
                }
            }
        }
    }
}

/// The motor with its case opened. `burn` carries regression per grain and whether it is firing.
pub fn motor(m: &Motor, burn: Option<(&[f64], bool)>, selected: Option<usize>, cut: bool, cache: &mut FieldCache) -> Scene {
    let mut scene = Scene::default();
    let h = &m.hardware;
    let (r, len) = ((h.case_diameter * 500.0) as f32, (h.case_length * 1e3) as f32);
    let widest = m.grains.iter().map(|g| g.diameter * 500.0).fold(0.0, f64::max) as f32;
    let bore = if widest > 0.0 && widest < r { widest } else { r * 0.92 };
    let states = grain_states(m, burn.map(|b| b.0));
    for (i, (g, s)) in m.grains.iter().zip(&states).enumerate() {
        grain(&mut scene, g, s, cache, cut, selected == Some(i));
    }
    let n = &m.nozzle;
    let (rt, re) = ((n.throat * 500.0) as f32, (n.exit * 500.0) as f32);
    let stack: f64 = h.forward_offset + m.grains.iter().map(|g| g.length).sum::<f64>();
    // Converging from the bore, straight throat, then the divergent cone.
    let conv = (bore - rt).max(0.0) / (n.conv_angle.to_radians().tan() as f32).max(0.1);
    let div = (re - rt).max(0.0) / (n.div_angle.to_radians().tan() as f32).max(0.02);
    let throat = (n.throat_length * 1e3) as f32;
    let entry = ((stack * 1e3) as f32 + 2.0).max(len - conv.min(bore) - throat);
    let (t0, t1) = (entry + conv.min(bore), entry + conv.min(bore) + throat);
    let exit = t1 + div;
    let mut lathe = Lathe { scene: &mut scene, center: [0.0; 2], cut, edges: true };
    let wall = (r - bore).max(0.3);
    let cap = ((h.forward_offset * 1e3) as f32 * 0.8).clamp(1.0, len * 0.5);
    lathe.ring(&[(0.0, 0.0), (0.0, r), (len, r), (len, r - wall), (cap, r - wall), (cap, 0.0)], METAL);
    let lip = (re + wall).min(bore).max(rt + wall);
    lathe.ring(
        &[(entry, bore), (t0, rt), (t1, rt), (exit, re), (exit, re + wall * 0.8), (t1.max(len), lip.max(re * 0.6)), (t1.max(len), bore)],
        GRAPHITE,
    );
    if let Some((_, true)) = burn {
        let l = len * 0.35;
        let flame: Vec<(f32, f32)> =
            (0..=14).map(|i| i as f32 / 14.0).map(|t| (exit + l * t, re * 0.92 * (1.0 - t * t).max(0.0).sqrt())).collect();
        let mut f = Lathe { scene: &mut scene, center: [0.0; 2], cut: false, edges: false };
        f.surface(&flame, BURNING);
    }
    scene
}

pub struct RocketView<'a> {
    pub rocket: &'a Rocket,
    pub config: &'a str,
    pub curves: &'a BTreeMap<String, ThrustCurve>,
    pub selected: Option<u32>,
    pub hidden: &'a std::collections::HashSet<u32>,
    pub cut: bool,
}

pub fn rocket(v: &RocketView) -> Scene {
    let mut scene = Scene::default();
    let l = Layout::new(v.rocket);
    let active = v.rocket.active_stages(v.config);
    let mm = |x: f64| (x * 1e3) as f32;
    for p in &l.parts {
        if v.hidden.contains(&p.part.id) || v.hidden.contains(&v.rocket.stages[p.stage].id) || !active[p.stage] {
            continue;
        }
        let picked = v.selected == Some(p.part.id);
        let [r, g, b] = p.part.color;
        // Painted black parts would vanish against the background.
        let base = Color32::from_rgb(r.max(74), g.max(78), b.max(84));
        let color = if picked { theme::ACCENT } else { base };
        let (x0, x1) = (mm(p.x), mm(p.end()));
        let outer = p.part.is_airframe();
        for c in &p.copies {
            let center = [mm(c[0]), mm(c[1])];
            let mut lathe = Lathe { scene: &mut scene, center, cut: v.cut && outer, edges: true };
            match &p.part.kind {
                Kind::Transition(t) => {
                    let n = 40;
                    let xs: Vec<f64> = (0..=n)
                        .map(|i| {
                            let u = i as f64 / n as f64;
                            p.length * if p.aft >= p.fore { u * u } else { 1.0 - (1.0 - u) * (1.0 - u) }
                        })
                        .collect();
                    let wall = if t.filled { f64::INFINITY } else { t.thickness };
                    let mut ring: Vec<(f32, f32)> = xs.iter().map(|x| (x0 + mm(*x), mm(p.radius_at(*x)))).collect();
                    ring.extend(xs.iter().rev().map(|x| (x0 + mm(*x), mm((p.radius_at(*x) - wall).max(0.0)))));
                    lathe.ring(&ring, color);
                    for (s, at, dir) in [(&t.fore_shoulder, x0, -1.0f32), (&t.aft_shoulder, x1, 1.0)] {
                        if v.cut && s.radius > 0.0 && s.length > 0.0 {
                            let (ro, e) = (mm(s.radius), at + dir * mm(s.length));
                            let ri = mm((s.radius - s.thickness).max(0.0));
                            lathe.ring(&[(at, ri), (at, ro), (e, ro), (e, ri)], lighten(color, 0.8));
                        }
                    }
                }
                Kind::BodyTube { .. } | Kind::InnerTube { .. } | Kind::Ring { .. } => {
                    if !outer && !v.cut {
                        continue;
                    }
                    let (ro, ri) = (mm(p.fore), mm(p.inner));
                    let (n, gap) = match &p.part.kind {
                        Kind::Ring { count, spacing, .. } => (*count, mm(*spacing)),
                        _ => (1, 0.0),
                    };
                    for i in 0..n {
                        let d = gap * i as f32;
                        lathe.ring(&[(x0 + d, ri), (x0 + d, ro), (x1 + d, ro), (x1 + d, ri)], color);
                    }
                }
                Kind::Recovery { .. } | Kind::ShockCord { .. } | Kind::Mass { .. } if v.cut => {
                    let ro = mm(p.fore).max(1.0);
                    lathe.ring(&[(x0, 0.0), (x0, ro), (x1, ro), (x1, 0.0)], color);
                }
                Kind::LaunchLug { count, spacing, .. } => {
                    lathe.center = [center[0] + mm(p.body_radius + p.fore), center[1]];
                    for i in 0..*count {
                        let d = mm(*spacing) * i as f32;
                        let (ro, ri) = (mm(p.fore), mm(p.inner));
                        lathe.ring(&[(x0 + d, ri), (x0 + d, ro), (x1 + d, ro), (x1 + d, ri)], color);
                    }
                }
                Kind::RailButton { outer: od, height, count, spacing, .. } => {
                    for i in 0..*count {
                        let x = x0 + mm(*spacing) * i as f32;
                        let (r0, r1, w) = (mm(p.body_radius), mm(p.body_radius + height), mm(*od) / 2.0);
                        block(&mut scene, (x - w, x + w), (r0, r1), (-w, w), color);
                    }
                }
                Kind::Fins(f) => {
                    let pts: Vec<(f32, f32)> =
                        f.planform.points().iter().map(|q| (mm(q[0]), mm(q[1] + p.body_radius))).collect();
                    let faces = triangulate(&pts);
                    let half = mm(f.thickness).max(0.6) / 2.0;
                    for i in 0..f.count {
                        let a = f.rotation as f32 + TAU * i as f32 / f.count as f32 + if f.count == 4 { PI / 4.0 } else { 0.0 };
                        let (s, co) = a.sin_cos();
                        let at = |q: (f32, f32), side: f32| {
                            let t = side * half;
                            axis(x0 + q.0, center[0] + q.1 * s + t * co, center[1] + q.1 * co - t * s)
                        };
                        for side in [-1.0, 1.0] {
                            for t in &faces {
                                scene.tri(at(pts[t[0]], side), at(pts[t[1]], side), at(pts[t[2]], side), color);
                            }
                        }
                        for k in 0..pts.len() {
                            let (q, w) = (pts[k], pts[(k + 1) % pts.len()]);
                            scene.quad(at(q, -1.0), at(w, -1.0), at(w, 1.0), at(q, 1.0), color);
                            scene.line(at(q, -1.0), at(w, -1.0), EDGE, 1.2);
                            scene.line(at(q, 1.0), at(w, 1.0), EDGE, 1.2);
                        }
                    }
                }
                _ => {}
            }
            // The installed motor.
            let Some(m) = p.part.mount() else { continue };
            let key = m.motors.get(v.config).map(|x| &x.motor);
            let Some(c) = key.and_then(|k| v.curves.get(k).or(v.rocket.motors.get(k))) else { continue };
            let end = x1 + mm(m.overhang);
            let (ro, start) = (mm(c.diameter) / 2.0, end - mm(c.length));
            let mut lathe = Lathe { scene: &mut scene, center, cut: false, edges: true };
            lathe.ring(&[(start, 0.0), (start, ro), (end, ro), (end, ro * 0.35), (end - ro * 0.5, 0.0)], METAL);
        }
    }
    scene
}

fn block(scene: &mut Scene, x: (f32, f32), u: (f32, f32), v: (f32, f32), color: Color32) {
    let c = |i: usize| {
        axis(
            if i & 1 == 0 { x.0 } else { x.1 },
            if i & 2 == 0 { u.0 } else { u.1 },
            if i & 4 == 0 { v.0 } else { v.1 },
        )
    };
    for [a, b, d, e] in [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]] {
        scene.quad(c(a), c(b), c(d), c(e), color);
        for (p, q) in [(a, b), (b, d), (d, e), (e, a)] {
            scene.line(c(p), c(q), EDGE, 1.0);
        }
    }
}

/// Flight paths in metres, with drop lines to the ground. `now` marks the main branch.
pub fn trajectory(f: &rc_flight::FlightResult, now: Option<f64>) -> Scene {
    let mut scene = Scene::default();
    for (k, b) in f.branches.iter().enumerate() {
        let color = theme::SERIES[k % theme::SERIES.len()];
        let step = (b.samples.len() / 500).max(1);
        let pts: Vec<P3> = b
            .samples
            .iter()
            .step_by(step)
            .chain(b.samples.last())
            .map(|p| [p.east as f32, p.north as f32, p.altitude as f32])
            .collect();
        for w in pts.windows(2) {
            scene.line(w[0], w[1], color, 2.6);
            scene.line([w[0][0], w[0][1], 0.0], [w[1][0], w[1][1], 0.0], color.gamma_multiply(0.45), 1.4);
        }
        for p in pts.iter().step_by(25) {
            scene.line(*p, [p[0], p[1], 0.0], theme::LINE, 1.0);
        }
    }
    let (_, hi) = scene.bounds();
    if let (Some(t), Some(b)) = (now, f.branches.first()) {
        if let Some(p) = b.samples.iter().find(|p| p.time >= t).or(b.samples.last()) {
            let (c, s) = ([p.east as f32, p.north as f32, p.altitude as f32], hi[2] * 0.012);
            for k in 0..3 {
                let (mut a, mut b) = (c, c);
                a[k] -= s;
                b[k] += s;
                scene.line(a, b, theme::TEXT, 4.0);
            }
        }
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concave_outline_keeps_its_area() {
        let p = [(0.0_f32, 0.0_f32), (4.0, 0.0), (4.0, 4.0), (2.0, 1.0), (0.0, 4.0)];
        let area = |t: &[usize; 3]| {
            let [a, b, c] = t.map(|i| p[i]);
            ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() / 2.0
        };
        let total: f32 = triangulate(&p).iter().map(area).sum();
        assert!((total - 10.0).abs() < 1e-4, "{total}");
    }

    #[test]
    fn every_grain_shape_has_a_mesh() {
        let mut m = Motor::example();
        let mut cache = FieldCache::new();
        for s in Grain::templates(0.05) {
            m.grains[0].shape = s;
            m.grains[0].diameter = 0.05;
            let name = m.grains[0].type_name();
            m.grains.truncate(1);
            for cut in [false, true] {
                let full = motor(&m, None, None, cut, &mut cache);
                assert!(full.tris.len() > 500, "{name}");
                let (lo, hi) = full.bounds();
                assert!(lo.iter().chain(&hi).all(|v| v.is_finite()), "{name}");
            }
        }
    }
}
