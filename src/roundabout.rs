//! Roundabouts: a ring of road round a centre, one way round in the direction traffic goes
//! (anticlockwise seen from above where traffic keeps right, clockwise where it keeps left).
//! The roads that ran into the circle are cut back to its edge, and each, with the roads
//! ending just short of it and pointing at it, is brought in along the ring's radius
//! ([`entry`]): its last stretch square to the ring, at the ring's height. The editor's
//! junction machinery then joins them to the ring.

use glam::{DVec2, DVec3};

use crate::doc::{tile_origin, Document, TileKey};
use crate::roads::{self, Seg};

/// The smallest ring radius (m).
pub const MIN_RADIUS: f64 = 12.0;

/// The ring's arcs, about 30 m each, from its east point. `clockwise` for left-hand traffic
/// (or a road type whose lanes run backwards).
pub fn ring(centre: DVec2, r: f64, clockwise: bool) -> Vec<Seg> {
    let r = r.max(MIN_RADIUS);
    let n = ((std::f64::consts::TAU * r / 30.0).ceil() as usize).max(4);
    let len = std::f64::consts::TAU * r / n as f64;
    let first = Seg { start: centre + DVec2::new(r, 0.0), heading: if clockwise { 180.0 } else { 0.0 }, length: len, radius: if clockwise { r } else { -r } };
    let mut out = vec![first];
    for _ in 1..n {
        let p = *out.last().unwrap();
        out.push(Seg { start: p.end(), heading: roads::norm_deg(p.end_heading()), ..p });
    }
    out
}

/// The tightest bend an entry may make to come in square to the ring (m).
pub const ENTRY_RADIUS: f64 = 15.0;

/// A road's way into the roundabout of radius `r` round `c`: from `from`, where the road now
/// ends running on along `heading`, to the ring, in along its radius through `towards` (where
/// the road crossed the circle, or would): square to the ring for the last `straight` metres
/// outside it (the junction with the ring lies on that straight, so its plate meets the road
/// square and the ring evenly on both sides), and a metre on past the ring's line, where the
/// junction is found. Two arcs join the road to that straight, tangent to both: no kink where
/// the road was cut. None where the road ends too near the ring for that, runs away from it,
/// or would have to bend tighter than [`ENTRY_RADIUS`].
pub fn entry(c: DVec2, r: f64, from: DVec2, heading: f64, towards: DVec2, straight: f64) -> Option<Vec<Seg>> {
    let u = (towards - c).try_normalize()?;
    let inward = roads::heading_of(-u);
    let (outer, end) = (c + u * (r + straight), c + u * (r - 1.0));
    let (ahead, off) = ((from - c).dot(u), (from - c).perp_dot(u));
    let turn = roads::signed_deg(inward - heading);
    if ahead < r + straight + 0.5 || turn.abs() > 100.0 {
        return None;
    }
    // (in line with the radius already: straight in)
    if off.abs() < 0.05 && turn.abs() < 0.5 {
        return roads::straight(from, end).map(|s| vec![s]);
    }
    let mut segs = roads::biarc(from, heading, outer, inward)?;
    if segs.iter().any(|s| s.radius != 0.0 && s.radius.abs() < ENTRY_RADIUS) {
        return None;
    }
    segs.extend(roads::straight(outer, end));
    Some(segs)
}

