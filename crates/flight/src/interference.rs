//! Lift that fins and a cylindrical body induce on each other, after NACA Report 1307.
//!
//! Follows OpenRocket 26.11, including its digitized charts 3, 15 and 16, so that both
//! programs place the centre of pressure alike. <https://ntrs.nasa.gov/citations/19930091008>
use std::f64::consts::PI;

const SUBSONIC: f64 = 0.9;
const SUPERSONIC: f64 = 1.5;
const EDGE: f64 = 1e-6;
/// Equation 22: above this the planar pressure field applies.
const PLANAR: f64 = 4.0;
const FADE: f64 = 0.25;
/// The charts end here.
const MAX_RADIUS: f64 = 0.6;

// Chart families run over radius / total semispan; charts 15 and 16 are indexed by the unswept
// edge (leading, midchord, trailing), then the taper ratio (0, 1/2, 1).
const NODES: [f64; 16] = [ -0.9894009349916499, -0.9445750230732326, -0.8656312023878318, -0.7554044083550030, -0.6178762444026438, -0.4580167776572274, -0.2816035507792589, -0.0950125098376374, 0.0950125098376374, 0.2816035507792589, 0.4580167776572274, 0.6178762444026438, 0.7554044083550030, 0.8656312023878318, 0.9445750230732326, 0.9894009349916499 ];
const WEIGHTS: [f64; 16] = [ 0.0271524594117541, 0.0622535239386479, 0.0951585116824928, 0.1246289712555339, 0.1495959888165767, 0.1691565193950025, 0.1826034150449236, 0.1894506104550685, 0.1894506104550685, 0.1826034150449236, 0.1691565193950025, 0.1495959888165767, 0.1246289712555339, 0.0951585116824928, 0.0622535239386479, 0.0271524594117541 ];
const C3_RADIUS: [f64; 10] = [ 0.0, 0.05, 0.10, 0.15, 0.20, 0.30, 0.40, 0.60, 0.80, 1.0 ];
const C3: [[f64; 10]; 3] = [ [ 1.000, 0.944, 0.875, 0.852, 0.865, 0.905, 0.925, 0.960, 0.985, 1.000 ], [ 1.000, 0.945, 0.915, 0.920, 0.940, 0.960, 0.973, 0.990, 0.998, 1.000 ], [ 1.000, 0.960, 0.944, 0.950, 0.965, 0.978, 0.986, 0.996, 1.000, 1.000 ] ];
const C15_AT: [f64; 9] = [ 0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0 ];
const C15: [f64; 9] = [ 0.0, 0.23, 0.43, 0.61, 0.75, 0.86, 0.94, 0.985, 1.0 ];
const C15_RECT_AT: [f64; 5] = [ 0.0, 0.25, 0.5, 0.75, 1.0 ];
const C15_RECT: [[f64; 5]; 4] = [ [ 0.0, 0.10, 0.70, 0.94, 1.0 ], [ 0.0, 0.359, 0.705, 0.872, 1.0 ], [ 0.0, 0.336, 0.690, 0.858, 1.0 ], [ 0.0, 0.275, 0.550, 0.775, 1.0 ] ];
const C15_SCALE: [[[f64; 4]; 3]; 3] = [ [ [ 1.00, 0.98, 0.94, 0.90 ], [ 1.00, 0.97, 0.92, 0.87 ], [ 1.00, 0.97, 0.92, 0.87 ] ], [ [ 1.00, 0.98, 0.93, 0.88 ], [ 1.00, 0.98, 0.93, 0.88 ], [ 1.00, 0.97, 0.92, 0.87 ] ], [ [ 1.00, 1.00, 1.00, 1.00 ], [ 1.00, 0.98, 0.94, 0.90 ], [ 1.00, 0.97, 0.92, 0.87 ] ] ];
const C16_AT: [f64; 17] = [ 0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 6.5, 7.0, 7.5, 8.0 ];
const C16: [[[f64; 17]; 3]; 3] = [ [ [ 0.0, 0.48, 0.68, 0.80, 0.88, 0.93, 0.96, 0.98, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ], [ 0.0, 0.44, 0.67, 0.80, 0.88, 0.93, 0.96, 0.98, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ], [ 0.0, 0.45, 0.66, 0.79, 0.86, 0.91, 0.94, 0.97, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ] ], [ [ 0.0, 0.35, 0.57, 0.71, 0.82, 0.90, 0.95, 0.99, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ], [ 0.0, 0.34, 0.54, 0.70, 0.82, 0.90, 0.94, 0.97, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ], [ 0.0, 0.45, 0.66, 0.79, 0.86, 0.91, 0.94, 0.97, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ] ], [ [ 0.0, 0.15, 0.29, 0.41, 0.53, 0.64, 0.73, 0.80, 0.86, 0.90, 0.94, 0.96, 0.98, 0.99, 1.0, 1.0, 1.0 ], [ 0.0, 0.30, 0.50, 0.65, 0.76, 0.84, 0.90, 0.95, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ], [ 0.0, 0.45, 0.66, 0.79, 0.86, 0.91, 0.94, 0.97, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0 ] ] ];
const C16_SCALE: [[[f64; 4]; 3]; 3] = [ [ [ 1.00, 1.05, 1.10, 1.15 ], [ 1.00, 1.02, 1.04, 1.06 ], [ 1.00, 1.00, 1.00, 1.00 ] ], [ [ 1.00, 1.15, 1.10, 1.05 ], [ 1.00, 1.08, 1.05, 1.02 ], [ 1.00, 1.00, 1.00, 1.00 ] ], [ [ 1.00, 1.75, 1.75, 1.75 ], [ 1.00, 1.12, 1.08, 1.05 ], [ 1.00, 1.00, 1.00, 1.00 ] ] ];

