//! Extended Barrowman aerodynamics: normal force, centre of pressure, drag, roll and damping.
//!
//! Geometry is reduced once in [`Aero::new`]; [`Aero::forces`] is then cheap enough
//! to call four times per integration step.
use crate::atmosphere::Air;
use crate::interference::{cant_factor, fin_factor, simple_factor, Interference};
use crate::layout::{Layout, Placed};
use crate::mass::skin;
use crate::math::{fit_poly, poly, Table};
use crate::model::*;
use std::f64::consts::PI;

const STALL: f64 = 20.0 * PI / 180.0;
/// The detailed interference model fades out between here and the stall.
const SMALL_ANGLE: f64 = 10.0 * PI / 180.0;
const SUBSONIC: f64 = 0.9;
const SUPERSONIC: f64 = 1.5;
const GAMMA: f64 = 1.4;
const BODY_LIFT: f64 = 1.1;
const STRIPS: usize = 48;

#[derive(Clone, Copy, Debug)]
pub struct Flow {
    pub air: Air,
    pub speed: f64,
    pub aoa: f64,
    /// Direction the crosswind hits the body from, radians.
    pub theta: f64,
    pub roll_rate: f64,
    pub pitch_rate: f64,
    pub yaw_rate: f64,
}

impl Flow {
    pub fn steady(air: Air, mach: f64, aoa: f64) -> Flow {
        Flow { speed: mach * air.sound_speed(), air, aoa, theta: 0.0, roll_rate: 0.0, pitch_rate: 0.0, yaw_rate: 0.0 }
    }
    pub fn mach(&self) -> f64 {
        self.speed / self.air.sound_speed()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Forces {
    pub cn: f64,
    /// Pitch moment about the nose tip.
    pub cm: f64,
    /// Normal-force slope and centre of pressure from the nose tip.
    pub cna: f64,
    pub cp: f64,
    pub cd: f64,
    pub cd_axial: f64,
    pub cd_friction: f64,
    pub cd_pressure: f64,
    pub cd_base: f64,
    pub croll: f64,
    /// Coefficient of pitch damping; multiply by (rate / speed)².
    pub damping: f64,
}

#[derive(Clone, Debug)]
struct BodyPart {
    x: f64,
    length: f64,
    /// Slope and CP of the potential-flow lift, per unit reference area.
    cna: f64,
    cp: f64,
    planform: f64,
    planform_x: f64,
    wet: f64,
    roughness: f64,
    wave: Option<Table>,
    frontal: f64,
    /// 0..1 share of base drag acting on a boattail.
    boattail: f64,
    /// Forward-facing step and rearward step areas at the joints.
    step: f64,
    base: f64,
    last: bool,
    cd: Option<f64>,
}

#[derive(Clone, Debug)]
struct FinPart {
    x: f64,
    count: u32,
    angles: Vec<f64>,
    area: f64,
    span: f64,
    thickness: f64,
    section: FinSection,
    cant: f64,
    roughness: f64,
    body_r: f64,
    aspect: f64,
    cos_mid: f64,
    cos_lead: f64,
    mac: f64,
    mac_x: f64,
    mac_y: f64,
    chords: [f64; STRIPS],
    roll_sum: f64,
    crowding: f64,
    /// `None` for shapes that only the simple factor covers.
    interference: Option<Interference>,
    rectangular: bool,
    cd: Option<f64>,
}

#[derive(Clone, Debug)]
enum Small {
    Lug { r: f64, inner: f64, length: f64, roughness: f64, n: f64, cd: Option<f64> },
    Button { height: f64, area: f64, xs: Vec<f64>, cd: Option<f64> },
}

#[derive(Clone, Debug)]
pub struct Aero {
    pub ref_area: f64,
    pub ref_len: f64,
    pub length: f64,
    perfect: bool,
    bodies: Vec<BodyPart>,
    fins: Vec<FinPart>,
    small: Vec<Small>,
    friction_correction: f64,
    /// CD that replaces whole assemblies.
    fixed_cd: f64,
    slope: [Table; 3],
    axial: [Vec<f64>; 2],
}

pub fn stagnation_cd(m: f64) -> f64 {
    let m2 = m * m;
    0.85 * if m <= 1.0 {
        1.0 + m2 / 4.0 + m2 * m2 / 40.0
    } else {
        1.84 - 0.76 / m2 + 0.166 / (m2 * m2) + 0.035 / (m2 * m2 * m2)
    }
}

pub fn base_cd(m: f64) -> f64 {
    if m <= 1.0 { 0.12 + 0.13 * m * m } else { 0.25 / m }
}

/// Conical/ogive nose wave drag; `param` 0 is a cone, 1 a tangent ogive.
fn cone_wave(param: f64, sin_phi: f64) -> Table {
    let at13 = 2.1 * sin_phi * sin_phi + 0.6019 * sin_phi;
    let c = fit_poly(&[
        (1.0, 0, sin_phi),
        (1.3, 0, at13),
        (1.0, 1, 4.0 / (GAMMA + 1.0) * (1.0 - 0.5 * sin_phi)),
        (1.3, 1, -1.1341 * sin_phi),
    ]);
    let k = 0.72 * (param - 0.5).powi(2) + 0.82;
    let mut t = Table::default();
    for i in 0..150 {
        let m = 1.0 + 0.02 * i as f64;
        let v = if m < 1.3001 { poly(&c, m) } else { 2.1 * sin_phi * sin_phi + 0.5 * sin_phi / (m * m - 1.0).sqrt() };
        t.0.push((m, k * v));
    }
    t
}

/// Wave drag against Mach of fineness-3 noses, from the wind-tunnel data OpenRocket cites.
mod measured {
    pub const ELLIPSOID: &[(f64, f64)] =
        &[(1.2, 0.110), (1.25, 0.128), (1.3, 0.140), (1.4, 0.148), (1.6, 0.152), (2.0, 0.159), (2.4, 0.162)];
    pub const POWER_14: &[(f64, f64)] = &[
        (1.2, 0.140), (1.3, 0.156), (1.4, 0.169), (1.6, 0.192), (1.8, 0.206), (2.2, 0.227), (2.6, 0.241), (3.0, 0.249), (3.6, 0.252),
    ];
    pub const POWER_12: &[(f64, f64)] = &[
        (0.925, 0.0), (0.95, 0.014), (1.0, 0.050), (1.05, 0.060), (1.1, 0.059), (1.2, 0.081), (1.3, 0.084), (1.7, 0.085), (2.0, 0.078),
    ];
    pub const POWER_34: &[(f64, f64)] = &[
        (0.8, 0.0), (0.9, 0.015), (1.0, 0.078), (1.06, 0.121), (1.2, 0.110), (1.4, 0.098), (1.6, 0.090), (2.0, 0.084), (2.8, 0.078), (3.4, 0.074),
    ];
    pub const KARMAN: &[(f64, f64)] = &[
        (0.9, 0.0), (0.95, 0.010), (1.0, 0.027), (1.05, 0.055), (1.1, 0.070), (1.2, 0.081), (1.4, 0.095), (1.6, 0.097), (2.0, 0.091), (3.0, 0.083),
    ];
    pub const LV_HAACK: &[(f64, f64)] = &[
        (0.9, 0.0), (0.95, 0.010), (1.0, 0.024), (1.05, 0.066), (1.1, 0.084), (1.2, 0.100), (1.4, 0.114), (1.6, 0.117), (2.0, 0.113),
    ];
    pub const PARABOLA: &[(f64, f64)] =
        &[(0.95, 0.0), (0.975, 0.016), (1.0, 0.041), (1.05, 0.092), (1.1, 0.109), (1.2, 0.119), (1.4, 0.113), (1.7, 0.108)];
    pub const PARABOLA_12: &[(f64, f64)] = &[
        (0.8, 0.0), (0.9, 0.016), (0.95, 0.042), (1.0, 0.100), (1.05, 0.126), (1.1, 0.125), (1.3, 0.100), (1.5, 0.090), (1.8, 0.088),
    ];
    pub const PARABOLA_34: &[(f64, f64)] =
        &[(0.9, 0.0), (0.95, 0.023), (1.0, 0.073), (1.05, 0.098), (1.1, 0.107), (1.2, 0.106), (1.4, 0.089), (1.7, 0.082)];
}

fn nose_wave(shape: NoseShape, param: f64, fineness: f64, sin_phi: f64) -> Table {
    use measured::*;
    let slim = 1.0 / (1.0 + 4.0 * fineness * fineness).sqrt();
    let cone = || cone_wave(0.0, slim);
    let blunt = || Table((0..60).map(|i| (0.05 * i as f64, stagnation_cd(0.05 * i as f64))).collect());
    let t = Table::new;
    let (a, b, f) = match shape {
        NoseShape::Conical => return extend_subsonic(cone_wave(0.0, sin_phi), sin_phi),
        NoseShape::Ogive => return extend_subsonic(cone_wave(param, slim), sin_phi),
        NoseShape::Ellipsoid => (t(ELLIPSOID), t(ELLIPSOID), 0.0),
        NoseShape::Power if param <= 0.25 => (blunt(), t(POWER_14), param * 4.0),
        NoseShape::Power if param <= 0.5 => (t(POWER_14), t(POWER_12), param * 4.0 - 1.0),
        NoseShape::Power if param <= 0.75 => (t(POWER_12), t(POWER_34), param * 4.0 - 2.0),
        NoseShape::Power => (t(POWER_34), cone(), param * 4.0 - 3.0),
        NoseShape::Parabolic if param <= 0.5 => (cone(), t(PARABOLA_12), param * 2.0),
        NoseShape::Parabolic if param <= 0.75 => (t(PARABOLA_12), t(PARABOLA_34), param * 4.0 - 2.0),
        NoseShape::Parabolic => (t(PARABOLA_34), t(PARABOLA), param * 4.0 - 3.0),
        NoseShape::Haack => (t(KARMAN), t(LV_HAACK), (param * 3.0).min(1.0)),
    };
    // Blend the two families, then scale from fineness 3 to the actual fineness.
    let exponent = (fineness + 1.0).ln() / 4f64.ln();
    let mut out = Table::default();
    for (m, _) in a.0.iter().chain(&b.0) {
        let v = f * b.at(*m) + (1.0 - f) * a.at(*m);
        let s = stagnation_cd(*m);
        out.0.push((*m, s * (v / s).max(0.0).powf(exponent)));
    }
    out.sort();
    extend_subsonic(out, sin_phi)
}

/// Continue the curve below its first Mach number towards the joint-angle drag at rest.
fn extend_subsonic(mut t: Table, sin_phi: f64) -> Table {
    let (m0, v0) = t.0[0];
    let rest = 0.8 * sin_phi * sin_phi;
    let slope = (t.at(m0 + 0.01) - v0) / 0.01;
    if v0 < 0.001 || rest >= v0 - 0.01 || slope <= 0.01 {
        return t;
    }
    let b = m0 * slope / (v0 - rest);
    let a = (v0 - rest) / m0.powf(b);
    let mut m = 0.0;
    while m < m0 {
        t.0.push((m, a * m.powf(b) + rest));
        m += 0.05;
    }
    t.sort();
    t
}

fn supersonic_cp(ar_beta: f64) -> f64 {
    // Below this the published formula would move the CP ahead of the quarter chord.
    const LOW: f64 = 0.84;
    let source = |x: f64| (x - 0.67) / (2.0 * x - 1.0);
    if ar_beta <= LOW {
        0.25
    } else if ar_beta >= 1.0 {
        source(ar_beta)
    } else {
        let w = 1.0 - LOW;
        let t = (ar_beta - LOW) / w;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * 0.25 + (3.0 * t2 - 2.0 * t3) * source(1.0) + (t3 - t2) * w * 0.34
    }
}

/// CP as a fraction of the mean aerodynamic chord.
fn fin_cp(mach: f64, aspect: f64) -> f64 {
    if mach <= 0.5 {
        return 0.25;
    }
    if mach >= 2.0 {
        return supersonic_cp(aspect * (mach * mach - 1.0).sqrt());
    }
    let end = supersonic_cp(aspect * 3f64.sqrt());
    let step = 1e-4;
    let slope = (supersonic_cp(aspect * (2.0001f64 * 2.0001 - 1.0).sqrt()) - end) / step;
    let c = fit_poly(&[(0.5, 0, 0.25), (0.5, 1, 0.0), (2.0, 0, end), (2.0, 1, slope), (2.0, 2, 0.0), (2.0, 3, 0.0)]);
    poly(&c, mach).clamp(0.25, end.max(0.25))
}

impl FinPart {
    fn new(p: &Placed, f: &Fins, crowd: u32, body_end: Option<f64>) -> Option<FinPart> {
        let pts = f.planform.points();
        let (area, _, _) = f.planform.area_centroid();
        let span = f.planform.span();
        if area < 1e-9 || span < 1e-6 {
            return None;
        }
        let (mut lead, mut trail) = ([f64::INFINITY; STRIPS], [f64::NEG_INFINITY; STRIPS]);
        let mut chords = [0.0; STRIPS];
        let dy = span / STRIPS as f64;
        for i in 0..STRIPS {
            let y = (i as f64 + 0.5) * dy;
            let mut cuts: Vec<f64> = pts
                .windows(2)
                .filter(|w| (w[0][1] > y) != (w[1][1] > y))
                .map(|w| w[0][0] + (y - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]))
                .collect();
            cuts.sort_by(f64::total_cmp);
            if let (Some(a), Some(b)) = (cuts.first(), cuts.last()) {
                lead[i] = *a;
                trail[i] = *b;
                chords[i] = cuts.chunks(2).map(|c| c.last().unwrap() - c[0]).sum();
            }
        }
        let (mut mac, mut mac_x, mut mac_y, mut sum, mut roll_sum) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut cos_mid, mut cos_lead) = (0.0, 0.0);
        for i in 0..STRIPS {
            if !lead[i].is_finite() {
                continue;
            }
            let (y, l) = ((i as f64 + 0.5) * dy, trail[i] - lead[i]);
            mac += l * l;
            mac_x += lead[i] * l;
            mac_y += y * l;
            sum += l;
            roll_sum += chords[i] * (p.body_radius + y).powi(2) * dy;
            if i > 0 && lead[i - 1].is_finite() {
                let mid = (lead[i] + trail[i] - lead[i - 1] - trail[i - 1]) / 2.0;
                cos_mid += dy / mid.hypot(dy);
                cos_lead += dy / (lead[i] - lead[i - 1]).hypot(dy);
            }
        }
        let mac_x = mac_x / sum;
        let crowding = match crowd {
            0..=4 => 1.0,
            5 => 0.948,
            6 => 0.913,
            7 => 0.854,
            8 => 0.81,
            _ => 0.75,
        };
        Some(FinPart {
            x: p.x,
            count: f.count,
            angles: (0..f.count).map(|i| f.rotation + 2.0 * PI * i as f64 / f.count as f64).collect(),
            area,
            span,
            thickness: f.thickness,
            section: f.section,
            cant: f.cant,
            roughness: p.part.roughness,
            body_r: p.body_radius,
            aspect: 2.0 * span * span / area,
            cos_mid: cos_mid / (STRIPS - 1) as f64,
            cos_lead: cos_lead / (STRIPS - 1) as f64,
            mac: mac / sum,
            mac_x,
            mac_y: mac_y / sum,
            chords,
            roll_sum,
            crowding,
            interference: match (&f.planform, body_end) {
                (Planform::Trapezoid { root, tip, sweep, .. }, Some(end)) => {
                    Interference::new(p.body_radius, span, *root, *tip, *sweep, 2.0 * span * span / area, end)
                }
                _ => None,
            },
            rectangular: matches!(&f.planform, Planform::Trapezoid { root, tip, .. } if (root - tip).abs() < 1e-8),
            cd: p.part.cd_override.value,
        })
    }

