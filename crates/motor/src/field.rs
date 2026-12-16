//! Regression field for arbitrary cores: second-order fast marching, face-area
//! curve and iso-contour length.
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const SMOOTH_WINDOW: usize = 31;
const SMOOTH_ORDER: usize = 5;

#[derive(Clone, Debug)]
pub struct Field {
    pub dim: usize,
    /// Normalised burn distance (grain radius = 1); 0 in the core, NaN outside the grain.
    pub dist: Vec<f64>,
    pub max: f64,
    /// Smoothed pixel count still unburned at distance `i / dim`.
    face: Vec<f64>,
}

struct Node(f64, usize);
impl PartialEq for Node {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}
impl Eq for Node {}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0) // min-heap
    }
}

impl Field {
    /// `is_core(x, y)` is evaluated on [-1, 1]². Returns `None` if nothing can burn.
    pub fn build(dim: usize, is_core: impl Fn(f64, f64) -> bool) -> Option<Field> {
        let dim = dim.max(64);
        let at = |i: usize| -1.0 + 2.0 * i as f64 / (dim - 1) as f64;
        let mut dist = vec![f64::NAN; dim * dim];
        let mut frozen = vec![false; dim * dim];
        let mut core = Vec::new();
        for r in 0..dim {
            for c in 0..dim {
                let (x, y) = (at(c), at(r));
                if x * x + y * y > 1.0 {
                    continue;
                }
                let i = r * dim + c;
                if is_core(x, y) {
                    dist[i] = 0.0;
                    frozen[i] = true;
                    core.push(i);
                } else {
                    dist[i] = f64::INFINITY;
                }
            }
        }
        if core.is_empty() {
            return None;
        }
        let mut heap = BinaryHeap::new();
        let h = 1.0 / dim as f64;
        let relax = |i: usize, dist: &mut [f64], frozen: &[bool], heap: &mut BinaryHeap<Node>| {
            if let Some(v) = solve(i, dim, h, dist, frozen) {
                if v < dist[i] {
                    dist[i] = v;
                    heap.push(Node(v, i));
                }
            }
        };
        for &i in &core {
            for n in neighbours(i, dim) {
                if !frozen[n] && !dist[n].is_nan() {
                    relax(n, &mut dist, &frozen, &mut heap);
                }
            }
        }
        while let Some(Node(v, i)) = heap.pop() {
            if frozen[i] || v > dist[i] {
                continue;
            }
            frozen[i] = true;
            for n in neighbours(i, dim) {
                if !frozen[n] && !dist[n].is_nan() {
                    relax(n, &mut dist, &frozen, &mut heap);
                }
            }
        }
        // Half-unit cells were used above; double to get units of grain radius.
        let mut max: f64 = 0.0;
        for d in dist.iter_mut() {
            *d = if d.is_infinite() { 0.0 } else { *d * 2.0 };
            if *d > max {
                max = *d;
            }
        }
        if max == 0.0 {
            return None;
        }
        let n = (max * dim as f64) as usize + 2;
        let mut hist = vec![0usize; n + 1];
        for d in dist.iter().filter(|d| **d > 0.0) {
            // Cell counts towards every level i with dist > i/dim.
            hist[((d * dim as f64).ceil() as usize).min(n)] += 1;
        }
        let mut counts = vec![0.0; n];
        let mut run = 0usize;
        for i in (0..n).rev() {
            run += hist[i + 1];
            counts[i] = run as f64;
        }
        Some(Field { dim, dist, max, face: smooth(&counts) })
    }

    /// Unburned face area as a fraction of the bounding square, at normalised depth `d`.
    pub fn face_fraction(&self, d: f64) -> f64 {
        let x = d * self.dim as f64;
        let i = x.max(0.0) as usize;
        if i + 1 >= self.face.len() {
            return 0.0;
        }
        let f = x - i as f64;
        (self.face[i] * (1.0 - f) + self.face[i + 1] * f) / (self.dim * self.dim) as f64
    }

    /// Length (in cells) of the burning contour at depth `d`, ignoring the case wall.
    pub fn perimeter_cells(&self, d: f64) -> f64 {
        let mut total = 0.0;
        self.contour(d, |a, b| total += (a.0 - b.0).hypot(a.1 - b.1));
        total
    }

    /// Calls `emit` with each contour segment as (x, y) pairs in cell coordinates.
    pub fn contour(&self, level: f64, mut emit: impl FnMut((f64, f64), (f64, f64))) {
        let n = self.dim;
        let half = n as f64 / 2.0;
        let limit = (half - 3.0) * (half - 3.0);
        for r in 3..n - 4 {
            let y = r as f64 + 0.5 - half;
            for c in 3..n - 4 {
                let i = r * n + c;
                let q = [self.dist[i], self.dist[i + 1], self.dist[i + n + 1], self.dist[i + n]];
                let hot = q.iter().filter(|v| **v > level).count();
                if hot == 0 || hot == 4 {
                    continue;
                }
                let x = c as f64 + 0.5 - half;
                if x * x + y * y > limit || q.iter().any(|v| v.is_nan()) {
                    continue;
                }
                // Walk the cell edges and collect crossings in order.
                let corner = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                let mut pts = [(0.0, 0.0); 4];
                let mut k = 0;
                for e in 0..4 {
                    let (a, b) = (q[e], q[(e + 1) % 4]);
                    if (a > level) != (b > level) {
                        let f = (level - a) / (b - a);
                        let (p, s) = (corner[e], corner[(e + 1) % 4]);
                        pts[k] = (
                            c as f64 + p.0 + f * (s.0 - p.0),
                            r as f64 + p.1 + f * (s.1 - p.1),
                        );
                        k += 1;
                    }
                }
                emit(pts[0], pts[1]);
                if k == 4 {
                    emit(pts[2], pts[3]);
                }
            }
        }
    }
}