/// Load on the body per load on the isolated fins, and where it acts from the root leading edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carry {
    pub factor: f64,
    pub cp: f64,
}

#[derive(Clone, Copy, Debug)]
struct Pressure {
    lift: f64,
    moment: f64,
    beta_m: f64,
}

/// One trapezoidal fin pair on a cylinder.
#[derive(Clone, Debug)]
pub struct Interference {
    r: f64,
    span: f64,
    root: f64,
    tip: f64,
    sweep: f64,
    aspect: f64,
    /// End of the cylinder behind the root leading edge.
    body_end: f64,
    /// Beta where the planar pressure field starts to apply, and the field there.
    limit: Option<(f64, Pressure)>,
    at_supersonic: Pressure,
}

fn mix(a: f64, b: f64, f: f64) -> f64 {
    a + f * (b - a)
}
fn smooth(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}
fn along(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    if x <= xs[0] {
        return ys[0];
    }
    match xs.iter().position(|v| x <= *v) {
        Some(i) => mix(ys[i - 1], ys[i], (x - xs[i - 1]) / (xs[i] - xs[i - 1])),
        None => ys[ys.len() - 1],
    }
}

/// Lift of the fins beside the body over that of the fins alone (equation 14).
pub fn fin_factor(tau: f64) -> f64 {
    if tau <= EDGE {
        return 1.0;
    }
    if tau >= 1.0 {
        return 2.0;
    }
    let inv = 1.0 / tau;
    let angle = 0.5 * (0.5 * (inv - tau)).atan() + PI / 4.0;
    2.0 / PI * ((1.0 + tau.powi(4)) * angle - tau * tau * (inv - tau + 2.0 * tau.atan())) / (1.0 - tau).powi(2)
}

/// Both loads together, for shapes the report does not cover.
pub fn simple_factor(tau: f64, mach: f64) -> f64 {
    let body = ((SUPERSONIC - mach) / (SUPERSONIC - SUBSONIC)).clamp(0.0, 1.0);
    (1.0 + tau) * (1.0 + body * tau)
}

/// Lift of canted fins beside a body without incidence (equation 19, chart 3).
pub fn cant_factor(tau: f64, mach: f64, aspect: f64, rectangular: bool) -> f64 {
    let slender = if tau <= EDGE || tau >= 1.0 {
        1.0
    } else {
        let t = 1.0 / tau;
        let (t2, u) = (t * t, t - 1.0);
        let a = ((t2 - 1.0) / (t2 + 1.0)).asin();
        let c = (t2 + 1.0).powi(2) / (t2 * u * u);
        (PI * PI * (t + 1.0).powi(2) / (4.0 * t2) + PI * c * a - 2.0 * PI * (t + 1.0) / (t * u) + c * a * a
            - 4.0 * (t + 1.0) * a / (t * u)
            + 8.0 / (u * u) * ((t2 + 1.0) / (2.0 * t)).ln())
            / (PI * PI)
    };
    let ba = (mach * mach - 1.0).max(0.0).sqrt() * aspect;
    if !rectangular || ba <= 2.0 {
        return slender;
    }
    let at = |i: usize| along(&C3_RADIUS, &C3[i], tau.clamp(0.0, 1.0));
    let chart = if ba <= 3.0 {
        mix(at(0), at(1), ba - 2.0)
    } else if ba <= 4.0 {
        mix(at(1), at(2), ba - 3.0)
    } else {
        mix(at(2), 1.0, 1.0 - 4.0 / ba)
    };
    mix(slender, chart, smooth(((ba - 2.0) / FADE).min(1.0)))
}