    /// Normal-force slope of one fin facing the flow, times reference area.
    fn slope_area(&self, mach: f64, aoa: f64, k: &[Table; 3]) -> f64 {
        let a = aoa.min(PI - aoa).clamp(0.0, STALL);
        let s2 = self.span * self.span;
        let q = s2 / (self.area * self.cos_mid.max(1e-6));
        let sub = |m: f64| 2.0 * PI * s2 / (1.0 + (1.0 + (1.0 - m * m) * q * q).sqrt());
        let sup = |m: f64| self.area * (k[0].at(m) + k[1].at(m) * a + k[2].at(m) * a * a);
        if mach <= SUBSONIC {
            return sub(mach);
        }
        if mach >= SUPERSONIC {
            return sup(mach);
        }
        let root = (1.0 + (1.0 - SUBSONIC * SUBSONIC) * q * q).sqrt();
        let d_sub = 2.0 * PI * s2 * SUBSONIC * q * q / (root * (1.0 + root).powi(2));
        let d_sup = -2.0 * self.area * SUPERSONIC / (SUPERSONIC * SUPERSONIC - 1.0).powf(1.5);
        let c = fit_poly(&[
            (SUBSONIC, 0, sub(SUBSONIC)),
            (SUPERSONIC, 0, sup(SUPERSONIC)),
            (SUBSONIC, 1, d_sub),
            (SUPERSONIC, 1, d_sup),
            (SUBSONIC, 2, 0.0),
        ]);
        poly(&c, mach)
    }

