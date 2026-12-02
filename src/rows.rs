//! Objects along a road: lamps, trees, bollards, posts put down every so many metres beside
//! a road or a chain of them, as OMSI's own spline attachments (`[splineAttachement]` rows),
//! so they follow the road and stay editable as a row.

use omsi_map::SplineAttachment;

use crate::doc::{Document, Sel, TileKey};

/// How a row is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowParams {
    /// Between two objects (m).
    pub interval: f64,
    /// Beside the road's centre line, right of the way it is laid (m).
    pub offset: f64,
    /// A second row on the other side, turned round.
    pub both: bool,
    /// That second row half an interval on: the objects take turns, one on each side.
    pub stagger: bool,
    /// Kept free at the start and the end (m).
    pub margin_start: f64,
    pub margin_end: f64,
    /// Above the road (m).
    pub height: f64,
    /// The objects' own heading against the road's (degrees).
    pub turn: f64,
    /// Lean with the road's gradient and cant.
    pub tilt: bool,
}

impl Default for RowParams {
    fn default() -> Self {
        RowParams { interval: 25.0, offset: 6.0, both: false, stagger: false, margin_start: 5.0, margin_end: 5.0, height: 0.0, turn: 0.0, tilt: false }
    }
}

/// One spline of a chain in the order it is walked: whether it is walked against its own
/// direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub key: TileKey,
    pub id: i64,
    pub reversed: bool,
    pub length: f64,
}

/// The selected splines as chains (each in the order its links run, from one end); splines
/// not linked to the others make chains of their own.
pub fn chains(doc: &Document, sels: &[Sel]) -> Vec<Vec<Step>> {
    let set: Vec<(TileKey, i64)> = sels.iter().filter_map(|s| if let Sel::Spline(k, id) = s { doc.spline(*k, *id).map(|_| (*k, *id)) } else { None }).collect();
    let ids: Vec<i64> = set.iter().map(|s| s.1).collect();
    let inside = |id: i64| id != 0 && ids.contains(&id);
    let mut seen: Vec<i64> = Vec::new();
    let mut out = Vec::new();
    // (from a spline with no selected neighbour on one side first; a ring from anywhere)
    // (and rather from a chain's start, so it is walked the way it is laid)
    let mut starts: Vec<(TileKey, i64)> = set.iter().copied().filter(|(k, id)| doc.spline(*k, *id).map(|s| !inside(s.prev_id)).unwrap_or(false)).collect();
    starts.extend(set.iter().copied().filter(|(k, id)| doc.spline(*k, *id).map(|s| !inside(s.next_id)).unwrap_or(false)));
    starts.extend(set.iter().copied());
    for (k, id) in starts {
        if seen.contains(&id) {
            continue;
        }
        let s = doc.spline(k, id).unwrap();
        // walked from the end that has nothing selected beyond it
        let reversed = inside(s.prev_id) && !inside(s.next_id);
        let mut chain = vec![Step { key: k, id, reversed, length: s.length }];
        seen.push(id);
        let mut cur = (id, reversed);
        loop {
            let c = doc.find_spline(cur.0).unwrap().1;
            let next = if cur.1 { c.prev_id } else { c.next_id };
            if !inside(next) || seen.contains(&next) {
                break;
            }
            let Some((nk, n)) = doc.find_spline(next) else { break };
            let rev = n.next_id == cur.0 && n.prev_id != cur.0;
            chain.push(Step { key: nk, id: n.id, reversed: rev, length: n.length });
            seen.push(n.id);
            cur = (n.id, rev);
        }
        out.push(chain);
    }
    out
}

/// The rows for objects every `p.interval` along a chain: (tile, spline, the row; its
/// `spline_index` and `id` are the caller's).
pub fn plan(doc: &Document, chain: &[Step], file: &str, p: &RowParams) -> Vec<(TileKey, i64, SplineAttachment)> {
    let mut out = side(doc, chain, file, p, p.margin_start.max(0.0), 1.0);
    if p.both && p.offset.abs() > 1e-6 {
        let shift = if p.stagger { p.interval.max(0.5) / 2.0 } else { 0.0 };
        let other = side(doc, chain, file, p, p.margin_start.max(0.0) + shift, -1.0);
        // (each spline's two rows one after the other)
        let mut merged = Vec::with_capacity(out.len() + other.len());
        for st in chain {
            merged.extend(out.iter().chain(&other).filter(|r| r.0 == st.key && r.1 == st.id).cloned());
        }
        out = merged;
    }
    out
}