impl Interference {
    /// `None` where the report's charts do not cover the shape.
    pub fn new(r: f64, span: f64, root: f64, tip: f64, sweep: f64, aspect: f64, body_end: f64) -> Option<Self> {
        if r <= 1e-8 || span <= 1e-8 || root <= 1e-8 || aspect <= 1e-8 || !(0.0..=root).contains(&tip) || body_end + EDGE < root {
            return None;
        }
        let none = Pressure { lift: 0.0, moment: 0.0, beta_m: f64::NAN };
        let mut s = Interference { r, span, root, tip, sweep, aspect, body_end, limit: None, at_supersonic: none };
        let uncharted = tip / root < 0.5 - EDGE && s.swept() < 0.5 - EDGE;
        if s.tau() > MAX_RADIUS + EDGE || sweep < -EDGE || sweep + tip - root > EDGE || uncharted {
            return None;
        }
        let limit = (PLANAR / (1.0 + tip / root) - aspect * sweep / span) / aspect;
        s.limit = (limit > 1e-8).then(|| (limit, s.pressure(limit)));
        s.at_supersonic = s.pressure((SUPERSONIC * SUPERSONIC - 1.0).sqrt());
        Some(s)
    }

    fn tau(&self) -> f64 {
        self.r / (self.r + self.span)
    }

    /// 0 with a straight leading edge, 1 with a straight trailing edge.
    fn swept(&self) -> f64 {
        let most = self.root - self.tip;
        if most <= EDGE { 0.0 } else { (self.sweep / most).clamp(0.0, 1.0) }
    }

    /// `slope` is the lift slope of the isolated fins on their own area.
    pub fn carry(&self, mach: f64, slope: f64) -> Carry {
        if mach <= SUBSONIC {
            return self.subsonic(mach);
        }
        if mach >= SUPERSONIC {
            let beta = (mach * mach - 1.0).sqrt();
            return self.supersonic(beta, slope, || self.pressure(beta));
        }
        let beta = (SUPERSONIC * SUPERSONIC - 1.0).sqrt();
        let end = self.supersonic(beta, slope, || self.at_supersonic);
        blend(self.subsonic(SUBSONIC), end, (mach - SUBSONIC) / (SUPERSONIC - SUBSONIC))
    }

    /// Equation 21.
    fn slender(&self) -> Carry {
        let t = self.tau();
        Carry { factor: ((1.0 + t).powi(2) - fin_factor(t)).max(0.0), cp: self.sweep / 2.0 }
    }

    fn subsonic(&self, mach: f64) -> Carry {
        let ba = (1.0 - mach * mach).max(0.0).sqrt() * self.aspect;
        let w = self.chart(|edge, taper, i| along(&C16_AT, &C16[edge][taper], ba * C16_SCALE[edge][taper][i]), self.tau());
        let s = self.slender();
        Carry { cp: mix(s.cp, self.lifting_line(), w), ..s }
    }

    fn supersonic(&self, beta: f64, slope: f64, field: impl Fn() -> Pressure) -> Carry {
        let slender = self.slender();
        if slope <= 1e-8 {
            return slender;
        }
        let low = match &self.limit {
            None => self.planar(beta, slope, field()),
            Some((b, p)) => {
                let w = self.chart15((beta / b).clamp(0.0, 1.0), self.tau());
                Carry { cp: mix(slender.cp, self.planar(*b, slope, *p).cp, w), ..slender }
            }
        };
        let criterion = (1.0 + self.tip / self.root) * self.aspect * (beta + self.sweep / self.span);
        if criterion <= PLANAR {
            return low;
        }
        let planar = self.planar(beta, slope, field());
        if !planar.factor.is_finite() || !planar.cp.is_finite() || planar.factor < 0.0 {
            return low;
        }
        // The two solutions differ a little where they meet.
        blend(low, planar, smooth(((criterion - PLANAR) / FADE).min(1.0)))
    }

