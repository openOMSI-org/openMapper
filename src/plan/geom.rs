//! The plan's geometry, seen from above: a spline's strips as outlines along its curve, a
//! model's faces made into outlines, the water's surface as the game lays it.

use glam::{DVec2, Vec2};
use omsi_geometry::SplineCurve;

/// What a piece of ground is, by the texture it is laid with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// Ground painted as paving (some maps paint their streets on the terrain).
    Ground,
    Road,
    Foot,
    Area,
    Green,
    Water,
}

/// A closed outline (world metres; anticlockwise around what it holds, holes clockwise).
pub type Ring = Vec<DVec2>;

/// The most a spline turns between two cuts of the plan (degrees): a bend is drawn as the
/// curve it is, never as a few long chords.
const TURN_STEP: f64 = 1.0;

/// How many pieces a spline is cut into along its length.
pub fn stations(c: &SplineCurve) -> usize {
    let turn = if c.radius != 0.0 { (c.length / c.radius).abs().to_degrees() } else { 0.0 };
    // (the skew bends the ends' cross-sections: a straight skewed spline still needs a cut or
    // two to follow it, and a long one keeps its height changes out of the outline anyway)
    let skewed = c.skew_start != 0.0 || c.skew_end != 0.0;
    ((turn / TURN_STEP).ceil() as usize).max(if skewed { 4 } else { 1 }).clamp(1, 600)
}

/// The point at `s` along, `x` across (right positive, the spline's mirror taken into `side`),
/// shifted by the skew as the game builds the mesh.
pub fn at(c: &SplineCurve, side: f64, s: f64, x: f64) -> DVec2 {
    omsi_geometry::skewed_point(c, s, side * x, 0.0).0.truncate()
}

/// The outline of the strip from `x0` to `x1` across a spline, cut `n` times along.
pub fn ribbon(c: &SplineCurve, side: f64, x0: f64, x1: f64, n: usize) -> Ring {
    let n = n.max(1);
    let s = |k: usize| c.length * k as f64 / n as f64;
    let mut r: Ring = (0..=n).map(|k| at(c, side, s(k), x0)).collect();
    r.extend((0..=n).rev().map(|k| at(c, side, s(k), x1)));
    // (anticlockwise whatever the side)
    if area2(&r) < 0.0 {
        r.reverse();
    }
    r
}

/// The line `x` across a spline (`x` may run from `x_start` to `x_end`: a path changing lane).
pub fn along(c: &SplineCurve, side: f64, x_start: f64, x_end: f64, n: usize) -> Vec<DVec2> {
    let n = n.max(1);
    (0..=n)
        .map(|k| {
            let t = k as f64 / n as f64;
            at(c, side, c.length * t, x_start + (x_end - x_start) * t)
        })
        .collect()
}

/// Twice the signed area of a ring (positive anticlockwise).
pub fn area2(r: &[DVec2]) -> f64 {
    let n = r.len();
    (0..n).map(|i| r[i].perp_dot(r[(i + 1) % n])).sum()
}

/// A spline type's strips across it, side by side ones of a kind made one (a carriageway of
/// three lanes, each its own profile, is one strip).
pub fn merge_strips(mut v: Vec<(Class, f64, f64)>) -> Vec<(Class, f64, f64)> {
    v.retain(|s| s.2 - s.1 > 1e-3);
    v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<(Class, f64, f64)> = Vec::new();
    for s in v {
        match out.last_mut() {
            Some(l) if l.0 == s.0 && s.1 <= l.2 + 0.05 => l.2 = l.2.max(s.2),
            _ => out.push(s),
        }
    }
    out
}