    /// Roll damping moment per dynamic pressure (area × length units).
    fn roll_damping(&self, mach: f64, speed: f64, rate: f64, k: &[Table; 3]) -> f64 {
        if rate.abs() < 0.1 || speed < 1e-6 {
            return 0.0;
        }
        let dy = self.span / STRIPS as f64;
        let beta = (mach * mach - 1.0).abs().sqrt().max(0.25);
        let tip = rate.abs() * (self.body_r + self.span) / speed;
        let strips = |f: &dyn Fn(f64) -> f64| -> f64 {
            (0..STRIPS)
                .map(|i| {
                    let r = self.body_r + (i as f64 + 0.5) * dy;
                    self.chords[i] * r * f(rate.abs() * r / speed) * dy
                })
                .sum::<f64>()
                * rate.signum()
        };
        let limit = 15f64.to_radians();
        if tip > limit {
            return strips(&|a| a.min(limit)) * 2.0 * PI / beta;
        }
        let sub = |m: f64| 2.0 * PI * rate * self.roll_sum / (speed * (1.0 - m * m).abs().sqrt().max(0.25));
        let sup = |m: f64| strips(&|a| k[0].at(m) * a + k[1].at(m) * a * a + k[2].at(m) * a * a * a);
        if mach <= SUBSONIC {
            sub(mach)
        } else if mach >= SUPERSONIC {
            sup(mach)
        } else {
            let f = (mach - SUBSONIC) / (SUPERSONIC - SUBSONIC);
            sub(SUBSONIC) * (1.0 - f) + sup(SUPERSONIC) * f
        }
    }
}