    fn planar(&self, beta: f64, slope: f64, p: Pressure) -> Carry {
        if p.lift <= 1e-8 {
            return Carry { factor: 0.0, cp: 0.0 };
        }
        let scale = p.lift / (PI * beta * self.span * (self.root + self.tip) * slope);
        let bm = p.beta_m;
        let edge = if bm.is_infinite() {
            8.0
        } else if bm > 1.0 {
            8.0 * bm / (bm * bm - 1.0).sqrt()
        } else {
            16.0 * bm.powf(1.5) / (bm + 1.0)
        };
        Carry { factor: edge * scale, cp: p.moment / p.lift }
    }

    /// Pressure that the fin's field leaves on the unrolled body (equations 23 to 25).
    fn pressure(&self, beta: f64) -> Pressure {
        let mut m = if self.sweep <= EDGE { f64::INFINITY } else { self.span / self.sweep };
        let mut beta_m = beta * m;
        if (beta_m - 1.0).abs() < 1e-10 {
            (beta_m, m) = (1.0, 1.0 / beta);
        }
        let half = (2.0 * self.r).min(self.body_end / beta) / 2.0;
        if half <= 5e-9 {
            return Pressure { lift: 0.0, moment: 0.0, beta_m };
        }
        let kernel = |eta: f64, xi: f64| {
            if beta_m.is_infinite() {
                (beta * eta / xi).clamp(-1.0, 1.0).acos()
            } else if beta_m > 1.0 {
                ((xi / beta + beta_m * eta) / (eta + m * xi)).clamp(-1.0, 1.0).acos()
            } else {
                ((xi / beta - eta) / (eta + m * xi)).max(0.0).sqrt()
            }
        };
        let (mut lift, mut moment) = (0.0, 0.0);
        for (n, w) in NODES.iter().zip(WEIGHTS) {
            let eta = half * (n + 1.0);
            let lower = beta * eta;
            let upper = (self.root + lower).min(self.body_end);
            if upper <= lower {
                continue;
            }
            let (scale, centre) = ((upper - lower) / 2.0, (upper + lower) / 2.0);
            for (k, v) in NODES.iter().zip(WEIGHTS) {
                let xi = centre + scale * k;
                let p = w * v * scale * half * kernel(eta, xi);
                lift += p;
                moment += p * xi;
            }
        }
        Pressure { lift, moment, beta_m }
    }

    /// Appendix D: each vortex pulls on the body from its own distance.
    fn lifting_line(&self) -> f64 {
        let (mut sum, mut total) = (0.0, 0.0);
        for (n, w) in NODES.iter().zip(WEIGHTS) {
            let y = self.span / 2.0 * (n + 1.0);
            let pull = w * (1.0 - (y / self.span).powi(2)).max(0.0).sqrt() / (self.r + y).powi(2);
            total += pull;
            sum += pull * y;
        }
        self.root / 4.0 + sum / total * (self.sweep + self.tip / 4.0 - self.root / 4.0) / self.span
    }

    fn chart15(&self, x: f64, tau: f64) -> f64 {
        let curve = |edge: usize, taper: usize, i: usize| {
            if edge == 0 && taper == 2 {
                along(&C15_RECT_AT, &C15_RECT[i], x)
            } else {
                along(&C15_AT, &C15, (x * C15_SCALE[edge][taper][i]).clamp(0.0, 1.0))
            }
        };
        self.chart(curve, tau)
    }

    /// Between the curves of a chart: radius, then taper, then sweep.
    fn chart(&self, curve: impl Fn(usize, usize, usize) -> f64, tau: f64) -> f64 {
        let place = |x: f64, last: usize| {
            let i = (x.floor() as usize).min(last - 1);
            (i, x - i as f64)
        };
        let (r, fr) = place(tau.clamp(0.0, MAX_RADIUS) / 0.2, 3);
        let (t, ft) = place(2.0 * self.tip / self.root, 2);
        let (e, fe) = place(2.0 * self.swept(), 2);
        let radius = |e, t| mix(curve(e, t, r), curve(e, t, r + 1), fr);
        let taper = |e| mix(radius(e, t), radius(e, t + 1), ft);
        mix(taper(e), taper(e + 1), fe)
    }
}

