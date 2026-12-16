//! Resolves automatic sizes and turns the component tree into absolute positions.
use crate::model::*;

#[derive(Clone, Debug)]
pub struct Placed<'a> {
    pub part: &'a Component,
    pub stage: usize,
    /// Index of the containing part in [`Layout::parts`].
    pub parent: Option<usize>,
    /// Front end, from the nose tip.
    pub x: f64,
    pub length: f64,
    pub fore: f64,
    pub aft: f64,
    /// Inner radius of hollow round parts.
    pub inner: f64,
    /// Lateral centres of every copy, including copies made by clustered parents.
    pub copies: Vec<[f64; 2]>,
    /// Outer radius of the airframe at the front of this part.
    pub body_radius: f64,
    /// Virtual length cut off the tip of a clipped transition.
    clip: f64,
}

#[derive(Clone, Debug)]
pub struct Layout<'a> {
    pub rocket: &'a Rocket,
    pub parts: Vec<Placed<'a>>,
}

fn clip_length(t: &Transition, l: f64, r1: f64, r2: f64) -> f64 {
    let (lo, hi) = (r1.min(r2), r1.max(r2));
    if !t.clipped || lo <= 0.0 || l <= 0.0 || t.shape == NoseShape::Conical || t.shape == NoseShape::Parabolic {
        return -1.0;
    }
    let f = |c: f64| t.shape.radius(c, hi, c + l, t.param) - lo;
    let (mut a, mut b) = (0.0, l);
    for _ in 0..12 {
        if f(b) >= 0.0 {
            break;
        }
        a = b;
        b *= 2.0;
    }
    for _ in 0..50 {
        let m = 0.5 * (a + b);
        if f(m) > 0.0 { b = m } else { a = m }
    }
    0.5 * (a + b)
}

impl Placed<'_> {
    /// Outer radius at `x` from the front of the part.
    pub fn radius_at(&self, x: f64) -> f64 {
        let Kind::Transition(t) = &self.part.kind else {
            return if x < self.length { self.fore } else { self.aft };
        };
        if x <= 0.0 && self.length > 0.0 {
            return self.fore;
        }
        if x >= self.length {
            return self.aft;
        }
        let (lo, hi) = (self.fore.min(self.aft), self.fore.max(self.aft));
        let x = if self.fore > self.aft { self.length - x } else { x };
        if self.clip >= 0.0 {
            t.shape.radius(self.clip + x, hi, self.clip + self.length, t.param)
        } else {
            lo + t.shape.radius(x, hi - lo, self.length, t.param)
        }
    }
    pub fn end(&self) -> f64 {
        self.x + self.length
    }
}

fn own_radius(c: &Component, fore: bool) -> Option<f64> {
    match &c.kind {
        Kind::Transition(t) => {
            if t.nose && fore { Some(t.fore.unwrap_or(0.0)) } else if fore { t.fore } else { t.aft }
        }
        Kind::BodyTube { radius, .. } => *radius,
        _ => None,
    }
}

impl<'a> Layout<'a> {
    pub fn new(rocket: &'a Rocket) -> Self {
        // The airframe runs through all stages; automatic radii look along it.
        let frame: Vec<&Component> =
            rocket.stages.iter().flat_map(|s| s.children.iter().filter(|c| c.is_airframe())).collect();
        let look = |i: usize, fore: bool| -> f64 {
            if let Some(r) = own_radius(frame[i], fore) {
                return r;
            }
            let tube = matches!(frame[i].kind, Kind::BodyTube { .. });
            let ahead = || (0..i).rev().find_map(|j| own_radius(frame[j], false));
            let behind = || (i + 1..frame.len()).find_map(|j| own_radius(frame[j], true));
            let first = if tube || fore { ahead().or_else(behind) } else { behind().or_else(ahead) };
            first.filter(|r| *r > 0.0).unwrap_or(0.025)
        };
        let mut out = Layout { rocket, parts: vec![] };
        let (mut x, mut k) = (0.0, 0);
        for (si, stage) in rocket.stages.iter().enumerate() {
            for c in &stage.children {
                if !c.is_airframe() {
                    continue;
                }
                let (fore, aft) = (look(k, true), look(k, false));
                k += 1;
                let clip = match &c.kind {
                    Kind::Transition(t) => clip_length(t, c.length, fore, aft),
                    _ => -1.0,
                };
                let inner = match &c.kind {
                    Kind::BodyTube { filled: true, .. } => 0.0,
                    Kind::Transition(t) if t.filled => 0.0,
                    Kind::Transition(t) => (fore.max(aft) - t.thickness).max(0.0),
                    Kind::BodyTube { thickness, .. } => (fore - thickness).max(0.0),
                    _ => 0.0,
                };
                let idx = out.parts.len();
                out.parts.push(Placed {
                    part: c,
                    stage: si,
                    parent: None,
                    x,
                    length: c.length,
                    fore,
                    aft,
                    inner,
                    copies: vec![[0.0, 0.0]],
                    body_radius: fore,
                    clip,
                });
                x += c.length;
                out.place_children(c, idx);
            }
        }
        out
    }

