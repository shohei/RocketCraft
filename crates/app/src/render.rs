//! A small software 3D renderer: z-buffered flat shading with edge lines.
//!
//! It draws into an image, so it needs no GPU pipeline of its own and behaves the
//! same on every platform.
use eframe::egui::{Color32, ColorImage};

pub type P3 = [f32; 3];

pub fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn dot(a: P3, b: P3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

#[derive(Clone, Default)]
pub struct Scene {
    pub tris: Vec<([P3; 3], Color32)>,
    pub lines: Vec<([P3; 2], Color32, f32)>,
}

impl Scene {
    pub fn tri(&mut self, a: P3, b: P3, c: P3, color: Color32) {
        self.tris.push(([a, b, c], color));
    }
    pub fn quad(&mut self, a: P3, b: P3, c: P3, d: P3, color: Color32) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }
    pub fn line(&mut self, a: P3, b: P3, color: Color32, width: f32) {
        self.lines.push(([a, b], color, width));
    }
    pub fn bounds(&self) -> (P3, P3) {
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let points = self.tris.iter().flat_map(|t| t.0).chain(self.lines.iter().flat_map(|l| l.0));
        for p in points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if lo[0] > hi[0] { ([-1.0; 3], [1.0; 3]) } else { (lo, hi) }
    }
}

/// Orthographic orbit camera; z is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub target: P3,
    /// World height covered by the viewport.
    pub height: f32,
}

impl Camera {
    pub const ISO: (f32, f32) = (-0.7, 0.42);

    /// Right, up and towards-viewer unit vectors.
    pub fn axes(&self) -> [P3; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [[cy, sy, 0.0], [-sy * sp, cy * sp, cp], [sy * cp, -cy * cp, sp]]
    }
    /// Position in viewport units: x, y in -0.5..0.5 of the height, and depth.
    pub fn project(&self, p: P3) -> P3 {
        let d = sub(p, self.target);
        let [r, u, f] = self.axes();
        [dot(d, r) / self.height, -dot(d, u) / self.height, dot(d, f)]
    }
    pub fn fit(&mut self, bounds: (P3, P3), aspect: f32) {
        let (lo, hi) = bounds;
        self.target = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        self.height = 1.0;
        let (mut w, mut h) = (1e-6f32, 1e-6f32);
        for i in 0..8 {
            let pick = |k: usize| if i >> k & 1 == 1 { hi[k] } else { lo[k] };
            let q = self.project([pick(0), pick(1), pick(2)]);
            w = w.max(2.0 * q[0].abs());
            h = h.max(2.0 * q[1].abs());
        }
        self.height = h.max(w / aspect.max(0.1)) * 1.15;
    }
}

/// Render at `size` physical pixels, with 2x2 supersampling when `smooth`.
pub fn render(scene: &Scene, cam: &Camera, size: [usize; 2], smooth: bool) -> ColorImage {
    let k = if smooth { 2 } else { 1 };
    let (w, h) = (size[0] * k, size[1] * k);
    let place = |p: P3| -> P3 {
        let q = cam.project(p);
        [q[0] * h as f32 + w as f32 / 2.0, q[1] * h as f32 + h as f32 / 2.0, q[2]]
    };
    let [right, up, eye] = cam.axes();
    let mix = |a: f32, b: f32, c: f32| unit([0, 1, 2].map(|i| a * right[i] + b * up[i] + c * eye[i]));
    let (key, fill) = (mix(-0.45, 0.7, 0.75), mix(0.8, -0.1, 0.5));
    let tris: Vec<([P3; 3], [u8; 3])> = scene
        .tris
        .iter()
        .filter_map(|(t, c)| {
            let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            // Surfaces are two-sided: light the side that faces the viewer.
            let n = if dot(n, eye) < 0.0 { n.map(|v| -v) } else { n };
            let l = 0.34 + 0.56 * dot(n, key).max(0.0) + 0.18 * dot(n, fill).max(0.0);
            let s = t.map(place);
            let inside = |k: usize, lim: usize| s.iter().any(|p| p[k] >= 0.0) && s.iter().any(|p| p[k] < lim as f32);
            (inside(0, w) && inside(1, h))
                .then(|| (s, [c.r(), c.g(), c.b()].map(|v| (v as f32 * l).min(255.0) as u8)))
        })
        .collect();
    let lines: Vec<(P3, P3, Color32, f32)> =
        scene.lines.iter().map(|(l, c, t)| (place(l[0]), place(l[1]), *c, t * k as f32 / 2.0)).collect();
    // Lift lines off the surfaces they outline.
    let bias = cam.height * 0.004;

    let mut pixels = vec![[0u8; 4]; w * h];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(12);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (band, out) in pixels.chunks_mut(rows * w).enumerate() {
            let (tris, lines) = (&tris, &lines);
            s.spawn(move || {
                let top = band * rows;
                let tall = out.len() / w;
                let mut depth = vec![f32::NEG_INFINITY; out.len()];
                for (t, c) in tris {
                    fill_triangle(t, *c, w, top, tall, out, &mut depth);
                }
                for (a, b, c, half) in lines {
                    stroke(*a, *b, *c, *half, bias, w, top, tall, out, &depth);
                }
            });
        }
    });

    let pixels = if k == 1 {
        pixels.iter().map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3])).collect()
    } else {
        let mut v = Vec::with_capacity(size[0] * size[1]);
        for y in 0..size[1] {
            for x in 0..size[0] {
                let i = 2 * y * w + 2 * x;
                let (a, b, c, d) = (pixels[i], pixels[i + 1], pixels[i + w], pixels[i + w + 1]);
                let m = |n: usize| ((a[n] as u16 + b[n] as u16 + c[n] as u16 + d[n] as u16 + 2) / 4) as u8;
                v.push(Color32::from_rgba_premultiplied(m(0), m(1), m(2), m(3)));
            }
        }
        v
    };
    ColorImage::new(size, pixels)
}

