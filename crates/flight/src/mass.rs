//! Mass, centre of gravity and inertia of the structure and motors.
use crate::layout::{Layout, Placed};
use crate::model::*;
use std::f64::consts::PI;

/// A rigid body: mass, axial centre, and inertia about its own centre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub m: f64,
    pub x: f64,
    pub roll: f64,
    pub pitch: f64,
}

impl Body {
    pub fn plus(self, o: Body) -> Body {
        let m = self.m + o.m;
        if m <= 0.0 {
            return Body { m: 0.0, x: self.x, roll: 0.0, pitch: 0.0 };
        }
        let x = (self.m * self.x + o.m * o.x) / m;
        Body {
            m,
            x,
            roll: self.roll + o.roll,
            pitch: self.pitch + o.pitch + self.m * (self.x - x).powi(2) + o.m * (o.x - x).powi(2),
        }
    }
    fn with_mass(self, m: f64) -> Body {
        let k = if self.m > 0.0 { m / self.m } else { 0.0 };
        Body { m, x: self.x, roll: self.roll * k, pitch: self.pitch * k }
    }
}

/// Solid or hollow cylinder starting at `x`.
fn ring(outer: f64, inner: f64, x: f64, l: f64, density: f64) -> Body {
    let m = PI * (outer * outer - inner * inner).max(0.0) * l.max(0.0) * density;
    let r2 = outer * outer + inner * inner;
    Body { m, x: x + l / 2.0, roll: m * r2 / 2.0, pitch: m * (3.0 * r2 + l * l) / 12.0 }
}

/// Geometry sums of an airframe part that aerodynamics also needs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Skin {
    pub wet_area: f64,
    pub planform: f64,
    pub planform_center: f64,
    pub volume: f64,
}

const SLICES: usize = 128;

pub fn skin(p: &Placed) -> Skin {
    let mut s = Skin::default();
    let h = p.length / SLICES as f64;
    let mut moment = 0.0;
    for i in 0..SLICES {
        let x = i as f64 * h;
        let (a, b) = (p.radius_at(x), p.radius_at(x + h));
        s.wet_area += PI * (a + b) * (a - b).hypot(h);
        s.planform += (a + b) * h;
        moment += (a + b) * h * x + h * h * (a + 2.0 * b) / 3.0;
        s.volume += PI * h / 3.0 * (a * a + a * b + b * b);
    }
    s.planform_center = if s.planform > 0.0 { moment / s.planform } else { p.length / 2.0 };
    s
}

/// A revolved shell integrated slice by slice, relative to the part front.
fn shell(p: &Placed, thickness: f64, filled: bool, density: f64) -> Body {
    let h = p.length / SLICES as f64;
    let mut total = Body { x: p.length / 2.0, ..Body::default() };
    for i in 0..SLICES {
        let x = i as f64 * h;
        let (a, b) = (p.radius_at(x), p.radius_at(x + h));
        let wall = thickness * (b - a).hypot(h) / h.max(1e-12);
        let (ai, bi) = if filled { (0.0, 0.0) } else { ((a - wall).max(0.0), (b - wall).max(0.0)) };
        let cone = |a: f64, b: f64| {
            let v = a * a + a * b + b * b;
            let c = if v > 0.0 { h * (a * a + 2.0 * a * b + 3.0 * b * b) / (4.0 * v) } else { h / 2.0 };
            let m = PI * h / 3.0 * v * density;
            let mean2 = if v > 0.0 {
                0.6 * (a.powi(4) + a.powi(3) * b + a * a * b * b + a * b.powi(3) + b.powi(4)) / v
            } else {
                0.0
            };
            (m, c, m * mean2 / 2.0)
        };
        let ((mo, co, io), (mi, ci, ii)) = (cone(a, b), cone(ai, bi));
        let m = mo - mi;
        if m > 0.0 {
            let roll = io - ii;
            let c = (mo * co - mi * ci) / m;
            total = total.plus(Body { m, x: x + c, roll, pitch: roll / 2.0 + m * h * h / 12.0 });
        }
    }
    total
}