    fn place_children(&mut self, parent: &'a Component, pi: usize) {
        let p = self.parts[pi].clone();
        let mut cursor = p.x;
        for c in &parent.children {
            let length = match &c.kind {
                Kind::Fins(f) => f.planform.root(),
                _ => c.length,
            };
            let x = match c.anchor {
                Anchor::Top => p.x + c.offset,
                Anchor::Middle => p.x + (p.length - length) / 2.0 + c.offset,
                Anchor::Bottom => p.x + p.length - length + c.offset,
                Anchor::After => cursor + c.offset,
                Anchor::Absolute => c.offset,
            };
            cursor = x + length;
            let outside = p.radius_at(x - p.x);
            let (mut outer, mut inner) = (0.0, 0.0);
            let mut copies = p.copies.clone();
            match &c.kind {
                Kind::InnerTube { radius, thickness, cluster, scale, rotation, .. } => {
                    outer = *radius;
                    inner = (radius - thickness).max(0.0);
                    let (s, co) = rotation.sin_cos();
                    let k = 2.0 * radius * scale;
                    copies = copies
                        .iter()
                        .flat_map(|o| {
                            cluster.iter().map(move |q| {
                                [o[0] + k * (q[0] * co + q[1] * s), o[1] + k * (q[1] * co - q[0] * s)]
                            })
                        })
                        .collect();
                }
                Kind::Ring { kind, outer: o, inner: i, thickness, .. } => {
                    outer = o.unwrap_or(p.inner);
                    inner = match kind {
                        RingKind::Bulkhead => 0.0,
                        RingKind::EngineBlock | RingKind::Coupler => (outer - thickness).max(0.0),
                        RingKind::CenteringRing => i.unwrap_or_else(|| {
                            // Fit around the largest tube this ring overlaps.
                            parent
                                .children
                                .iter()
                                .filter_map(|s| match &s.kind {
                                    Kind::InnerTube { radius, cluster, .. } if cluster.len() == 1 => {
                                        let sx = match s.anchor {
                                            Anchor::Top => p.x + s.offset,
                                            Anchor::Middle => p.x + (p.length - s.length) / 2.0 + s.offset,
                                            Anchor::Bottom => p.x + p.length - s.length + s.offset,
                                            _ => p.x,
                                        };
                                        (sx < x + length && x < sx + s.length).then_some(*radius)
                                    }
                                    _ => None,
                                })
                                .fold(0.0, f64::max)
                                .min(outer)
                        }),
                    };
                }
                Kind::Recovery { radius, .. } | Kind::ShockCord { radius, .. } | Kind::Mass { radius, .. } => {
                    outer = *radius
                }
                Kind::LaunchLug { radius, thickness, .. } => {
                    outer = *radius;
                    inner = (radius - thickness).max(0.0);
                }
                _ => {}
            }
            let idx = self.parts.len();
            self.parts.push(Placed {
                part: c,
                stage: p.stage,
                parent: Some(pi),
                x,
                length,
                fore: outer,
                aft: outer,
                inner,
                copies,
                body_radius: outside,
                clip: -1.0,
            });
            self.place_children(c, idx);
        }
    }

    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.parts.iter().position(|p| p.part.id == id)
    }
    /// Airframe parts of the active stages, nose to tail.
    pub fn airframe<'b>(&'b self, active: &'b [bool]) -> impl Iterator<Item = &'b Placed<'a>> + 'b {
        self.parts.iter().filter(move |p| active[p.stage] && p.part.is_airframe())
    }
    pub fn length(&self, active: &[bool]) -> f64 {
        let (a, b) = self
            .airframe(active)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.x), b.max(p.end())));
        (b - a).max(0.0)
    }
    /// Diameter that coefficients are based on.
    pub fn reference_diameter(&self, active: &[bool]) -> f64 {
        let max = self.airframe(active).map(|p| 2.0 * p.fore.max(p.aft)).fold(0.0, f64::max);
        let d = match self.rocket.reference {
            Reference::Maximum => max,
            Reference::Nose => self.airframe(active).next().map_or(max, |p| 2.0 * p.aft),
            Reference::Custom(d) => d,
        };
        if d > 1e-6 { d } else { 0.01 }
    }
}