/// The outlines of what a set of triangles covers, on a grid of `cell` metres (coarser when it
/// would be over `max_cells` a side): faces side by side become one shape, its holes kept.
pub fn trace_triangles(tris: &[[DVec2; 3]], cell: f64, max_cells: usize) -> Vec<Ring> {
    let tris: Vec<&[DVec2; 3]> = tris.iter().filter(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() > 1e-6).collect();
    if tris.is_empty() {
        return Vec::new();
    }
    let (lo, hi) = tris.iter().flat_map(|t| t.iter()).fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    let size = hi - lo;
    let cell = cell.max(size.max_element() / max_cells as f64);
    // (a margin of three cells: the closing below grows the shape by one, and must be able to
    // take it back everywhere)
    let org = lo - DVec2::splat(cell * 3.0);
    let (w, h) = ((size.x / cell).ceil() as usize + 6, (size.y / cell).ceil() as usize + 6);
    let mut cells = vec![false; w * h];
    for t in &tris {
        let a = (t[1] - t[0]).perp_dot(t[2] - t[0]);
        let s = a.signum();
        let tlo = t[0].min(t[1]).min(t[2]);
        let thi = t[0].max(t[1]).max(t[2]);
        let (x0, y0) = (((tlo.x - org.x) / cell).floor().max(0.0) as usize, ((tlo.y - org.y) / cell).floor().max(0.0) as usize);
        let (x1, y1) = ((((thi.x - org.x) / cell).ceil() as usize).min(w), (((thi.y - org.y) / cell).ceil() as usize).min(h));
        // (a cell is in when its centre is, with a tenth of a cell to spare: thin strips and
        // the seams between faces are not lost)
        let slack = 0.1 * cell;
        let edges = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
        for y in y0..y1 {
            for x in x0..x1 {
                let q = org + DVec2::new((x as f64 + 0.5) * cell, (y as f64 + 0.5) * cell);
                if edges.iter().all(|(a, b)| (*b - *a).perp_dot(q - *a) * s >= -slack * (*b - *a).length()) {
                    cells[y * w + x] = true;
                }
            }
        }
    }
    // (closed by a cell, then opened again: the cracks between faces go, the outline stays)
    let cells = grow(&grow(&cells, w, h, true), w, h, false);
    omsi_map::layers::trace_cells(&cells, w, h)
        .into_iter()
        .map(|r| omsi_map::layers::simplify_ring(&r, 0.6))
        .filter(|r| r.len() >= 3 && omsi_map::layers::area2(r).abs() >= 2.0)
        .map(|r| r.into_iter().map(|p: Vec2| org + p.as_dvec2() * cell).collect())
        .collect()
}

/// A grid with every cell next to one that is `set` set too.
fn grow(c: &[bool], w: usize, h: usize, set: bool) -> Vec<bool> {
    let mut out = c.to_vec();
    for y in 0..h {
        for x in 0..w {
            if c[y * w + x] == set {
                continue;
            }
            let n = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
            if n.iter().any(|&(i, j)| i < w && j < h && c[j * w + i] == set) {
                out[y * w + x] = set;
            }
        }
    }
    out
}

/// The outlines of the cells of a `w` × `h` grid that are set, the grid's cells `cell` metres
/// with its corner at `org` (simplified to `tol` cells).
pub fn trace_grid(cells: &[bool], w: usize, h: usize, org: DVec2, cell: f64, tol: f32) -> Vec<Ring> {
    omsi_map::layers::trace_cells(cells, w, h)
        .into_iter()
        .map(|r| omsi_map::layers::simplify_ring(&r, tol))
        .filter(|r| r.len() >= 3)
        .map(|r| r.into_iter().map(|p: Vec2| org + p.as_dvec2() * cell).collect())
        .collect()
}

/// The height of a tile's water at tile-local (`x`, `y`): the corners (0, 0), (ts, 0), (0, ts),
/// (ts, ts) are two triangles, 0-1-2 and 2-1-3, as the game and the view lay the surface.
pub fn water_level(w: [f32; 4], ts: f64, x: f64, y: f64) -> f64 {
    let (u, v) = ((x / ts).clamp(0.0, 1.0), (y / ts).clamp(0.0, 1.0));
    let w = w.map(|h| h as f64);
    if u + v <= 1.0 {
        w[0] + (w[1] - w[0]) * u + (w[2] - w[0]) * v
    } else {
        w[3] + (w[2] - w[3]) * (1.0 - u) + (w[1] - w[3]) * (1.0 - v)
    }
}