fn neighbours(i: usize, n: usize) -> impl Iterator<Item = usize> {
    let (r, c) = (i / n, i % n);
    [
        (r > 0).then(|| i - n),
        (r + 1 < n).then(|| i + n),
        (c > 0).then(|| i - 1),
        (c + 1 < n).then(|| i + 1),
    ]
    .into_iter()
    .flatten()
}

/// Upwind quadratic for |∇d| = 1, second order where two frozen cells line up.
fn solve(i: usize, n: usize, h: f64, dist: &[f64], frozen: &[bool]) -> Option<f64> {
    let (r, c) = (i / n, i % n);
    let axis = |pos: usize, stride: usize| -> Option<(f64, f64)> {
        let mut best: Option<(f64, Option<f64>)> = None;
        for dir in [-1isize, 1] {
            let p1 = pos as isize + dir;
            if p1 < 0 || p1 >= n as isize {
                continue;
            }
            let j = (i as isize + dir * stride as isize) as usize;
            if !frozen[j] || best.is_some_and(|b| b.0 <= dist[j]) {
                continue;
            }
            let p2 = pos as isize + 2 * dir;
            let second = (p2 >= 0 && p2 < n as isize)
                .then(|| (i as isize + 2 * dir * stride as isize) as usize)
                .filter(|&j2| frozen[j2] && dist[j2] <= dist[j])
                .map(|j2| dist[j2]);
            best = Some((dist[j], second));
        }
        best.map(|(d1, d2)| match d2 {
            Some(d2) => (2.25 / (h * h), (4.0 * d1 - d2) / 3.0),
            None => (1.0 / (h * h), d1),
        })
    };
    let axes = [axis(c, 1), axis(r, n)];
    let (mut a, mut b, mut k) = (0.0, 0.0, -1.0);
    for (w, t) in axes.iter().flatten() {
        a += w;
        b -= 2.0 * w * t;
        k += w * t * t;
    }
    if a == 0.0 {
        return None;
    }
    let disc = b * b - 4.0 * a * k;
    if disc >= 0.0 {
        return Some((-b + disc.sqrt()) / (2.0 * a));
    }
    axes.iter().flatten().map(|(w, t)| t + 1.0 / w.sqrt()).min_by(f64::total_cmp)
}

/// Savitzky–Golay smoothing; the ends use the polynomial fitted to the outermost window.
fn smooth(y: &[f64]) -> Vec<f64> {
    let w = if y.len() >= SMOOTH_WINDOW { SMOOTH_WINDOW } else { (y.len() - 1) | 1 };
    if w > y.len() || w <= SMOOTH_ORDER + 1 {
        return y.to_vec();
    }
    let half = w / 2;
    let basis = |i: usize| -> [f64; SMOOTH_ORDER + 1] {
        let x = (i as f64 - half as f64) / half as f64;
        std::array::from_fn(|p| x.powi(p as i32))
    };
    let m = SMOOTH_ORDER + 1;
    let mut normal = vec![vec![0.0; m]; m];
    for i in 0..w {
        let b = basis(i);
        for p in 0..m {
            for q in 0..m {
                normal[p][q] += b[p] * b[q];
            }
        }
    }
    let fit = |start: usize, at: usize| -> f64 {
        let mut rhs = vec![0.0; m];
        for i in 0..w {
            let b = basis(i);
            for p in 0..m {
                rhs[p] += b[p] * y[start + i];
            }
        }
        let coef = solve_linear(normal.clone(), rhs);
        basis(at).iter().zip(&coef).map(|(b, c)| b * c).sum()
    };
    (0..y.len())
        .map(|i| {
            let start = i.saturating_sub(half).min(y.len() - w);
            fit(start, i - start)
        })
        .collect()
}

/// Gaussian elimination with partial pivoting for small dense systems.
pub fn solve_linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            for k in c..n {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|k| a[c][k] * b[k]).sum();
        b[c] = (b[c] - s) / a[c][c];
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circular_core_matches_analytic_geometry() {
        let f = Field::build(500, |x, y| x * x + y * y < 0.16).unwrap();
        assert!((f.max - 0.6).abs() < 0.01, "web {}", f.max);
        for d in [0.1, 0.3, 0.5] {
            let r: f64 = 0.4 + d;
            let area = std::f64::consts::PI * (1.0 - r * r) / 4.0;
            assert!((f.face_fraction(d) - area).abs() < 0.004, "area at {d}");
            let per = std::f64::consts::PI * r * 500.0;
            assert!((f.perimeter_cells(d) / per - 1.0).abs() < 0.02, "perimeter at {d}");
        }
    }
}