/// Length of the cylinder from the front of a fin root: its tube and flush tubes after it.
fn cylinder_behind(l: &Layout, fin: &Placed) -> Option<f64> {
    let tube = &l.parts[fin.parent?];
    let is_tube = |p: &Placed| matches!(p.part.kind, Kind::BodyTube { .. });
    if !is_tube(tube) || fin.x < tube.x - 1e-8 {
        return None;
    }
    let next = l.parts.iter().filter(|p| p.parent.is_none() && p.stage == tube.stage && p.x >= tube.end() - 1e-8);
    let end = next
        .filter(|p| !std::ptr::eq(*p, tube))
        .take_while(|p| is_tube(p) && (p.fore - tube.aft).abs() < 1e-8)
        .last()
        .map_or(tube.end(), |p| p.end());
    Some(end - fin.x)
}

impl Aero {
    pub fn new(l: &Layout, active: &[bool]) -> Aero {
        let ref_len = l.reference_diameter(active);
        let ref_area = PI * ref_len * ref_len / 4.0;
        let frame: Vec<&Placed> = l.airframe(active).collect();
        // A stage-level override replaces the drag of everything in that stage.
        let stage_cd = |s: usize| {
            let o = &l.rocket.stages[s].cd_override;
            o.value.filter(|_| o.with_children)
        };
        let mut fixed_cd: f64 = (0..active.len()).filter(|s| active[*s]).filter_map(stage_cd).sum();
        let parent_covers = |p: &Placed| {
            stage_cd(p.stage).is_some()
                || p.parent.is_some_and(|i| {
                    let o = &l.parts[i].part.cd_override;
                    o.value.is_some() && o.with_children
                })
        };

        let mut bodies = Vec::new();
        for (i, p) in frame.iter().enumerate() {
            let s = skin(p);
            let (a0, a1) = (PI * p.fore * p.fore, PI * p.aft * p.aft);
            let tapered = (p.fore - p.aft).abs() > 1e-6;
            let fineness = p.length / (2.0 * (p.aft - p.fore).abs()).max(1e-9);
            let wave = match &p.part.kind {
                Kind::Transition(t) if p.aft > p.fore => {
                    let r = p.radius_at(0.99 * p.length);
                    let sin_phi = if t.shape == NoseShape::Ogive && t.param == 1.0 {
                        0.0
                    } else {
                        (p.aft - r) / (p.aft - r).hypot(0.01 * p.length)
                    };
                    Some(if p.length < 0.001 {
                        Table((0..60).map(|i| (0.1 * i as f64, stagnation_cd(0.1 * i as f64))).collect())
                    } else {
                        nose_wave(t.shape, t.param, fineness, sin_phi)
                    })
                }
                _ => None,
            };
            let prev = i.checked_sub(1).map_or(0.0, |j| frame[j].aft);
            let next = frame.get(i + 1).map_or(0.0, |n| n.fore);
            let cd = p.part.cd_override.value;
            bodies.push(BodyPart {
                x: p.x,
                length: p.length,
                cna: 2.0 * (a1 - a0),
                cp: if tapered { (p.length * a1 - s.volume) / (a1 - a0) } else { 0.0 },
                planform: s.planform,
                planform_x: s.planform_center,
                wet: s.wet_area,
                roughness: p.part.roughness,
                wave,
                frontal: (a0 - a1).abs(),
                boattail: if p.aft >= p.fore || fineness >= 3.0 {
                    0.0
                } else if fineness <= 1.0 {
                    1.0
                } else {
                    (3.0 - fineness) / 2.0
                },
                step: PI * (p.fore * p.fore - prev * prev).max(0.0),
                base: PI * (p.aft * p.aft - next * next).max(0.0),
                last: i + 1 == frame.len(),
                cd: if stage_cd(p.stage).is_some() { Some(0.0) } else { cd },
            });
        }

        let (mut fins, mut small) = (Vec::new(), Vec::new());
        for p in l.parts.iter().filter(|p| active[p.stage]) {
            let covered = if parent_covers(p) { Some(0.0) } else { p.part.cd_override.value };
            match &p.part.kind {
                Kind::Fins(f) => {
                    let crowd = l
                        .parts
                        .iter()
                        .filter(|q| q.parent == p.parent && q.x < p.end() - 0.005 && q.end() > p.x + 0.005)
                        .filter_map(|q| if let Kind::Fins(g) = &q.part.kind { Some(g.count) } else { None })
                        .sum::<u32>()
                        .max(f.count);
                    if let Some(mut part) = FinPart::new(p, f, crowd, cylinder_behind(l, p)) {
                        part.cd = covered;
                        fins.push(part);
                    }
                }
                Kind::LaunchLug { count, .. } => small.push(Small::Lug {
                    r: p.fore,
                    inner: p.inner,
                    length: p.length,
                    roughness: p.part.roughness,
                    n: *count as f64,
                    cd: covered,
                }),
                Kind::RailButton { outer, inner, height, base, flange, count, spacing } => small.push(Small::Button {
                    height: *height,
                    area: outer * height - (outer - inner) * (height - base - flange).max(0.0),
                    xs: (0..*count).map(|i| p.x + i as f64 * spacing).collect(),
                    cd: covered,
                }),
                _ if covered.is_none() => {}
                _ => {}
            }
        }
        for s in &small {
            if let Small::Lug { cd: Some(c), .. } | Small::Button { cd: Some(c), .. } = s {
                fixed_cd += c;
            }
        }
        fixed_cd += bodies.iter().filter_map(|b| b.cd).sum::<f64>() + fins.iter().filter_map(|f| f.cd).sum::<f64>();

        let length = l.length(active);
        let max_d = frame.iter().map(|p| 2.0 * p.fore.max(p.aft)).fold(1e-6, f64::max);
        let machs: Vec<f64> = (0..35).map(|i| SUPERSONIC + 0.1 * i as f64).collect();
        let table = |f: &dyn Fn(f64, f64) -> f64| Table(machs.iter().map(|&m| (m, f(m, (m * m - 1.0).sqrt()))).collect());
        let g = GAMMA;
        Aero {
            ref_area,
            ref_len,
            length,
            perfect: l.rocket.perfect_finish,
            bodies,
            fins,
            small,
            friction_correction: 1.0 + max_d / (2.0 * (length + 1e-4)),
            fixed_cd,
            slope: [
                table(&|_, b| 2.0 / b),
                table(&|m, b| ((g + 1.0) * m.powi(4) - 4.0 * b * b) / (4.0 * b.powi(4))),
                table(&|m, b| {
                    ((g + 1.0) * m.powi(8)
                        + (2.0 * g * g - 7.0 * g - 5.0) * m.powi(6)
                        + 10.0 * (g + 1.0) * m.powi(4)
                        + 8.0)
                        / (6.0 * b.powi(7))
                }),
            ],
            axial: {
                let (a, b) = (17f64.to_radians(), PI / 2.0);
                [
                    fit_poly(&[(0.0, 0, 1.0), (a, 0, 1.3), (0.0, 1, 0.0), (a, 1, 0.0)]),
                    fit_poly(&[(a, 0, 1.3), (b, 0, 0.0), (a, 1, 0.0), (b, 1, 0.0), (b, 2, 0.0)]),
                ]
            },
        }
    }