/// A line with the points dropped that lie within `tol` of the line through their
/// neighbours (Douglas-Peucker).
pub fn simplify_line(p: &[DVec2], tol: f64) -> Vec<DVec2> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut stack = vec![(0, p.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (p[a], p[b]);
        let d = pb - pa;
        let len = d.length();
        let (mut best, mut at) = (0.0, a);
        for (i, q) in p.iter().enumerate().take(b).skip(a + 1) {
            let dist = if len < 1e-12 { (*q - pa).length() } else { d.perp_dot(*q - pa).abs() / len };
            if dist > best {
                best = dist;
                at = i;
            }
        }
        if best > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    p.iter().zip(keep).filter(|(_, k)| *k).map(|(q, _)| *q).collect()
}

/// The longest round length (1, 2, 5 times a power of ten metres) up to `max`.
pub fn round_length(max: f64) -> f64 {
    let mut best = 1.0;
    let mut p = 1.0;
    while p <= max {
        for k in [1.0, 2.0, 5.0] {
            if k * p <= max {
                best = k * p;
            }
        }
        p *= 10.0;
    }
    best
}

/// The bounding box of a set of points.
pub fn bounds<'a>(pts: impl IntoIterator<Item = &'a DVec2>) -> (DVec2, DVec2) {
    pts.into_iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(a, b), p| (a.min(*p), b.max(*p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(heading: f64, length: f64, radius: f64) -> SplineCurve {
        let s = omsi_map::MapSpline { heading, length, radius, ..Default::default() };
        SplineCurve::from_map(&s, DVec2::ZERO)
    }

    #[test]
    fn a_strip_lies_where_its_profile_says_not_round_the_centre_line() {
        // (a road running north, its carriageway from 1 m to 7 m right of the spline)
        let c = curve(0.0, 20.0, 0.0);
        let r = ribbon(&c, 1.0, 1.0, 7.0, stations(&c));
        let (lo, hi) = bounds(&r);
        assert!((lo.x - 1.0).abs() < 1e-6 && (hi.x - 7.0).abs() < 1e-6, "{lo} {hi}");
        assert!((lo.y - 0.0).abs() < 1e-6 && (hi.y - 20.0).abs() < 1e-6);
        assert!(area2(&r) > 0.0);
        // mirrored, it lies on the left
        let m = ribbon(&c, -1.0, 1.0, 7.0, stations(&c));
        let (lo, hi) = bounds(&m);
        assert!((lo.x + 7.0).abs() < 1e-6 && (hi.x + 1.0).abs() < 1e-6);
        assert!(area2(&m) > 0.0);
    }

    #[test]
    fn a_bend_is_cut_at_least_every_degree_and_stays_on_its_circle() {
        // (a quarter circle of radius 20 m: 90 degrees)
        let c = curve(0.0, 20.0 * std::f64::consts::FRAC_PI_2, 20.0);
        let n = stations(&c);
        assert!(n >= 90, "{n}");
        // every cut of the centre line is 20 m from the circle's centre, and so is every chord's
        // middle within a centimetre: no kinks
        let pts = along(&c, 1.0, 0.0, 0.0, n);
        let centre = {
            let (a, b, m) = (pts[0], pts[n], pts[n / 2]);
            // (the circle through three of its points)
            let d = 2.0 * (a.x * (m.y - b.y) + m.x * (b.y - a.y) + b.x * (a.y - m.y));
            let ux = (a.length_squared() * (m.y - b.y) + m.length_squared() * (b.y - a.y) + b.length_squared() * (a.y - m.y)) / d;
            let uy = (a.length_squared() * (b.x - m.x) + m.length_squared() * (a.x - b.x) + b.length_squared() * (m.x - a.x)) / d;
            DVec2::new(ux, uy)
        };
        for w in pts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            assert!((mid.distance(centre) - 20.0).abs() < 0.01, "{}", mid.distance(centre));
        }
        // a straight one is a single piece
        assert_eq!(stations(&curve(30.0, 100.0, 0.0)), 1);
    }

    #[test]
    fn strips_of_a_kind_side_by_side_are_one() {
        let v = vec![(Class::Road, 0.0, 3.5), (Class::Foot, 7.0, 9.0), (Class::Road, 3.5, 7.0), (Class::Foot, -2.0, -0.0), (Class::Road, -3.5, 0.0), (Class::Green, 9.0, 9.0)];
        assert_eq!(merge_strips(v), vec![(Class::Road, -3.5, 7.0), (Class::Foot, -2.0, 0.0), (Class::Foot, 7.0, 9.0)]);
    }

    #[test]
    fn two_triangles_of_a_square_are_one_outline_and_a_ring_keeps_its_hole() {
        let q = |x0: f64, y0: f64, x1: f64, y1: f64| [[DVec2::new(x0, y0), DVec2::new(x1, y0), DVec2::new(x1, y1)], [DVec2::new(x0, y0), DVec2::new(x1, y1), DVec2::new(x0, y1)]];
        let rings = trace_triangles(&q(0.0, 0.0, 10.0, 10.0), 0.2, 1000);
        assert_eq!(rings.len(), 1);
        let a = area2(&rings[0]) * 0.5;
        // (the cells whose centres lie on the edge are in: a tenth of a cell more each side)
        assert!((a - 100.0).abs() < 6.0, "{a}");
        // a frame of four bars: an outline and its hole, wound the other way
        let mut f = Vec::new();
        for (x0, y0, x1, y1) in [(0.0, 0.0, 10.0, 2.0), (0.0, 8.0, 10.0, 10.0), (0.0, 2.0, 2.0, 8.0), (8.0, 2.0, 10.0, 8.0)] {
            f.extend(q(x0, y0, x1, y1));
        }
        let rings = trace_triangles(&f, 0.2, 1000);
        assert_eq!(rings.len(), 2);
        assert!(rings.iter().any(|r| area2(r) > 0.0) && rings.iter().any(|r| area2(r) < 0.0));
    }

    #[test]
    fn the_water_is_the_two_triangles_the_game_lays_not_the_corners_average() {
        let w = [0.0, 0.0, 0.0, 4.0];
        // (on the 0-1-2 triangle the surface is flat at 0, rising only beyond the diagonal)
        assert!((water_level(w, 300.0, 100.0, 100.0) - 0.0).abs() < 1e-9);
        assert!((water_level(w, 300.0, 300.0, 300.0) - 4.0).abs() < 1e-9);
        assert!((water_level(w, 300.0, 225.0, 225.0) - 2.0).abs() < 1e-9);
        assert!((water_level([1.0, 2.0, 3.0, 4.0], 300.0, 0.0, 300.0) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_straight_run_keeps_only_its_ends() {
        let p: Vec<DVec2> = (0..10).map(|i| DVec2::new(i as f64, 0.0)).chain([DVec2::new(9.0, 5.0)]).collect();
        assert_eq!(simplify_line(&p, 0.01), vec![DVec2::new(0.0, 0.0), DVec2::new(9.0, 0.0), DVec2::new(9.0, 5.0)]);
    }

    #[test]
    fn scale_bars_are_round() {
        assert_eq!(round_length(730.0), 500.0);
        assert_eq!(round_length(199.0), 100.0);
        assert_eq!(round_length(2400.0), 2000.0);
        assert_eq!(round_length(0.5), 1.0);
    }
}
