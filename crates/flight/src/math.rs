//! Small vector, quaternion and interpolation helpers.
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3(pub f64, pub f64, pub f64);

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        V3(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        V3(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        V3(self.0 * k, self.1 * k, self.2 * k)
    }
}
impl V3 {
    pub fn dot(self, o: V3) -> f64 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub fn cross(self, o: V3) -> V3 {
        V3(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    /// Rotate about the z axis by the angle with the given sine and cosine.
    pub fn rot_z(self, sin: f64, cos: f64) -> V3 {
        V3(cos * self.0 - sin * self.1, sin * self.0 + cos * self.1, self.2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f64,
    pub v: V3,
}

impl Quat {
    /// Rotation vector (axis times angle) to quaternion.
    pub fn rotation(r: V3) -> Quat {
        let a = r.len();
        if a < 1e-12 {
            return Quat { w: 1.0, v: r * 0.5 };
        }
        Quat { w: (a / 2.0).cos(), v: r * ((a / 2.0).sin() / a) }
    }
    pub fn then(self, left: Quat) -> Quat {
        Quat {
            w: left.w * self.w - left.v.dot(self.v),
            v: self.v * left.w + left.v * self.w + left.v.cross(self.v),
        }
    }
    pub fn normalized(self) -> Quat {
        let n = (self.w * self.w + self.v.dot(self.v)).sqrt();
        Quat { w: self.w / n, v: self.v * (1.0 / n) }
    }
    /// Body to world.
    pub fn rotate(self, p: V3) -> V3 {
        let t = self.v.cross(p) * 2.0;
        p + t * self.w + self.v.cross(t)
    }
    /// World to body.
    pub fn unrotate(self, p: V3) -> V3 {
        Quat { w: self.w, v: self.v * -1.0 }.rotate(p)
    }
}

/// Piecewise-linear table, constant beyond its ends.
#[derive(Clone, Debug, Default)]
pub struct Table(pub Vec<(f64, f64)>);

impl Table {
    pub fn new(points: &[(f64, f64)]) -> Table {
        let mut t = Table(points.to_vec());
        t.sort();
        t
    }
    pub fn sort(&mut self) {
        self.0.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.0.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-12);
    }
    pub fn at(&self, x: f64) -> f64 {
        let t = &self.0;
        let i = t.partition_point(|p| p.0 <= x);
        if i == 0 {
            return t.first().map_or(0.0, |p| p.1);
        }
        if i == t.len() {
            return t[i - 1].1;
        }
        let (a, b) = (t[i - 1], t[i]);
        a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
    }
}

/// Polynomial meeting constraints `(x, derivative order, value)`; lowest power first.
pub fn fit_poly(constraints: &[(f64, usize, f64)]) -> Vec<f64> {
    let n = constraints.len();
    let rows = constraints
        .iter()
        .map(|&(x, d, _)| {
            (0..n)
                .map(|p| if p < d { 0.0 } else { (0..d).map(|k| (p - k) as f64).product::<f64>() * x.powi((p - d) as i32) })
                .collect()
        })
        .collect();
    rc_motor::field::solve_linear(rows, constraints.iter().map(|c| c.2).collect())
}

pub fn poly(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |s, k| s * x + k)
}