/// How many objects planned rows stand for.
pub fn objects_in(rows: &[(TileKey, i64, SplineAttachment)]) -> usize {
    rows.iter().map(|(_, _, a)| if a.interval > 0.0 { (a.range.max(0.0) / a.interval + 1e-6).floor() as usize + 1 } else { 1 }).sum()
}

/// The rows of one side of the road (`sign` 1: the side `p.offset` says, -1: the other,
/// turned round), the first object `first` along the chain.
fn side(doc: &Document, chain: &[Step], file: &str, p: &RowParams, first: f64, sign: f64) -> Vec<(TileKey, i64, SplineAttachment)> {
    let total: f64 = chain.iter().map(|s| s.length).sum();
    let interval = p.interval.max(0.5);
    let last = total - p.margin_end.max(0.0);
    let mut out = Vec::new();
    if last < first {
        return out;
    }
    let mut a = 0.0;
    for (i, st) in chain.iter().enumerate() {
        let b = a + st.length;
        let end_here = i + 1 == chain.len();
        // the places along the chain that fall on this spline
        let j0 = ((a - first) / interval - 1e-9).ceil().max(0.0) as i64;
        let mut local: Vec<f64> = Vec::new();
        let mut j = j0;
        loop {
            let g = first + j as f64 * interval;
            if g > last + 1e-9 || g > b + 1e-9 || (!end_here && g >= b - 1e-9) {
                break;
            }
            if g >= a - 1e-9 {
                local.push(if st.reversed { b - g } else { g - a }.clamp(0.0, st.length));
            }
            j += 1;
        }
        a = b;
        if local.is_empty() {
            continue;
        }
        local.sort_by(|x, y| x.total_cmp(y));
        let Some(s) = doc.spline(st.key, st.id) else { continue };
        let chain_offset = row_chain_offset(doc, st.key, s);
        let range = (local.len() - 1) as f64 * interval;
        // (right of the way walked is left of a spline walked backwards)
        let (x, turn) = if st.reversed { (-p.offset, p.turn + 180.0) } else { (p.offset, p.turn) };
        let (x, turn) = if sign < 0.0 { (-x, turn + 180.0) } else { (x, turn) };
        out.push((
            st.key,
            st.id,
            SplineAttachment {
                file: file.to_string(),
                spline_index: -1,
                offset: [x, p.height, chain_offset + local[0]],
                rot: [crate::roads::norm_deg(turn), 0.0, 0.0],
                interval,
                range,
                tilt: p.tilt,
                ..Default::default()
            },
        ));
    }
    out
}

/// How far the start of spline `s` lies along its chain as the game's check of a row record
/// reads it: the `prev` links of its own tile's splines (`omsi-world`'s `tile_chain_offset`).
/// A record whose start is less than that is not drawn at all (by Omsi.exe or here).
fn tile_chain_offset(doc: &Document, k: TileKey, s: &omsi_map::MapSpline) -> f64 {
    let Some(t) = doc.tiles.get(&k) else { return 0.0 };
    let splines = &t.tile.splines;
    let (mut prev, mut total) = (s.prev_id, 0.0);
    let mut seen = vec![s.id];
    while prev != 0 && !seen.contains(&prev) && seen.len() <= 500 {
        let Some(p) = splines.iter().find(|q| q.id == prev) else { break };
        seen.push(prev);
        total += p.length.max(0.0);
        prev = p.prev_id;
    }
    total
}

/// The chain distance a new row on spline `s` counts from: its own, or - where that is less
/// than the distance its tile's links give, as on a road another road was drawn into the start
/// of after it was laid - that distance, which [`chain_repairs`] gives the spline (counted
/// from its own, every row put on it there would be refused by the game, #155).
fn row_chain_offset(doc: &Document, k: TileKey, s: &omsi_map::MapSpline) -> f64 {
    crate::place::chain_offset_of(doc, s).max(tile_chain_offset(doc, k, s))
}

/// The splines of `chains` whose own chain distance is too short for a row on them to be drawn
/// (see [`row_chain_offset`]): (tile, spline, the distance to give it).
pub fn chain_repairs(doc: &Document, chains: &[Vec<Step>]) -> Vec<(TileKey, i64, f64)> {
    let mut out = Vec::new();
    for st in chains.iter().flatten() {
        if let Some(to) = chain_repair(doc, st.key, st.id) {
            out.push((st.key, st.id, to));
        }
    }
    out
}

