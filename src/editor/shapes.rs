//! The shapes the editor draws over the view: bands, ribbons, lines, arrows and discs.

use super::*;

/// A flat band on the ground along `pts`, `width` metres across and filled in `color`: the
/// picked path's own width, seen lying on the deck.
pub fn band(out: &mut Vec<OverlayPoint>, pts: &[DVec3], width: f64, color: [f32; 4]) {
    let h = width * 0.5;
    if h <= 0.0 || pts.len() < 2 {
        return;
    }
    let v = |p: DVec3| OverlayPoint { pos: p, color };
    // (one edge per point, taken from the way of the lines either side of it: a segment's own
    // normal leaves a notch on the outside of a bend and a double-drawn overlap on the inside)
    let mut left = Vec::with_capacity(pts.len());
    let mut right = Vec::with_capacity(pts.len());
    for (i, q) in pts.iter().enumerate() {
        let before = (i > 0).then(|| *q - pts[i - 1]);
        let after = (i + 1 < pts.len()).then(|| pts[i + 1] - *q);
        let (d0, d1) = match (before, after) {
            (Some(a), Some(b)) => (a.normalize_or_zero(), b.normalize_or_zero()),
            (Some(a), None) => (a.normalize_or_zero(), a.normalize_or_zero()),
            (None, Some(b)) => (b.normalize_or_zero(), b.normalize_or_zero()),
            (None, None) => continue,
        };
        let t = (d0 + d1).normalize_or_zero();
        let t = if t.length_squared() < 1e-9 { d1 } else { t };
        let n = DVec3::new(-t.y, t.x, 0.0);
        // (a miter: the corner of the band reaches further round than a segment's own width,
        // by 1/cos of half the bend - capped so a hairpin does not flare out)
        let cos_half = (((1.0 + d0.dot(d1)) * 0.5).sqrt()).max(0.45);
        let off = n * (h / cos_half);
        left.push(*q + off);
        right.push(*q - off);
    }
    for i in 0..left.len().saturating_sub(1) {
        out.extend([v(left[i]), v(right[i]), v(right[i + 1]), v(left[i]), v(right[i + 1]), v(left[i + 1])]);
    }
}

/// A polyline as one continuous ribbon facing the camera: each point takes the way of the lines
/// either side of it, so a bend has no notch on its outer side and no overlap on its inner one -
/// which drawing the segments one at a time leaves, and which a fine enough sampling cannot fix.
pub fn ribbon(out: &mut Vec<OverlayPoint>, cam: &crate::camera::Camera, pts: &[DVec3], width: f32, color: [f32; 4]) {
    if pts.len() < 2 || width <= 0.0 {
        return;
    }
    let eye = cam.eye();
    let half = width as f64 * 0.5;
    let mut left = Vec::with_capacity(pts.len());
    let mut right = Vec::with_capacity(pts.len());
    for (i, q) in pts.iter().enumerate() {
        let before = (i > 0).then(|| *q - pts[i - 1]);
        let after = (i + 1 < pts.len()).then(|| pts[i + 1] - *q);
        let (d0, d1) = match (before, after) {
            (Some(a), Some(b)) => (a.normalize_or_zero(), b.normalize_or_zero()),
            (Some(a), None) => (a.normalize_or_zero(), a.normalize_or_zero()),
            (None, Some(b)) => (b.normalize_or_zero(), b.normalize_or_zero()),
            (None, None) => continue,
        };
        let mut t = (d0 + d1).normalize_or_zero();
        if t.length_squared() < 1e-9 {
            t = d1;
        }
        let mut side = t.cross((eye - *q).normalize_or_zero());
        if side.length_squared() < 1e-8 {
            // (the path runs straight at the camera: world X is then the view itself when
            // the road points east, and the ribbon has no width on the screen at all)
            let view = (eye - *q).normalize_or_zero();
            let up = if view.z.abs() < 0.9 { DVec3::Z } else { DVec3::X };
            side = view.cross(up);
        }
        // (a bend that passes across the view flips this cross product, and the quad between
        // the two ways has no area: the path vanishes from that angle and shows from another)
        if let Some(&prev_left) = left.last() {
            let prev = prev_left - pts[left.len() - 1];
            if side.dot(prev) < 0.0 {
                side = -side;
            }
        }
        let cos_half = (((1.0 + d0.dot(d1)) * 0.5).sqrt()).max(0.45);
        let side = side.normalize_or_zero() * (half / cos_half);
        left.push(*q + side);
        right.push(*q - side);
    }
    let v = |p: DVec3| OverlayPoint { pos: p, color };
    for i in 0..left.len().saturating_sub(1) {
        out.extend([v(left[i]), v(right[i]), v(right[i + 1]), v(left[i]), v(right[i + 1]), v(left[i + 1])]);
    }
}

/// A line drawn as a flat ribbon facing the camera.
pub fn line(out: &mut Vec<OverlayPoint>, cam: &crate::camera::Camera, a: DVec3, b: DVec3, width: f32, color: [f32; 4]) {
    let eye = cam.eye();
    let dir = (b - a).normalize_or_zero();
    let to_eye = (eye - a).normalize_or_zero();
    let side = dir.cross(to_eye).normalize_or_zero() * (width as f64 * 0.5);
    let v = |p: DVec3| OverlayPoint { pos: p, color };
    out.extend([v(a - side), v(a + side), v(b + side), v(a - side), v(b + side), v(b - side)]);
}