    /// `thrusting_exit` is the nozzle exit area filling the base while motors burn.
    pub fn forces(&self, f: &Flow, cg: f64, thrusting_exit: f64) -> Forces {
        let mut out = Forces::default();
        let mach = f.mach();
        let (sin, sinc) = (f.aoa.sin(), if f.aoa < 1e-6 { 1.0 } else { f.aoa.sin() / f.aoa });
        let mut moment = 0.0;

        // Near zero airspeed a tumbling body would otherwise see huge lift.
        let slow = if mach < 0.05 && f.aoa > PI / 4.0 { (mach / 0.05).powi(2) } else { 1.0 };
        for b in &self.bodies {
            let linear = b.cna * sinc / self.ref_area;
            let cross = slow * BODY_LIFT * b.planform / self.ref_area * sin * sinc;
            out.cna += linear + cross;
            moment += linear * (b.x + b.cp) + cross * (b.x + b.planform_x);
        }
        out.cn = out.cna * f.aoa;

        for s in &self.fins {
            let one = s.slope_area(mach, f.aoa, &self.slope) / self.ref_area;
            let facing: f64 = s.angles.iter().map(|a| (f.theta - a).sin().powi(2)).sum();
            let tau = s.body_r / (s.span + s.body_r);
            let slope = one * facing * s.crowding;
            let cp = s.mac_x + fin_cp(mach, s.aspect) * s.mac;
            let simple = simple_factor(tau, mach);
            let (mut lift, mut turn) = (simple, simple * cp);
            if let Some(i) = s.interference.as_ref().filter(|_| f.aoa < STALL) {
                let t = ((f.aoa - SMALL_ANGLE) / (STALL - SMALL_ANGLE)).max(0.0);
                let w = 1.0 - t * t * (3.0 - 2.0 * t);
                let (fin, body) = (fin_factor(tau), i.carry(mach, one * self.ref_area / s.area));
                lift += w * (fin + body.factor - simple);
                turn += w * (fin * cp + body.factor * body.cp - simple * cp);
            }
            let cna = slope * lift;
            out.cna += cna;
            moment += slope * (lift * s.x + turn);
            out.cn += cna * f.aoa.min(STALL);

            let stall = (1.0 - (f.aoa - STALL) / (STALL / 2.0)).clamp(0.0, 1.0);
            let drive = (s.mac_y + s.body_r) * one * cant_factor(tau, mach, s.aspect, s.rectangular) * s.cant / self.ref_len * stall;
            let damp = s.roll_damping(mach, f.speed, f.roll_rate, &self.slope) / (self.ref_area * self.ref_len);
            out.croll += s.count as f64 * (drive - damp);
        }
        out.cp = if out.cna.abs() > 1e-9 { moment / out.cna } else { 0.0 };
        out.cm = out.cn * out.cp / self.ref_len;
        out.damping = self.damping(cg);
        self.drag(f, mach, thrusting_exit, &mut out);
        out
    }