/// One part by itself, in absolute coordinates, without overrides or children.
fn own(p: &Placed) -> Body {
    let c = p.part;
    let n = p.copies.len() as f64;
    let spread: f64 = p.copies.iter().map(|q| q[0] * q[0] + q[1] * q[1]).sum::<f64>() / n;
    let replicate = |b: Body| Body {
        m: b.m * n,
        x: b.x,
        roll: (b.roll + b.m * spread) * n,
        pitch: (b.pitch + b.m * spread / 2.0) * n,
    };
    let row = |one: Body, count: u32, spacing: f64| {
        // Starts in the middle of the row, where a part without mass stays: an override may give it some.
        let middle = Body { x: one.x + count.saturating_sub(1) as f64 * spacing / 2.0, ..Body::default() };
        (0..count).fold(middle, |t, i| t.plus(Body { x: one.x + i as f64 * spacing, ..one }))
    };
    let packed = |m: f64, r: f64| {
        replicate(Body {
            m,
            x: p.x + p.length / 2.0,
            roll: m * r * r / 2.0,
            pitch: m * (3.0 * r * r + p.length * p.length) / 12.0,
        })
    };
    match &c.kind {
        Kind::Stage { .. } => Body::default(),
        Kind::Transition(t) => {
            let mut b = shell(p, t.thickness, t.filled, c.density);
            for (s, front) in [(&t.fore_shoulder, true), (&t.aft_shoulder, false)] {
                if s.length <= 0.0 || s.radius <= 0.0 || (t.nose && front) {
                    continue;
                }
                let start = if front { -s.length } else { p.length };
                let hole = (s.radius - s.thickness).max(0.0);
                b = b.plus(ring(s.radius, hole, start, s.length, c.density));
                if s.capped {
                    let cap = if front { start } else { p.length + s.length - s.thickness };
                    b = b.plus(ring(hole, 0.0, cap, s.thickness, c.density));
                }
            }
            b.x += p.x;
            b
        }
        Kind::BodyTube { .. } => ring(p.fore, p.inner, p.x, p.length, c.density),
        Kind::InnerTube { .. } => replicate(ring(p.fore, p.inner, p.x, p.length, c.density)),
        Kind::Ring { count, spacing, .. } => {
            replicate(row(ring(p.fore, p.inner, p.x, p.length, c.density), *count, *spacing))
        }
        Kind::Fins(f) => {
            let (area, cx, _) = f.planform.area_centroid();
            let blade = area * f.thickness * f.section.fill() * c.density;
            let tab = f.tab_length * f.tab_height * f.thickness * c.density;
            let fillet = fillet_section(f.fillet_radius, p.body_radius) * f.planform.root() * f.fillet_density;
            let m = blade + tab + fillet;
            if m <= 0.0 {
                return Body { x: p.x + cx, ..Body::default() };
            }
            let x = (blade * cx + tab * (f.tab_offset + f.tab_length / 2.0) + fillet * f.planform.root() / 2.0) / m;
            let (root, span) = (f.planform.root().max(1e-9), f.planform.span().max(1e-9));
            // Equivalent rectangle with the fin's area and aspect.
            let (w2, h2) = (root * area / span, span * area / root);
            let count = f.count as f64;
            let arm = (h2.sqrt() / 2.0 + p.body_radius).powi(2);
            let (arm_r, arm_p) = if f.count > 1 { (arm, arm / 2.0) } else { (0.0, 0.0) };
            Body {
                m: m * count,
                x: p.x + x,
                roll: m * count * (h2 / 12.0 + arm_r),
                pitch: m * count * ((h2 + 2.0 * w2) / 24.0 + arm_p),
            }
        }
        Kind::LaunchLug { count, spacing, .. } => {
            let one = ring(p.fore, p.inner, p.x, p.length, c.density);
            let mut b = row(one, *count, *spacing);
            b.roll += b.m * (p.body_radius + p.fore).powi(2);
            b
        }
        Kind::RailButton { outer, inner, height, base, flange, count, spacing } => {
            let disc = |d: f64, h: f64| PI * d * d / 4.0 * h.max(0.0);
            let m = (disc(*outer, base + flange) + disc(*inner, height - base - flange)) * c.density;
            let mut b = row(Body { m, x: p.x, roll: 0.0, pitch: 0.0 }, *count, *spacing);
            b.roll += b.m * (p.body_radius + height / 2.0).powi(2);
            b
        }
        Kind::Recovery { device, radius } => {
            let lines = match device.canopy {
                Canopy::Parachute { lines, line_length, line_density, .. } => lines as f64 * line_length * line_density,
                _ => 0.0,
            };
            packed(device.area() * c.density + lines, *radius)
        }
        Kind::ShockCord { cord_length, radius } => packed(cord_length * c.density, *radius),
        Kind::Mass { mass, radius } => packed(*mass, *radius),
    }
}

/// Cross-section of the two glue fillets along one fin root.
fn fillet_section(r: f64, body: f64) -> f64 {
    if r <= 0.0 || body <= 0.0 {
        return 0.0;
    }
    let h = r + body;
    let (inner, outer) = ((r / h).asin(), (r / h).acos());
    (outer.tan() * r * r - outer * r * r - inner * body * body).max(0.0)
}

/// Puts a part and its children together, honouring the part's overrides as OpenRocket does.
fn assemble(c: &Component, front: f64, mut me: Body, mut kids: Body) -> Body {
    if let Some(m) = c.mass_override.value {
        if c.mass_override.with_children {
            // The centre stays that of the part by itself, even though the mass covers the children.
            let all = me.plus(kids);
            me = Body { x: me.x, ..if all.m > 0.0 { all.with_mass(m) } else { Body { m, ..me } } };
            kids = Body { x: kids.x, ..Body::default() };
        } else {
            me = if me.m > 0.0 { me.with_mass(m) } else { Body { m, ..me } };
        }
    }
    if let Some(x) = c.cg_override.value {
        me.x = front + x;
        if c.cg_override.with_children {
            kids.x = me.x;
        }
    }
    me.plus(kids)
}