/// The chain distance spline `id` should have for rows on it to be drawn, where its own is
/// less than the one its tile's links give (see [`row_chain_offset`]).
pub fn chain_repair(doc: &Document, k: TileKey, id: i64) -> Option<f64> {
    let s = doc.spline(k, id)?;
    let walked = tile_chain_offset(doc, k, s);
    (crate::place::chain_offset_of(doc, s) < walked - 1e-6).then_some(walked)
}

/// Give spline `id` the chain distance `to`, its rows moved along with it so that each counts
/// from the same place on the spline.
pub fn set_chain_offset(doc: &mut Document, k: TileKey, id: i64, to: f64) {
    let Some(s) = doc.spline(k, id) else { return };
    let delta = to - crate::place::chain_offset_of(doc, s);
    let Some(t) = doc.tiles.get_mut(&k) else { return };
    let Some(idx) = t.tile.splines.iter().position(|s| s.id == id && !s.deleted) else { return };
    t.tile.splines[idx].map_chain_offset = Some(to);
    for a in t.tile.spline_attachments.iter_mut().filter(|a| a.spline_index == idx as i32) {
        a.offset[2] += delta;
    }
    t.touch_content();
}

/// A road `(k, id)` that another road was just drawn into the start of, the spline it now
/// follows being `before`: its splines on along its links whose own chain distance is less
/// than the one the new road carries on to, with that distance - the game counts the rows
/// on them from there, and given none a row put on them later would be refused (#155).
pub fn chain_carried_on(doc: &Document, before: (TileKey, i64), k: TileKey, id: i64) -> Vec<(TileKey, i64, f64)> {
    let mut out = Vec::new();
    let Some(b) = doc.spline(before.0, before.1) else { return out };
    let mut need = crate::place::chain_offset_of(doc, b) + b.length;
    let (mut prev, mut cur) = (before.1, (k, id));
    let mut seen = vec![before.1];
    while let Some(s) = doc.spline(cur.0, cur.1) {
        // (walked on the way it is laid only: a spline turned round counts from its other end)
        if s.prev_id != prev || seen.contains(&s.id) || seen.len() > 500 || crate::place::chain_offset_of(doc, s) >= need - 1e-6 {
            break;
        }
        out.push((cur.0, s.id, need));
        seen.push(s.id);
        need += s.length;
        prev = s.id;
        let Some((nk, n)) = doc.find_spline(s.next_id) else { break };
        cur = (nk, n.id);
    }
    out
}

/// Put planned rows on the map with new IDCodes. Returns how many rows were added.
pub fn add(doc: &mut Document, rows: Vec<(TileKey, i64, SplineAttachment)>) -> usize {
    let mut n = 0;
    for (k, id, mut r) in rows {
        let new = doc.new_id();
        let Some(t) = doc.tiles.get_mut(&k) else { continue };
        let Some(idx) = t.tile.splines.iter().position(|s| s.id == id && !s.deleted) else { continue };
        r.id = new;
        r.spline_index = idx as i32;
        t.tile.spline_attachments.push(r);
        t.touch_content();
        n += 1;
    }
    n
}

/// The rows on a spline: their places in the tile's list.
pub fn rows_on(doc: &Document, k: TileKey, id: i64) -> Vec<usize> {
    let Some(t) = doc.tiles.get(&k) else { return Vec::new() };
    let Some(idx) = t.tile.splines.iter().position(|s| s.id == id && !s.deleted) else { return Vec::new() };
    t.tile.spline_attachments.iter().enumerate().filter(|(_, a)| a.spline_index == idx as i32).map(|(i, _)| i).collect()
}

/// Take a row away, with whatever hangs on its objects.
pub fn remove(doc: &mut Document, k: TileKey, row: usize) {
    let Some(t) = doc.tiles.get_mut(&k) else { return };
    if row >= t.tile.spline_attachments.len() {
        return;
    }
    let a = t.tile.spline_attachments.remove(row);
    let mut gone = vec![a.id];
    let mut i = 0;
    while i < gone.len() {
        let p = gone[i];
        gone.extend(t.tile.attach_objects.iter().filter(|o| o.parent_id == Some(p)).map(|o| o.id));
        i += 1;
    }
    t.tile.attach_objects.retain(|o| !gone.contains(&o.id));
    t.touch_content();
}