    fn damping(&self, cg: f64) -> f64 {
        let scale = self.ref_area * self.ref_len;
        let (mut planform, mut len) = (0.0, 0.0);
        let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in &self.bodies {
            planform += p.planform;
            len += p.length;
            a = a.min(p.x);
            b = b.max(p.x + p.length);
        }
        let mut k = 0.0;
        if len > 0.0 {
            k += 0.275 * planform / len * ((cg - a).powi(4) + (b - cg).powi(4)) / scale;
        }
        for s in &self.fins {
            k += 0.6 * s.count.min(4) as f64 * s.area * (s.x + s.mac_x + 0.5 * s.mac - cg).abs().powi(3) / scale;
        }
        k
    }

    fn friction(&self, mach: f64, re: f64, roughness: f64) -> f64 {
        let m2 = mach * mach;
        let turbulent = |re: f64| 1.0 / (1.5 * re.ln() - 5.6).powi(2);
        let blend = |sub: f64, sup: f64| {
            let t = ((mach - 0.9) / 0.2).clamp(0.0, 1.0);
            sub * (1.0 - t) + sup * t
        };
        let rough = 0.032 * (roughness / self.length.max(1e-6)).powf(0.2)
            * if mach < 0.9 {
                1.0 - 0.1 * m2
            } else if mach > 1.1 {
                1.0 / (1.0 + 0.18 * m2)
            } else {
                blend(1.0 - 0.1 * 0.81, 1.0 / (1.0 + 0.18 * 1.21))
            };
        if self.perfect {
            let cf = if re < 1e4 {
                0.0133
            } else if re < 5.39e5 {
                1.328 / re.sqrt()
            } else {
                turbulent(re) - 1700.0 / re
            };
            let ramp = ((re - 1e6) / 2e6).clamp(0.0, 1.0);
            let cf = cf * blend(1.0 - 0.1 * m2 * ramp, 1.0 + ((1.0 + 0.045 * m2).powf(-0.25) - 1.0) * ramp);
            if re > 1e6 { cf.max(rough) } else { cf }
        } else {
            let cf = if re < 1e4 { 0.0148 } else { turbulent(re) };
            (cf * blend(1.0 - 0.1 * m2, (1.0 + 0.15 * m2).powf(-0.58))).max(rough)
        }
    }