fn fill_triangle(t: &[P3; 3], c: [u8; 3], w: usize, top: usize, tall: usize, out: &mut [[u8; 4]], depth: &mut [f32]) {
    let [a, b, d] = *t;
    let area = (b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0]);
    if area.abs() < 1e-6 {
        return;
    }
    let ys = [a[1], b[1], d[1]];
    let y0 = (ys.iter().copied().fold(f32::INFINITY, f32::min) - 0.5).ceil().max(top as f32) as usize;
    let y1 = (ys.iter().copied().fold(f32::NEG_INFINITY, f32::max) - 0.5).floor().min((top + tall) as f32 - 1.0);
    if y1 < y0 as f32 {
        return;
    }
    // Depth is linear over the screen for an orthographic view.
    let dzdx = ((b[2] - a[2]) * (d[1] - a[1]) - (d[2] - a[2]) * (b[1] - a[1])) / area;
    let dzdy = ((d[2] - a[2]) * (b[0] - a[0]) - (b[2] - a[2]) * (d[0] - a[0])) / area;
    for y in y0..=y1 as usize {
        let py = y as f32 + 0.5;
        let (mut x0, mut x1) = (f32::INFINITY, f32::NEG_INFINITY);
        for (p, q) in [(a, b), (b, d), (d, a)] {
            let (lo, hi) = if p[1] < q[1] { (p, q) } else { (q, p) };
            if py >= lo[1] && py <= hi[1] && hi[1] > lo[1] {
                let x = lo[0] + (py - lo[1]) / (hi[1] - lo[1]) * (hi[0] - lo[0]);
                x0 = x0.min(x);
                x1 = x1.max(x);
            }
        }
        let first = (x0 - 0.5).ceil().max(0.0);
        let last = (x1 - 0.5).floor().min(w as f32 - 1.0);
        if !(last >= first) {
            continue;
        }
        let row = (y - top) * w;
        let mut z = a[2] + (first + 0.5 - a[0]) * dzdx + (py - a[1]) * dzdy;
        for x in first as usize..=last as usize {
            let i = row + x;
            if z > depth[i] {
                depth[i] = z;
                out[i] = [c[0], c[1], c[2], 255];
            }
            z += dzdx;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke(a: P3, b: P3, c: Color32, half: f32, bias: f32, w: usize, top: usize, tall: usize, out: &mut [[u8; 4]], depth: &[f32]) {
    let reach = half + 1.0;
    let y0 = (a[1].min(b[1]) - reach).max(top as f32);
    let y1 = (a[1].max(b[1]) + reach).min((top + tall) as f32 - 1.0);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if y1 < y0 || len2 < 1e-9 {
        return;
    }
    let len = len2.sqrt();
    for y in y0 as usize..=y1 as usize {
        let py = y as f32 + 0.5 - a[1];
        // Pixels whose distance to the infinite line is below `reach`.
        let (mut x0, mut x1) = (a[0].min(b[0]) - reach, a[0].max(b[0]) + reach);
        if dy.abs() > 1e-3 {
            let mid = a[0] + py * dx / dy;
            let span = reach * len / dy.abs();
            x0 = x0.max(mid - span);
            x1 = x1.min(mid + span);
        }
        let (x0, x1) = (x0.max(0.0), x1.min(w as f32 - 1.0));
        if x1 < x0 {
            continue;
        }
        for x in x0 as usize..=x1 as usize {
            let px = x as f32 + 0.5 - a[0];
            let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
            let far = (px - t * dx).hypot(py - t * dy);
            let cover = (half + 0.5 - far).clamp(0.0, 1.0);
            let i = (y - top) * w + x;
            if cover > 0.0 && a[2] + t * (b[2] - a[2]) + bias >= depth[i] {
                let src = [c.r(), c.g(), c.b(), c.a()];
                let keep = 1.0 - cover * c.a() as f32 / 255.0;
                for k in 0..4 {
                    out[i][k] = (src[k] as f32 * cover + out[i][k] as f32 * keep) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_axes_are_right_handed() {
        for (yaw, pitch) in [(0.0, 0.0), Camera::ISO, (2.0, -0.8)] {
            let [r, u, f] = Camera { yaw, pitch, target: [0.0; 3], height: 1.0 }.axes();
            let c = cross(r, u);
            assert!((0..3).all(|k| (c[k] - f[k]).abs() < 1e-5), "{c:?} {f:?}");
        }
    }

    #[test]
    fn nearer_surface_wins_and_hides_lines() {
        let cam = Camera { yaw: 0.0, pitch: 0.0, target: [0.0; 3], height: 2.0 };
        let mut s = Scene::default();
        // Looking along +y: the smaller y is nearer.
        for (y, c) in [(0.5, Color32::RED), (-0.5, Color32::GREEN)] {
            s.quad([-0.5, y, -0.5], [0.5, y, -0.5], [0.5, y, 0.5], [-0.5, y, 0.5], c);
        }
        s.line([-0.9, 0.3, 0.0], [0.9, 0.3, 0.0], Color32::WHITE, 2.0);
        for smooth in [false, true] {
            let img = render(&s, &cam, [100, 100], smooth);
            let centre = img[(50, 50)];
            assert!(centre.g() > 0 && centre.r() == 0, "{centre:?}");
            assert!(img[(10, 50)].r() > 100, "line visible outside the plate");
            assert_eq!(img[(2, 2)].a(), 0);
        }
    }
}