/// Where roads come into a ring of radius `r`: each at its heading from the centre in `angles`,
/// its junction taking `room` metres of the ring either side. Entries closer than their rooms
/// allow are moved apart, each as little as it can be, so a piece of ring is left between every
/// two junctions; where the ring has no room for them all, as they were.
pub fn spread(angles: &[f64], room: &[f64], r: f64) -> Vec<f64> {
    let n = angles.len();
    let mut a: Vec<f64> = angles.iter().map(|h| roads::norm_deg(*h)).collect();
    let need = |i: usize, j: usize| ((room[i] + room[j]) / r).to_degrees();
    if n < 2 || (0..n).map(|i| 2.0 * room[i] / r).sum::<f64>().to_degrees() >= 360.0 {
        return a;
    }
    for _ in 0..500 {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|x, y| a[*x].total_cmp(&a[*y]));
        let mut moved = false;
        for k in 0..n {
            let (i, j) = (order[k], order[(k + 1) % n]);
            let gap = (a[j] - a[i]).rem_euclid(360.0);
            let short = need(i, j) - gap;
            if short > 1e-6 {
                // (a little over, so a cluster settles)
                a[i] = roads::norm_deg(a[i] - short * 0.5 - 1e-4);
                a[j] = roads::norm_deg(a[j] + short * 0.5 + 1e-4);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    a
}

/// The height the ring is laid at: the mean of the heights `at` which the roads meet it, so
/// none has far to climb to it; the ground at its centre where no road comes in.
pub fn ring_height(at: &[f64], ground: f64) -> f64 {
    if at.is_empty() { ground } else { at.iter().sum::<f64>() / at.len() as f64 }
}

/// The point `back` metres back along a chain of splines from one's end (`at_end`) or start,
/// and the heading the road runs on there towards that end. None past the chain's far end.
pub fn back_along(doc: &Document, end: (TileKey, i64, bool), back: f64) -> Option<(DVec3, f64)> {
    let (mut cur, mut left) = (end, back);
    for _ in 0..64 {
        let s = doc.spline(cur.0, cur.1)?;
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(cur.0));
        if left <= s.length {
            return Some(if cur.2 { (c.point_at(s.length - left), c.heading_at(s.length - left)) } else { (c.point_at(left), roads::norm_deg(c.heading_at(left) + 180.0)) });
        }
        left -= s.length;
        let next = if cur.2 { s.prev_id } else { s.next_id };
        let (nk, n) = doc.find_spline(next)?;
        cur = (nk, n.id, n.next_id == cur.1);
    }
    None
}

/// The heights of the given splines where they cross the circle of radius `r` round `c`.
pub fn heights_at(doc: &Document, splines: &[(TileKey, i64)], c: DVec2, r: f64) -> Vec<f64> {
    splines
        .iter()
        .flat_map(|&(k, id)| {
            let curve = doc.spline(k, id).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(k)));
            crossings_of_circle(doc, k, id, c, r).into_iter().filter_map(move |t| curve.as_ref().map(|cv| cv.point_at(t).z))
        })
        .collect()
}

