//! Where a preset goes down: turned round its middle, a free end of its splines caught by a
//! road end it comes near (moved and turned onto it, at its height), and once it is down its
//! free ends linked to the road ends they meet, so traffic runs on through.

use std::collections::{BTreeSet, HashSet};

use glam::{DVec2, DVec3};
use omsi_geometry::SplineCurve;
use omsi_map::Tile;

use crate::doc::{tile_of, tile_origin, Document, TileKey};
use crate::roads;
use crate::selection::turn_point;

/// How far a preset's free end is caught by a road end (m).
pub const REACH: f64 = 5.0;
/// How far off facing a road end a preset's end may be and still be turned onto it (degrees).
pub const MAX_TURN: f64 = 35.0;
/// Ends this near each other (m), facing each other within `LINK_TURN`, are linked.
pub const LINK_GAP: f64 = 0.3;
pub const LINK_TURN: f64 = 12.0;

/// The plan's extent of what a tile holds: its objects' places and its splines' lines.
pub fn extent(t: &Tile) -> (DVec2, DVec2) {
    let mut lo = DVec2::splat(f64::INFINITY);
    let mut hi = DVec2::splat(f64::NEG_INFINITY);
    let mut add = |p: DVec2| {
        lo = lo.min(p);
        hi = hi.max(p);
    };
    for o in &t.objects {
        add(DVec2::new(o.pos[0], o.pos[1]));
    }
    for s in t.splines.iter().filter(|s| !s.deleted) {
        let c = SplineCurve::from_map(s, DVec2::ZERO);
        let n = (s.length / 5.0).ceil().clamp(1.0, 200.0) as usize;
        for i in 0..=n {
            add(c.point_at(s.length * i as f64 / n as f64).truncate());
        }
    }
    if lo.x > hi.x {
        return (DVec2::ZERO, DVec2::ZERO);
    }
    (lo, hi)
}

/// How far from its middle (0, 0) a preset reaches.
pub fn radius(t: &Tile) -> f64 {
    let (lo, hi) = extent(t);
    lo.length().max(hi.length()).max(DVec2::new(lo.x, hi.y).length()).max(DVec2::new(hi.x, lo.y).length())
}

/// The tile turned `deg` (clockwise, as headings run) round (0, 0). Rows of objects and what
/// hangs on things keep to what carries them.
pub fn turned(t: &Tile, deg: f64) -> Tile {
    let mut t = t.clone();
    if deg.abs() < 1e-12 {
        return t;
    }
    for o in &mut t.objects {
        let p = turn_point(DVec2::new(o.pos[0], o.pos[1]), DVec2::ZERO, deg);
        o.pos[0] = p.x;
        o.pos[1] = p.y;
        o.rot[0] = roads::norm_deg(o.rot[0] + deg);
    }
    for s in &mut t.splines {
        let p = turn_point(DVec2::new(s.pos[0], s.pos[1]), DVec2::ZERO, deg);
        s.pos[0] = p.x;
        s.pos[1] = p.y;
        s.heading = roads::norm_deg(s.heading + deg);
    }
    t
}

/// The links of a tile's splines to splines it does not hold let go (they were to the map the
/// selection was copied from).
pub fn own_links_only(t: &mut Tile) {
    let ids: HashSet<i64> = t.splines.iter().filter(|s| !s.deleted).map(|s| s.id).collect();
    for s in &mut t.splines {
        if !ids.contains(&s.prev_id) {
            s.prev_id = 0;
        }
        if !ids.contains(&s.next_id) {
            s.next_id = 0;
        }
    }
}

/// An end of a spline: where it is, the way out of it (a heading), its spline's index in the
/// tile and whether it is that spline's far end.
#[derive(Debug, Clone, PartialEq)]
pub struct End {
    pub pos: DVec3,
    pub out: f64,
    pub index: usize,
    pub at_end: bool,
}

/// The ends of a tile's splines that go on into nothing in it, in the tile's own frame.
pub fn free_ends(t: &Tile) -> Vec<End> {
    let ids: HashSet<i64> = t.splines.iter().filter(|s| !s.deleted).map(|s| s.id).collect();
    let mut out = Vec::new();
    for (i, s) in t.splines.iter().enumerate().filter(|(_, s)| !s.deleted) {
        let c = SplineCurve::from_map(s, DVec2::ZERO);
        if s.prev_id == 0 || !ids.contains(&s.prev_id) {
            out.push(End { pos: c.point_at(0.0), out: roads::norm_deg(s.heading + 180.0), index: i, at_end: false });
        }
        if s.next_id == 0 || !ids.contains(&s.next_id) {
            out.push(End { pos: c.end_point(), out: roads::norm_deg(c.heading_at(s.length)), index: i, at_end: true });
        }
    }
    out
}

/// Two headings' difference, -180..180.
fn diff(a: f64, b: f64) -> f64 {
    (a - b + 540.0).rem_euclid(360.0) - 180.0
}

/// Where a preset stands: its middle (a ground point, or the height its caught end needs) and
/// how far it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub at: DVec3,
    pub turn: f64,
    /// The road end one of its ends was caught by.
    pub caught: Option<DVec3>,
}

