//! Where the pieces of a trolleybus wire set stand along a road: its supports (the map maker's
//! mast beside each pair of wires, or their span wire across the road holding every pair over
//! it), as many as the step on the straight and the stray on a bend ask for. The previews and
//! the map get the same places.

use glam::{DVec2, DVec3};

/// How the wire is held: by the set's mast, its span wire, or nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suspension {
    /// A mast beside the road with an arm reaching over the wire.
    Bracket,
    /// A wire across the road between two poles, the wires hung from it.
    Span,
    /// Nothing: the wire alone.
    Wires,
}

/// What a set's pieces are laid out by.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// The wires over the road (m, their middle) and between the two (m): its wire spline's.
    pub height: f64,
    pub spacing: f64,
    pub suspension: Suspension,
    /// Metres between supports on the straight.
    pub step: f64,
    /// On a bend the supports stand so close that a straight wire between two strays at most
    /// this far off its line (m).
    pub stray: f64,
    /// From a mast's foot to its pair of wires, across the road (m).
    pub reach: f64,
}

impl Default for Style {
    fn default() -> Style {
        Style { height: 5.6, spacing: 0.6, suspension: Suspension::Bracket, step: 30.0, stray: 0.25, reach: 2.5 }
    }
}

/// Where supports stand along a road piece `length` m long bending at `radius` (0: straight):
/// evenly, half a step from each end (so pieces joined end to end keep the step across the
/// joint), as many as the step on the straight and the stray on a bend ask for.
pub fn stations(st: &Style, length: f64, radius: f64) -> Vec<f64> {
    if length <= 0.0 {
        return Vec::new();
    }
    let step = max_step(st, radius);
    let n = (length / step).ceil().max(1.0) as usize;
    (0..n).map(|i| length * (i as f64 + 0.5) / n as f64).collect()
}

/// The longest step between supports on a bend of `radius`: a straight wire between two
/// strays from the arc by its chord squared over 8 r.
pub fn max_step(st: &Style, radius: f64) -> f64 {
    let step = st.step.max(3.0);
    if radius == 0.0 {
        return step;
    }
    step.min((8.0 * radius.abs() * st.stray.max(0.01)).sqrt()).max(3.0)
}

/// A piece put somewhere: which, where its origin is (world), which way its +y faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Put {
    pub piece: Piece,
    pub pos: DVec3,
    pub heading: f64,
}

/// The set's pieces: what each of its objects is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Piece {
    /// Its origin at its foot, its arm along its -y over the wires.
    Mast,
    /// Its origin in the road's middle, y along the road, the span across it.
    Span,
    /// Its origin on the wires where they meet, y along them.
    Frog,
    Insulator,
    Crossing,
}

/// The supports of the pairs of wires `pairs` (m across the road, right of its way positive)
/// over a road whose middle at `s` m is `at(s)` (its point and heading), `length` long and
/// bending at `radius`.
pub fn supports(st: &Style, at: &dyn Fn(f64) -> (DVec3, f64), length: f64, radius: f64, pairs: &[f64]) -> Vec<Put> {
    if pairs.is_empty() || st.suspension == Suspension::Wires {
        return Vec::new();
    }
    let mut out = Vec::new();
    for s in stations(st, length, radius) {
        let (c, h) = at(s);
        let right = crate::roads::right(h);
        let across = |x: f64| c + DVec3::new(right.x, right.y, 0.0) * x;
        match st.suspension {
            Suspension::Bracket => {
                for &x in pairs {
                    let side = if x < 0.0 { -1.0 } else { 1.0 };
                    let foot = across(x + side * st.reach);
                    // (its -y reaches over the wires)
                    let heading = crate::roads::heading_of(DVec2::new(right.x, right.y) * side);
                    out.push(Put { piece: Piece::Mast, pos: foot, heading });
                }
            }
            Suspension::Span => out.push(Put { piece: Piece::Span, pos: c, heading: h }),
            Suspension::Wires => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Supports stand a step apart on the straight, closer on a bend (a straight wire between
    /// two never strays more than allowed), and across a joint of two pieces the step holds.
    #[test]
    fn supports_keep_the_step_and_the_stray() {
        let st = Style::default();
        let s = stations(&st, 100.0, 0.0);
        assert_eq!(s.len(), 4);
        assert!(s.windows(2).all(|w| (w[1] - w[0] - 25.0).abs() < 1e-9));
        assert!((s[0] - 12.5).abs() < 1e-9);
        // a bend of 20 m: the chord between two supports strays at most 0.25 m
        let r = 20.0;
        let b = stations(&st, 60.0, r);
        let chord = b[1] - b[0];
        assert!(chord <= max_step(&st, r) + 1e-9 && chord * chord / (8.0 * r) <= st.stray + 1e-9, "{chord}");
        assert!(b.len() > stations(&st, 60.0, 0.0).len());
        // two pieces end to end: from the last support of one to the first of the next
        for (a, c) in [(40.0, 70.0), (12.0, 95.0), (31.0, 31.0)] {
            let (sa, sc) = (stations(&st, a, 0.0), stations(&st, c, 0.0));
            let gap = (a - sa.last().unwrap()) + sc[0];
            assert!(gap <= st.step + 1e-9, "{a} {c}: {gap}");
        }
        // (a step of nothing is no endless loop)
        assert_eq!(stations(&Style { step: 0.0, ..st }, 30.0, 0.0).len(), 10);
    }

    /// A mast faces its wires, wherever the road runs; a span wire stands in the road's middle
    /// along the road, one for every pair over it.
    #[test]
    fn supports_face_the_road() {
        for h in [0.0, 90.0, 215.0] {
            let at = |s: f64| {
                let d = crate::roads::dir(h);
                (DVec3::new(d.x * s, d.y * s, 2.0), h)
            };
            let st = Style::default();
            let puts = supports(&st, &at, 30.0, 0.0, &[2.0, -2.0]);
            assert_eq!(puts.len(), 2);
            for p in &puts {
                // the arm (-y of the mast) points from its foot to the road's middle
                let d = crate::roads::dir(p.heading);
                let to_mid = (at(15.0).0 - p.pos).truncate().normalize();
                assert!((-d).dot(to_mid) > 0.999, "{h}: {p:?}");
                assert!(((at(15.0).0 - p.pos).truncate().length() - 4.5).abs() < 1e-9);
                assert_eq!(p.pos.z, 2.0);
            }
            let sp = supports(&Style { suspension: Suspension::Span, ..st }, &at, 30.0, 0.0, &[2.0, -1.5]);
            assert_eq!(sp, vec![Put { piece: Piece::Span, pos: at(15.0).0, heading: h }]);
            assert!(supports(&Style { suspension: Suspension::Wires, ..Style::default() }, &at, 30.0, 0.0, &[2.0]).is_empty());
        }
    }
}