/// A new interval for a row: it reaches as far as it did.
pub fn set_interval(a: &mut SplineAttachment, interval: f64) {
    let interval = interval.max(0.5);
    let reach = a.range.max(0.0);
    a.range = (reach / interval + 1e-6).floor() * interval;
    a.interval = interval;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::tile_origin;
    use crate::selection::tests::{add_spline, flat_map};
    use glam::DVec2;

    /// Where the objects of every row on the map stand (world, x and y).
    fn placed(doc: &Document) -> Vec<DVec2> {
        let mut v = Vec::new();
        let rows = crate::place::row_index(doc);
        for (k, t) in &doc.tiles {
            for a in &t.tile.spline_attachments {
                v.extend(crate::place::row_objects(a, &t.tile.splines, tile_origin(*k), &rows).iter().map(|o| o.pose.pos.truncate()));
            }
        }
        v.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        v
    }

    #[test]
    fn a_row_runs_on_evenly_along_a_chain_walked_either_way() {
        let mut doc = flat_map(1);
        // north from (100, 0): 1 forwards, 2 laid backwards (it ends where 1 ends), 3 forwards
        add_spline(&mut doc, (0, 0), 1, 100.0, 0.0, 0.0, 30.0, 0, 2);
        add_spline(&mut doc, (0, 0), 2, 100.0, 70.0, 180.0, 40.0, 3, 1);
        add_spline(&mut doc, (0, 0), 3, 100.0, 70.0, 0.0, 30.0, 2, 0);
        let sels = [Sel::Spline((0, 0), 3), Sel::Spline((0, 0), 1), Sel::Spline((0, 0), 2)];
        let ch = chains(&doc, &sels);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].iter().map(|s| (s.id, s.reversed)).collect::<Vec<_>>(), vec![(1, false), (2, true), (3, false)]);
        let p = RowParams { interval: 10.0, offset: 5.0, margin_start: 5.0, margin_end: 5.0, ..Default::default() };
        let rows = plan(&doc, &ch[0], "lamp.sco", &p);
        assert_eq!(add(&mut doc, rows), 3);
        let got = placed(&doc);
        // every 10 m from 5 to 95, all 5 m to the east (right of the way north)
        assert_eq!(got.len(), 10, "{got:?}");
        for (i, q) in got.iter().enumerate() {
            assert!((q.y - (5.0 + 10.0 * i as f64)).abs() < 1e-6 && (q.x - 105.0).abs() < 1e-6, "{i}: {q:?}");
        }
    }

    #[test]
    fn both_sides_and_removing_a_row() {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 1, 100.0, 0.0, 0.0, 40.0, 0, 0);
        let ch = chains(&doc, &[Sel::Spline((0, 0), 1)]);
        let p = RowParams { interval: 20.0, offset: 4.0, both: true, margin_start: 0.0, margin_end: 0.0, ..Default::default() };
        let rows = plan(&doc, &ch[0], "tree.sco", &p);
        add(&mut doc, rows);
        let got = placed(&doc);
        assert_eq!(got.len(), 6);
        assert!(got.iter().filter(|q| (q.x - 96.0).abs() < 1e-6).count() == 3);
        let rows = rows_on(&doc, (0, 0), 1);
        assert_eq!(rows.len(), 2);
        remove(&mut doc, (0, 0), rows[1]);
        assert_eq!(placed(&doc).len(), 3);
    }

    /// A road drawn into the start of a road laid before it: that road's splines keep the
    /// chain distances they were drawn with (from 0), while their tile's links now say they lie
    /// further along. Every object of the row still stands, and a row put on such a spline
    /// before, which the game refused, comes back where it was meant to stand (#155).
    #[test]
    fn a_row_stands_whole_on_a_road_another_was_drawn_into() {
        let mut doc = flat_map(1);
        // north from (100, 0): 1 and 2 drawn first (chain 0 and 40), 3 and 4 later from 0,
        // then 2 linked on into 3
        add_spline(&mut doc, (0, 0), 1, 100.0, 0.0, 0.0, 40.0, 0, 2);
        add_spline(&mut doc, (0, 0), 2, 100.0, 40.0, 0.0, 40.0, 1, 3);
        add_spline(&mut doc, (0, 0), 3, 100.0, 80.0, 0.0, 40.0, 2, 4);
        add_spline(&mut doc, (0, 0), 4, 100.0, 120.0, 0.0, 40.0, 3, 0);
        for (i, c) in [0.0, 40.0, 0.0, 40.0].into_iter().enumerate() {
            doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[i].map_chain_offset = Some(c);
        }
        // (a post put on spline 4 before, 5 m along it: refused, its start less than 120)
        let old = SplineAttachment { file: "post.sco".into(), id: 90, spline_index: 3, offset: [0.0, 0.0, 45.0], interval: 0.0, range: 0.0, ..Default::default() };
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(old);
        assert!(placed(&doc).is_empty());
        let sels: Vec<Sel> = (1..=4).map(|id| Sel::Spline((0, 0), id)).collect();
        let ch = chains(&doc, &sels);
        let fix = chain_repairs(&doc, &ch);
        assert_eq!(fix.iter().map(|f| (f.1, f.2)).collect::<Vec<_>>(), vec![(3, 80.0), (4, 120.0)]);
        // (the rows are planned before the splines are given their distances, as the editor does)
        let p = RowParams { interval: 10.0, offset: 5.0, margin_start: 5.0, margin_end: 5.0, ..Default::default() };
        let rows = plan(&doc, &ch[0], "lamp.sco", &p);
        for (k, id, to) in fix {
            set_chain_offset(&mut doc, k, id, to);
        }
        assert!(chain_repairs(&doc, &ch).is_empty());
        let back = placed(&doc);
        assert!(back.len() == 1 && (back[0].y - 125.0).abs() < 1e-6, "{back:?}");
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.clear();
        assert_eq!(add(&mut doc, rows), 4);
        let got = placed(&doc);
        assert_eq!(got.len(), 16, "every 10 m from 5 to 155: {got:?}");
        for (i, q) in got.iter().enumerate() {
            assert!((q.y - (5.0 + 10.0 * i as f64)).abs() < 1e-6 && (q.x - 105.0).abs() < 1e-6, "{i}: {q:?}");
        }
    }

    /// A road drawn into the start of one laid before: that road's chain goes on from the new
    /// one's, as far as it counted less.
    #[test]
    fn a_road_drawn_into_another_carries_its_chain_on() {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 1, 100.0, 0.0, 0.0, 40.0, 0, 3);
        add_spline(&mut doc, (0, 0), 3, 100.0, 40.0, 0.0, 30.0, 1, 4);
        add_spline(&mut doc, (0, 0), 4, 100.0, 70.0, 0.0, 30.0, 3, 0);
        for (i, c) in [10.0, 0.0, 30.0].into_iter().enumerate() {
            doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[i].map_chain_offset = Some(c);
        }
        assert_eq!(chain_carried_on(&doc, ((0, 0), 1), (0, 0), 3), vec![((0, 0), 3, 50.0), ((0, 0), 4, 80.0)]);
        // (one that already counts on from further along is left)
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[1].map_chain_offset = Some(60.0);
        assert!(chain_carried_on(&doc, ((0, 0), 1), (0, 0), 3).is_empty());
    }

    /// Staggered, the row on the far side stands half an interval on: one object on each side
    /// in turn, every 10 m on either, across the joint of two splines.
    #[test]
    fn a_staggered_row_takes_turns_side_to_side() {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 1, 100.0, 0.0, 0.0, 30.0, 0, 2);
        add_spline(&mut doc, (0, 0), 2, 100.0, 30.0, 0.0, 30.0, 1, 0);
        let ch = chains(&doc, &[Sel::Spline((0, 0), 1), Sel::Spline((0, 0), 2)]);
        let p = RowParams { interval: 10.0, offset: 4.0, both: true, stagger: true, margin_start: 0.0, margin_end: 0.0, ..Default::default() };
        let rows = plan(&doc, &ch[0], "lamp.sco", &p);
        let planned = objects_in(&rows);
        add(&mut doc, rows);
        let got = placed(&doc);
        assert_eq!(got.len(), planned);
        // (east every 10 m from 0 to 60, west from 5 to 55)
        let east: Vec<f64> = got.iter().filter(|q| (q.x - 104.0).abs() < 1e-6).map(|q| q.y).collect();
        let west: Vec<f64> = got.iter().filter(|q| (q.x - 96.0).abs() < 1e-6).map(|q| q.y).collect();
        assert_eq!(east.len(), 7, "{got:?}");
        assert_eq!(west.len(), 6, "{got:?}");
        for (i, y) in west.iter().enumerate() {
            assert!((y - (5.0 + 10.0 * i as f64)).abs() < 1e-6, "{west:?}");
        }
    }

    #[test]
    fn a_new_interval_keeps_the_reach() {
        let mut a = SplineAttachment { interval: 10.0, range: 40.0, ..Default::default() };
        set_interval(&mut a, 15.0);
        assert_eq!((a.interval, a.range), (15.0, 30.0));
    }
}