/// Where along a spline its distance from `c` crosses `r` (sampled every metre, refined).
fn crossings_of_circle(doc: &Document, k: TileKey, id: i64, c: DVec2, r: f64) -> Vec<f64> {
    let Some(s) = doc.spline(k, id) else { return Vec::new() };
    let curve = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
    let f = |t: f64| (curve.point_at(t).truncate() - c).length() - r;
    let n = s.length.ceil().max(2.0) as usize;
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (s.length * i as f64 / n as f64, s.length * (i + 1) as f64 / n as f64);
        if f(a).signum() != f(b).signum() {
            let (mut lo, mut hi) = (a, b);
            for _ in 0..30 {
                let m = (lo + hi) * 0.5;
                if f(lo).signum() == f(m).signum() {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            out.push((lo + hi) * 0.5);
        }
    }
    out
}

/// Take away what of the given splines lies inside the circle of radius `r` round `c`:
/// cut where they cross it, the inner parts deleted. Returns how many pieces went, and the
/// ends now on the circle (tile, spline, its end rather than its start).
pub fn clear_inside(doc: &mut Document, splines: &[(TileKey, i64)], c: DVec2, r: f64) -> (usize, Vec<(TileKey, i64, bool)>) {
    let mut gone = 0;
    let mut kept = Vec::new();
    for &(k, id) in splines {
        // (cut from the far end back, so the first part keeps its IDCode)
        let mut cuts = crossings_of_circle(doc, k, id, c, r);
        cuts.sort_by(|a, b| b.total_cmp(a));
        let mut pieces = vec![id];
        for at in cuts {
            if let Some(b) = doc.split_spline(k, id, at) {
                pieces.push(b);
            }
        }
        for p in pieces {
            let inside = doc.spline(k, p).map(|s| {
                let cv = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
                (cv.point_at(s.length * 0.5).truncate() - c).length() < r
            });
            if inside == Some(true) {
                doc.delete_spline(k, p);
                gone += 1;
            } else if inside == Some(false) {
                kept.push((k, p));
            }
        }
    }
    let on_circle = |doc: &Document, k: TileKey, id: i64, at_end: bool| {
        doc.spline(k, id).is_some_and(|s| {
            let cv = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
            ((if at_end { cv.end_point() } else { cv.point_at(0.0) }).truncate() - c).length() < r + 0.05
        })
    };
    let ends = kept.into_iter().flat_map(|(k, id)| [(k, id, false), (k, id, true)]).filter(|&(k, id, e)| on_circle(doc, k, id, e)).collect();
    (gone, ends)
}

/// Take away openMapper's junctions inside the circle (they went with the roads they
/// joined), their signal heads with them. Returns how many junctions went.
pub fn remove_junctions_inside(doc: &mut Document, c: DVec2, r: f64) -> usize {
    let gone: Vec<(TileKey, i64)> = doc.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().filter(|o| crate::editor::is_own_junction(&o.file) && (tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1]) - c).length() < r).map(move |o| (*k, o.id))).collect();
    for &(k, id) in &gone {
        for (ck, cid) in crate::junction::children(doc, id) {
            doc.delete_object(ck, cid);
        }
        doc.delete_object(k, id);
    }
    gone.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::tests::{add_spline, flat_map};

    #[test]
    fn a_ring_closes_and_turns_the_way_traffic_goes() {
        let c = DVec2::new(150.0, 150.0);
        for cw in [false, true] {
            let segs = ring(c, 20.0, cw);
            assert!((segs.last().unwrap().end() - segs[0].start).length() < 1e-6, "closed");
            for s in &segs {
                assert!(((s.start - c).length() - 20.0).abs() < 1e-6);
                assert_eq!(s.radius > 0.0, cw, "a right turn all round is clockwise");
            }
        }
    }

    #[test]
    fn a_road_through_the_circle_is_cut_back_to_its_edge() {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 1, 150.0, 100.0, 0.0, 100.0, 0, 0);
        let (gone, ends) = clear_inside(&mut doc, &[((0, 0), 1)], DVec2::new(150.0, 150.0), 19.0);
        assert_eq!(gone, 1);
        assert_eq!(ends.len(), 2, "both sides end on the circle: {ends:?}");
        let t = &doc.tiles[&(0, 0)].tile;
        assert_eq!(t.splines.len(), 2);
        let mut ends: Vec<f64> = t.splines.iter().flat_map(|s| [s.pos[1], s.pos[1] + s.length]).collect();
        ends.sort_by(|a, b| a.total_cmp(b));
        assert!((ends[1] - 131.0).abs() < 1e-6 && (ends[2] - 169.0).abs() < 1e-6, "{ends:?}");
        // the two sides no longer linked through the middle
        assert!(t.splines.iter().all(|s| s.prev_id == 0 && s.next_id == 0));
    }

    /// Where a run of segments goes: (start, start heading, end, end heading), and that each
    /// piece leaves where and as the one before it ended.
    fn joined(segs: &[Seg]) -> (DVec2, f64, DVec2, f64) {
        for w in segs.windows(2) {
            assert!((w[0].end() - w[1].start).length() < 1e-6, "a gap: {segs:?}");
            assert!(roads::signed_deg(w[0].end_heading() - w[1].heading).abs() < 0.01, "a kink: {segs:?}");
        }
        (segs[0].start, segs[0].heading, segs.last().unwrap().end(), segs.last().unwrap().end_heading())
    }

    /// A road coming at the ring at a slant and off its centre is brought in tangent to where it
    /// was cut, bends no tighter than an entry may, and runs the last stretch square to the ring
    /// along the radius through where it met the circle, ending a metre inside the ring's line.
    #[test]
    fn a_road_is_brought_in_along_the_rings_radius() {
        let c = DVec2::new(150.0, 150.0);
        let r = 22.0;
        let towards = c + roads::dir(80.0) * r;
        for (from, heading) in [(c + DVec2::new(70.0, 30.0), 255.0), (c + DVec2::new(90.0, -15.0), 285.0), (c + DVec2::new(55.0, 12.0), 270.0)] {
            let segs = entry(c, r, from, heading, towards, 14.0).expect("an entry");
            let (start, h0, end, h1) = joined(&segs);
            assert!((start - from).length() < 1e-6 && roads::signed_deg(h0 - heading).abs() < 0.01, "on from the road as it ran");
            assert!((end - (c + roads::dir(80.0) * (r - 1.0))).length() < 1e-6, "{end:?}");
            assert!(roads::signed_deg(h1 - 260.0).abs() < 0.01, "in along the radius: {h1}");
            let last = segs.last().unwrap();
            assert!(last.radius == 0.0 && (last.length - 15.0).abs() < 1e-6, "square to the ring for 14 m outside it: {last:?}");
            assert!(segs.iter().all(|s| s.radius == 0.0 || s.radius.abs() >= ENTRY_RADIUS), "{segs:?}");
        }
        // already along the radius: straight in
        let from = c + roads::dir(80.0) * 60.0;
        let segs = entry(c, r, from, 260.0, towards, 14.0).unwrap();
        assert_eq!(segs.len(), 1);
        assert!(segs[0].radius == 0.0 && (segs[0].length - 39.0).abs() < 1e-6);
        // too near the ring to come in square, or running away from it: left as it is
        assert!(entry(c, r, c + roads::dir(80.0) * 30.0, 260.0, towards, 14.0).is_none());
        assert!(entry(c, r, c + roads::dir(80.0) * 60.0, 80.0, towards, 14.0).is_none());
        // a bend tighter than an entry may make (here 12 m): the road is cut back further first
        assert!(entry(c, r, c + DVec2::new(60.0, -10.0), 290.0, towards, 14.0).is_none());
    }

    /// Entries too close for their junctions are moved apart, each by as little as it can be;
    /// those far enough apart stay where they are.
    #[test]
    fn entries_too_close_are_spread_round_the_ring() {
        let r = 22.0;
        let a = spread(&[200.0, 220.0, 20.0, 359.0], &[10.0, 10.0, 10.0, 10.0], r);
        let need = (20.0 / r).to_degrees();
        let gap = |x: f64, y: f64| (y - x).rem_euclid(360.0);
        assert!(gap(a[0], a[1]) >= need - 1e-6 && gap(a[3], a[2]) >= need - 1e-6, "{a:?}");
        // (moved apart about their middle)
        assert!((roads::signed_deg((a[0] + a[1]) * 0.5 - 210.0)).abs() < 0.01, "{a:?}");
        assert!((a[0] - 210.0 + need * 0.5).abs() < 0.01, "as little as it can be: {a:?}");
        // far apart: as they were
        assert_eq!(spread(&[0.0, 120.0, 240.0], &[10.0; 3], r), vec![0.0, 120.0, 240.0]);
        // no room for them all: as they were
        assert_eq!(spread(&[0.0, 10.0, 20.0], &[30.0; 3], r), vec![0.0, 10.0, 20.0]);
    }

    #[test]
    fn a_ring_lies_at_the_height_its_roads_meet_it() {
        assert_eq!(ring_height(&[], 7.0), 7.0);
        assert!((ring_height(&[2.0, 4.0, 6.0], 0.0) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn a_junction_inside_goes_with_its_signal_heads() {
        let mut doc = flat_map(1);
        let t = doc.tiles.get_mut(&(0, 0)).unwrap();
        t.tile.objects.push(omsi_map::MapObject { file: "Sceneryobjects\\openMapper\\T\\junction_1.sco".into(), id: 1, pos: [150.0, 150.0, 0.0], ..Default::default() });
        // (a head stands at the plate's edge, it may be outside the circle)
        t.tile.objects.push(omsi_map::MapObject { file: "Sceneryobjects\\x\\head.sco".into(), id: 2, pos: [150.0, 175.0, 0.0], var_parent: Some(1), ..Default::default() });
        t.tile.objects.push(omsi_map::MapObject { file: "Sceneryobjects\\x\\tree.sco".into(), id: 3, pos: [150.0, 152.0, 0.0], ..Default::default() });
        assert_eq!(remove_junctions_inside(&mut doc, DVec2::new(150.0, 150.0), 19.0), 1);
        let ids: Vec<i64> = doc.tiles[&(0, 0)].tile.objects.iter().map(|o| o.id).collect();
        assert_eq!(ids, vec![3]);
    }
}