/// Mass of one part including children.
fn subtree(l: &Layout, i: usize) -> Body {
    let kids = (0..l.parts.len())
        .filter(|&j| l.parts[j].parent == Some(i))
        .fold(Body::default(), |t, j| t.plus(subtree(l, j)));
    assemble(l.parts[i].part, l.parts[i].x, own(&l.parts[i]), kids)
}

/// Dry structure of the active stages.
pub fn structure(l: &Layout, active: &[bool]) -> Body {
    let mut total = Body::default();
    for (si, stage) in l.rocket.stages.iter().enumerate().filter(|(i, _)| active[*i]) {
        let parts = (0..l.parts.len())
            .filter(|&i| l.parts[i].stage == si && l.parts[i].parent.is_none())
            .fold(Body::default(), |t, i| t.plus(subtree(l, i)));
        let front = l.parts.iter().find(|p| p.stage == si).map_or(0.0, |p| p.x);
        // A stage has no mass of its own; one given to it sits at the centre of its parts.
        total = total.plus(assemble(stage, front, Body { x: parts.x, ..Body::default() }, parts));
    }
    total
}

/// Mass of a single part for display.
pub fn part(l: &Layout, i: usize) -> Body {
    let c = l.parts[i].part;
    let b = own(&l.parts[i]);
    match c.mass_override.value {
        Some(m) if !c.mass_override.with_children => b.with_mass(m),
        _ => b,
    }
}

/// Motors in one mount, `t` seconds after ignition.
pub fn motor(p: &Placed, overhang: f64, m: &crate::ThrustCurve, t: f64) -> Body {
    let n = p.copies.len() as f64;
    let mass = m.mass_at(t);
    let spread: f64 = p.copies.iter().map(|q| q[0] * q[0] + q[1] * q[1]).sum::<f64>() / n;
    let r = m.diameter / 2.0;
    Body {
        m: mass * n,
        x: p.end() + overhang - m.length + m.cg_at(t),
        roll: n * mass * (r * r / 2.0 + spread),
        pitch: n * mass * ((3.0 * r * r + m.length * m.length) / 12.0 + spread / 2.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(stage: Component) -> Body {
        let mut r = Rocket::example();
        r.stages = vec![stage];
        structure(&Layout::new(&r), &[true])
    }

    fn over(value: f64, with_children: bool) -> Override {
        Override { value: Some(value), with_children }
    }

    /// Two tubes of 1 kg and 2 kg, each 1 m long: 3 kg at 1.1667 m.
    fn stage() -> Component {
        let mut s = Rocket::example().stages.remove(0);
        let tube = s.children.iter().find(|c| matches!(c.kind, Kind::BodyTube { .. })).unwrap().clone();
        s.children = [1.0, 2.0].map(|m| Component { length: 1.0, children: vec![], mass_override: over(m, false), ..tube.clone() }).into();
        s
    }

    fn check(b: Body, m: f64, x: f64) {
        assert!((b.m - m).abs() < 1e-9 && (b.x - x).abs() < 1e-9, "{b:?} is not {m} kg at {x} m");
    }

    #[test]
    fn a_part_without_material_keeps_its_place() {
        let mut s = stage();
        s.children[0].mass_override = over(0.0, false);
        let mut coupler = s.children[0].clone();
        coupler.kind = Kind::Ring { kind: RingKind::Coupler, outer: None, inner: None, thickness: 0.0, count: 1, spacing: 0.0 };
        (coupler.length, coupler.anchor, coupler.offset) = (0.2, Anchor::Bottom, 0.1);
        coupler.mass_override = over(2.0, false);
        s.children[0].children.push(coupler);
        check(total(s), 4.0, (2.0 * 1.0 + 2.0 * 1.5) / 4.0);
    }

    #[test]
    fn overrides_follow_openrocket() {
        let x = 3.5 / 3.0;
        check(total(stage()), 3.0, x);
        let with = |m: Option<(f64, bool)>, cg: Option<(f64, bool)>| {
            let mut s = stage();
            s.mass_override = m.map_or(Override::default(), |(v, c)| over(v, c));
            s.cg_override = cg.map_or(Override::default(), |(v, c)| over(v, c));
            total(s)
        };
        // The cases of OpenRocket's testStageOverride.
        check(with(Some((1.0, false)), None), 4.0, x);
        check(with(Some((1.0, true)), None), 1.0, x);
        check(with(Some((1.0, true)), Some((1.0, false))), 1.0, 1.0);
        check(with(Some((1.0, false)), Some((1.0, true))), 4.0, 1.0);
        check(with(Some((1.0, false)), Some((1.0, false))), 4.0, (3.5 + 1.0) / 4.0);
        // A tube whose mass covers its children keeps its own centre.
        let mut s = stage();
        let mut weight = s.children[0].clone();
        weight.kind = Kind::Mass { mass: 1.0, radius: 0.01 };
        (weight.length, weight.anchor, weight.offset) = (0.1, Anchor::Top, 0.0);
        weight.mass_override = Override::default();
        s.children[0].children.push(weight);
        s.children[0].mass_override = over(4.0, true);
        check(total(s), 6.0, (4.0 * 0.5 + 2.0 * 1.5) / 6.0);
    }
}