    fn drag(&self, f: &Flow, mach: f64, exit: f64, out: &mut Forces) {
        let nu = f.air.kinematic_viscosity();
        let re = f.speed * self.length / nu;
        let (stag, base) = (stagnation_cd(mach), base_cd(mach));
        let (mut friction, mut pressure, mut rear) = (0.0, 0.0, 0.0);
        for b in self.bodies.iter().filter(|b| b.cd.is_none()) {
            friction += self.friction_correction * self.friction(mach, re, b.roughness) * b.wet;
            pressure += b.wave.as_ref().map_or(0.0, |w| w.at(mach) * b.frontal) + base * b.boattail * b.frontal;
            pressure += stag * b.step;
            rear += base * if b.last { (b.base - exit).max(0.0) } else { b.base };
        }
        for s in self.fins.iter().filter(|s| s.cd.is_none()) {
            let n = s.count as f64;
            friction += n * self.friction(mach, re, s.roughness) * (1.0 + 2.0 * s.thickness / s.mac) * 2.0 * s.area;
            let edge = n * s.span * s.thickness;
            let lead = match s.section {
                FinSection::Square => stag,
                _ if mach < 0.9 => (1.0 - mach * mach).powf(-0.417) - 1.0,
                _ if mach < 1.0 => 1.0 - 1.785 * (mach - 0.9),
                _ => 1.214 - 0.502 / mach.powi(2) + 0.1095 / mach.powi(4),
            };
            pressure += edge * lead * s.cos_lead.powi(2);
            rear += edge * base * match s.section {
                FinSection::Square => 1.0,
                FinSection::Rounded => 0.5,
                FinSection::Airfoil => 0.0,
            };
        }
        for s in &self.small {
            match s {
                Small::Lug { r, inner, length, roughness, n, cd: None } if f.speed > 1e-6 => {
                    let d = 2.0 * inner;
                    let hole = PI * inner * inner;
                    let pipe = if d > 1e-6 {
                        let arg = (roughness / (3.7 * d) + 5.74 / (f.speed * d / nu).powf(0.9)).min(0.5);
                        0.25 / arg.log10().powi(2) * length / d
                    } else {
                        0.0
                    };
                    pressure += n * (pipe * hole + 0.7 * (stag + base) * (PI * r * r - hole));
                }
                Small::Button { height, area, xs, cd: None } if mach > 1e-6 => {
                    const CD: [(f64, f64); 12] = [
                        (0.0, 1.2), (0.2, 1.22), (0.3, 1.25), (0.4, 1.3), (0.5, 1.4), (0.6, 1.5), (0.7, 1.6),
                        (1.0, 2.1), (1.6, 1.5), (2.0, 1.45), (2.8, 1.33), (100.0, 1.33),
                    ];
                    let table = Table(CD.to_vec());
                    for x in xs {
                        // Part of the button sits inside the boundary layer.
                        let layer = if *x > 0.0 { 0.37 * x / (f.speed * x / nu).powf(0.2) } else { 0.0 };
                        let local = if *height > layer { 1.0 - 0.5 * layer / height } else { height / (2.0 * layer) };
                        pressure += table.at(mach * local) * local * local * stag * area;
                    }
                }
                _ => {}
            }
        }
        out.cd_friction = friction / self.ref_area;
        out.cd_pressure = pressure / self.ref_area;
        out.cd_base = rear / self.ref_area;
        out.cd = out.cd_friction + out.cd_pressure + out.cd_base + self.fixed_cd;
        let a = f.aoa.clamp(0.0, PI);
        let folded = if a > PI / 2.0 { PI - a } else { a };
        let k = poly(&self.axial[(folded >= 17f64.to_radians()) as usize], folded);
        out.cd_axial = if a < PI / 2.0 { k * out.cd } else { -k * out.cd };
    }