/// The pose that brings a free end of the preset (`ends`, in its own frame, unturned) onto
/// the nearest end of the map's (`catches`: where each is, the way out of it) when, with the
/// preset's middle at `at` and turned `turn`, one comes within `REACH` of it facing into it
/// within `MAX_TURN`. The preset is then turned so the two face each other exactly, moved so
/// they meet, and raised to the road end's height.
pub fn catch(ends: &[End], at: DVec2, turn: f64, catches: &[(DVec3, f64)]) -> Option<Pose> {
    let mut best: Option<(f64, Pose)> = None;
    for e in ends {
        let p = at + turn_point(e.pos.truncate(), DVec2::ZERO, turn);
        let out = e.out + turn;
        for (q, q_out) in catches {
            let d = (p - q.truncate()).length();
            // (facing into it: the ways out of the two ends opposite each other)
            let off = diff(roads::norm_deg(q_out + 180.0), out);
            if d > REACH || off.abs() > MAX_TURN || best.is_some_and(|b| d >= b.0) {
                continue;
            }
            let turn2 = roads::norm_deg(turn + off);
            let middle = q.truncate() - turn_point(e.pos.truncate(), DVec2::ZERO, turn2);
            best = Some((d, Pose { at: DVec3::new(middle.x, middle.y, q.z - e.pos.z), turn: turn2, caught: Some(*q) }));
        }
    }
    best.map(|b| b.1)
}

/// The free ends of the map's splines within `within` m of `p` (leaving out `own`): where each
/// is, the way out of it, and which it is (tile, IDCode, its far end).
pub fn map_free_ends(doc: &Document, p: DVec2, within: f64, own: &BTreeSet<i64>) -> Vec<(DVec3, f64, TileKey, i64, bool)> {
    let mut out = Vec::new();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        if !roads::tile_near(org, crate::doc::tile_size(), p, within) {
            continue;
        }
        for s in t.tile.splines.iter().filter(|s| !s.deleted && (s.prev_id == 0 || s.next_id == 0) && !own.contains(&s.id)) {
            if !roads::can_reach(DVec2::new(org.x + s.pos[0], org.y + s.pos[1]), s.length, p, within) {
                continue;
            }
            let c = SplineCurve::from_map(s, org);
            if s.prev_id == 0 {
                let q = c.point_at(0.0);
                if (q.truncate() - p).length() <= within {
                    out.push((q, roads::norm_deg(s.heading + 180.0), *k, s.id, false));
                }
            }
            if s.next_id == 0 {
                let q = c.end_point();
                if (q.truncate() - p).length() <= within {
                    out.push((q, roads::norm_deg(c.heading_at(s.length)), *k, s.id, true));
                }
            }
        }
    }
    out
}

/// Link the free ends of the splines just put down (`placed`) to the free ends of the map's
/// splines they meet: within `LINK_GAP`, facing each other within `LINK_TURN`, about level.
/// Each end is linked once. History keeps the tiles changed. How many joints.
pub fn link_free_ends(doc: &mut Document, hist: &mut crate::history::History, placed: &[(TileKey, i64)]) -> usize {
    let own: BTreeSet<i64> = placed.iter().map(|p| p.1).collect();
    // (each joint: this end and the map's, each a spline and whether it is its far end)
    type EndOf = (TileKey, i64, bool);
    let mut joints: Vec<(EndOf, EndOf)> = Vec::new();
    let mut used: HashSet<(i64, bool)> = HashSet::new();
    for (k, id) in placed {
        let Some(s) = doc.spline(*k, *id) else { continue };
        let c = SplineCurve::from_map(s, tile_origin(*k));
        let mut ends = Vec::new();
        if s.prev_id == 0 {
            ends.push((c.point_at(0.0), roads::norm_deg(s.heading + 180.0), false));
        }
        if s.next_id == 0 {
            ends.push((c.end_point(), roads::norm_deg(c.heading_at(s.length)), true));
        }
        for (p, out, at_end) in ends {
            let found = map_free_ends(doc, p.truncate(), LINK_GAP, &own)
                .into_iter()
                .filter(|(q, q_out, _, oid, oend)| !used.contains(&(*oid, *oend)) && (q.z - p.z).abs() < 1.0 && diff(roads::norm_deg(q_out + 180.0), out).abs() <= LINK_TURN)
                .min_by(|a, b| (a.0 - p).length().total_cmp(&(b.0 - p).length()));
            if let Some((_, _, ok, oid, oend)) = found {
                used.insert((oid, oend));
                joints.push(((*k, *id, at_end), (ok, oid, oend)));
            }
        }
    }
    for ((k, id, at_end), (ok, oid, oend)) in &joints {
        for (tk, sid, end, other) in [(*k, *id, *at_end, *oid), (*ok, *oid, *oend, *id)] {
            hist.touch_tile(doc, tk);
            let Some(t) = doc.tiles.get_mut(&tk) else { continue };
            if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == sid && !s.deleted) {
                if end {
                    s.next_id = other;
                } else {
                    s.prev_id = other;
                }
            }
            t.touch_content();
        }
    }
    joints.len()
}

/// The tile a preset's middle at `at` puts each of its things in (None: off the map), and
/// whether any of it lands on the map at all.
pub fn lands(doc: &Document, t: &Tile, at: DVec2) -> bool {
    t.objects.iter().map(|o| DVec2::new(o.pos[0], o.pos[1])).chain(t.splines.iter().filter(|s| !s.deleted).map(|s| DVec2::new(s.pos[0], s.pos[1]))).any(|p| doc.tiles.contains_key(&tile_of(at + p)))
}