fn blend(a: Carry, b: Carry, f: f64) -> Carry {
    let factor = mix(a.factor, b.factor, f);
    let moment = mix(a.factor * a.cp, b.factor * b.cp, f);
    Carry { factor, cp: if factor > 1e-8 { moment / factor } else { 0.0 } }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR: f64 = f64::INFINITY;

    fn close(a: f64, b: f64, tolerance: f64) {
        assert!((a - b).abs() <= tolerance, "{a} is not {b} within {tolerance}");
    }

    fn fins(r: f64, span: f64, root: f64, tip: f64, sweep: f64, aspect: f64, end: f64) -> Interference {
        Interference::new(r, span, root, tip, sweep, aspect, end).unwrap()
    }

    // The expected values are those of OpenRocket's own tests, read from the report.
    #[test]
    fn factors_match_the_report() {
        close(fin_factor(0.2), 1.16, 0.005);
        close(cant_factor(0.2, 0.3, 1.0, false), 0.94, 0.005);
        close(cant_factor(0.2, 10f64.sqrt(), 1.0, true), 0.940, 0.006);
        close(cant_factor(0.2, 17f64.sqrt(), 1.0, true), 0.965, 0.006);
        close(cant_factor(0.2, 10f64.sqrt(), 1.0, false), cant_factor(0.2, 0.3, 1.0, false), 1e-12);
        close(simple_factor(0.25, 0.5), 1.5625, 1e-12);
        close(simple_factor(0.25, 2.0), 1.25, 1e-12);
    }

    #[test]
    fn subsonic_centres_match_chart_16() {
        close(fins(0.562, 2.25, 2.25, 0.0, 2.25, 7.0, FAR).carry(0.0, 2.4).cp / 2.25, 0.41, 0.015);
        close(fins(0.5625, 2.25, 2.25, 0.0, 2.25, 4.0, FAR).carry(0.0, 2.4).cp / 2.25, 0.41, 0.015);
        let root = 4.0 * 2.248;
        close(fins(0.562, 2.248, root, 0.0, root, 1.0, FAR).carry(0.0, 2.4).cp / root, 0.46, 0.01);
    }

    #[test]
    fn supersonic_loads_match_the_report() {
        // Chart 4(a), leading edge behind the Mach cone.
        let (beta, r, span) = (1.25f64.sqrt(), 0.6, 0.4);
        let root = 2.0 * beta * r / 1.5;
        let c = fins(r, span, root, 0.0, root, 4.0 * span / root, FAR).carry(1.5, 4.0 / beta);
        close(c.factor * 4.0 * (1.0 / r - 1.0), 1.52, 0.10);
        // Table II, combination 2a: measured 5.69.
        let (r, span) = (0.201, 0.799);
        let c = fins(r, span, span, 0.0, span, 4.0, FAR).carry(1.5, 4.0 / beta);
        close(0.44 + 4.0 * (fin_factor(r) + c.factor), 5.69, 0.569);
        // Chart 15(c).
        let f = fins(0.25, 1.0, 1.0, 1.0, 0.0, 2.0, FAR);
        for (x, tau, v) in [(0.25, 0.2, 0.359), (0.5, 0.4, 0.690), (0.75, 0.6, 0.775)] {
            close(f.chart15(x, tau), v, 0.006);
        }
        // A short body loses the rear of the load.
        let long = fins(0.25, 1.0, 1.0, 1.0, 0.0, 2.0, FAR).carry(2.5, 2.0);
        let short = fins(0.25, 1.0, 1.0, 1.0, 0.0, 2.0, 1.0).carry(2.5, 2.0);
        assert!(short.factor < long.factor && short.cp < long.cp);
    }

    #[test]
    fn loads_have_no_jumps() {
        let square = fins(0.25, 1.0, 4.0 / 3.0, 4.0 / 3.0, 0.0, 1.5, FAR);
        let delta = fins(0.25, 1.0, 2.0, 0.0, 2.0, 2.0, FAR);
        for (f, mach) in [(&square, 0.9), (&square, 1.5), (&square, 5.0 / 3.0), (&delta, 0.9), (&delta, 1.5), (&delta, 5f64.sqrt())] {
            let (a, b) = (f.carry(mach - 1e-8, 2.4), f.carry(mach + 1e-8, 2.4));
            close(a.factor, b.factor, 1e-5);
            close(a.cp, b.cp, 1e-5);
        }
    }

    #[test]
    fn shapes_outside_the_charts_are_refused() {
        assert!(Interference::new(0.2, 0.8, 1.0, 0.0, 0.0, 2.0, FAR).is_none());
        assert!(Interference::new(0.2, 0.8, 1.0, 0.5, 0.0, 2.0, FAR).is_some());
        assert!(Interference::new(0.2, 0.8, 1.0, 0.5, 0.8, 2.0, FAR).is_none());
        assert!(Interference::new(0.2, 0.8, 1.0, 0.5, 0.2, 2.0, 0.9).is_none());
    }
}