    /// Drag area of the airframe while tumbling without recovery gear.
    pub fn tumble_area(&self) -> f64 {
        const EFFECTIVE: [f64; 8] = [0.0, 0.5, 1.0, 1.41, 1.81, 1.73, 1.90, 1.85];
        1.42 * self.fins.iter().map(|s| s.area * EFFECTIVE[(s.count as usize).min(7)]).sum::<f64>()
            + 0.56 * self.bodies.iter().map(|b| b.planform).sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::Atmosphere;

    #[test]
    fn example_is_stable_and_drag_is_sane() {
        let r = Rocket::example();
        let l = Layout::new(&r);
        let a = Aero::new(&l, &[true]);
        let air = Atmosphere::new(0.0, 288.15, 101_325.0).at(0.0);
        let f = a.forces(&Flow::steady(air, 0.3, 0.0), 0.8, 0.0);
        assert!(f.cp > 0.9 && f.cp < 1.35, "cp {}", f.cp);
        assert!(f.cd > 0.3 && f.cd < 1.0, "cd {}", f.cd);
        for i in 0..400 {
            let f = a.forces(&Flow::steady(air, 0.01 * i as f64, 0.05), 0.8, 0.0);
            assert!(f.cd.is_finite() && f.cna > 0.0 && f.cp.is_finite(), "mach {}", 0.01 * i as f64);
        }
    }
}