/// A dashed line: `dash` metres of line, `gap` of nothing, `width` across. It says "a
/// relationship, not a thing" - what one record takes its state from, where a solid bar would
/// read as a strip of road lying there.
pub fn dashed_line(out: &mut Vec<OverlayPoint>, cam: &crate::camera::Camera, a: DVec3, b: DVec3, width: f32, dash: f64, gap: f64, color: [f32; 4]) {
    let d = b - a;
    let len = d.length();
    if len < 1e-6 {
        return;
    }
    let dir = d / len;
    let mut on = dash.max(1e-3);
    let mut off = gap.max(0.0);
    // (a link across a whole town would be thousands of dashes: a longer one serves as well)
    const MOST: f64 = 1200.0;
    let period = on + off;
    if period > 1e-6 && len / period > MOST {
        let scale = len / (MOST * period);
        on *= scale;
        off *= scale;
    }
    let mut s = 0.0;
    while s < len {
        let e = (s + on).min(len);
        line(out, cam, a + dir * s, a + dir * e, width, color);
        s += on + off;
    }
}

/// Direction marks along a line at `pts` (world, already lifted): `along` the points' order
/// and/or `against` it. Each is a flat triangle on the ground, set just to the right of the
/// line, `step` metres apart and `size` metres long. It is not drawn on the line itself - a
/// chevron of two strokes there cuts the ribbon and reads as a notch. One is always drawn, so
/// a line shorter than the step still says which way it goes. How many were drawn is returned.
#[allow(clippy::too_many_arguments)]
pub fn chevrons(out: &mut Vec<OverlayPoint>, _cam: &crate::camera::Camera, pts: &[DVec3], width: f32, size: f64, step: f64, along: bool, against: bool, color: [f32; 4]) -> usize {
    if !along && !against {
        return 0;
    }
    // (pale, with a trace of the line's own colour, so the mark is seen on the road and is
    // still that path's)
    let ink = [color[0] * 0.22 + 0.78, color[1] * 0.22 + 0.78, color[2] * 0.22 + 0.78, 0.92];
    let arrow = |out: &mut Vec<OverlayPoint>, mid: DVec3, d: DVec3| -> usize {
        let flat = DVec3::new(d.x, d.y, 0.0);
        let flat = if flat.length_squared() < 1e-8 { return 0 } else { flat.normalize() };
        let len = size.max(0.04);
        let half = len * 0.32;
        let right = DVec3::new(flat.y, -flat.x, 0.0);
        let centre = mid + right * (width as f64 * 0.5 + half + 0.03) + DVec3::Z * 0.03;
        let tip = centre + flat * (len * 0.55);
        let base = centre - flat * (len * 0.45);
        let v = |p: DVec3| OverlayPoint { pos: p, color: ink };
        out.extend([v(tip), v(base + right * half), v(base - right * half)]);
        1
    };
    let mut shown = 0;
    let mut acc = step * 0.5;
    for w in pts.windows(2) {
        let seg = (w[1] - w[0]).length();
        if seg < 1e-6 {
            continue;
        }
        acc += seg;
        if acc < step {
            continue;
        }
        acc = 0.0;
        let mid = (w[0] + w[1]) * 0.5;
        let d = (w[1] - w[0]) / seg;
        if along {
            shown += arrow(out, mid, d);
        }
        if against {
            shown += arrow(out, mid, -d);
        }
    }
    if shown == 0 {
        if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
            let seg = (*b - *a).length();
            if seg > 1e-6 {
                let mid = (*a + *b) * 0.5;
                let d = (*b - *a) / seg;
                if along {
                    shown += arrow(out, mid, d);
                }
                if against {
                    shown += arrow(out, mid, -d);
                }
            }
        }
    }
    shown
}

/// A flat arrow on the ground, tip `len` metres from `origin` along `heading`. It grows out
/// of an end's disc, so the direction is part of the mark rather than a line lying nearby.
pub(super) fn arrowhead(out: &mut Vec<OverlayPoint>, origin: DVec3, heading: f64, len: f64, color: [f32; 4]) {
    let d = crate::roads::dir(heading);
    let fwd = DVec3::new(d.x, d.y, 0.0);
    let right = DVec3::new(d.y, -d.x, 0.0);
    let o = origin + DVec3::Z * 0.16;
    let tip = o + fwd * len;
    let base = o + fwd * (len * 0.22);
    let half = right * (len * 0.32);
    let v = |p: DVec3| OverlayPoint { pos: p, color };
    out.extend([v(tip), v(base + half), v(base - half)]);
}
/// A flat disc on the ground.
pub fn disc(out: &mut Vec<OverlayPoint>, _cam: &crate::camera::Camera, c: DVec3, r: f32, color: [f32; 4]) {
    let n = 20;
    let c = c + DVec3::Z * 0.15;
    let v = |p: DVec3| OverlayPoint { pos: p, color };
    for i in 0..n {
        let a0 = i as f64 / n as f64 * std::f64::consts::TAU;
        let a1 = (i + 1) as f64 / n as f64 * std::f64::consts::TAU;
        let p0 = c + DVec3::new(a0.cos(), a0.sin(), 0.0) * r as f64;
        let p1 = c + DVec3::new(a1.cos(), a1.sin(), 0.0) * r as f64;
        out.extend([v(c), v(p0), v(p1)]);
    }
}
