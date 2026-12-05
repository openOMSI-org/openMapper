//! What the junction editor does to a junction, apart from the screen: what can be picked,
//! and deleting, duplicating, mirroring and moving what is picked, adding lanes and arms.

use std::collections::BTreeSet;

use glam::DVec2;

use crate::cjunction::map::Draft;
use crate::cjunction::{arrow, Arm, Crossing, GateLane, Island, Junction, LinkKey, Way};
use crate::i18n::tr;
use crate::roads;

/// Something of the junction that can be picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Item {
    Arm(u32),
    /// A lane at an arm's stop line (arm, lane).
    Lane(u32, u32),
    /// The corner after an arm (clockwise).
    Corner(u32),
    Crosswalk(u32),
    Stop(u32),
    Island(u32),
    /// A corner of a drawn island.
    IslandPt(u32, usize),
    Crossing(u32),
    Link(LinkKey),
}

pub type Selection = BTreeSet<Item>;

impl Item {
    /// The arm it belongs to, if it does.
    pub fn arm(&self) -> Option<u32> {
        match *self {
            Item::Arm(a) | Item::Lane(a, _) | Item::Corner(a) | Item::Crosswalk(a) | Item::Stop(a) => Some(a),
            _ => None,
        }
    }
}

/// What of a selection is still there.
pub fn valid(j: &Junction, sel: &Selection) -> Selection {
    sel.iter()
        .copied()
        .filter(|it| match *it {
            Item::Arm(a) | Item::Corner(a) | Item::Crosswalk(a) | Item::Stop(a) => j.arm_at(a).is_some(),
            Item::Lane(a, l) => j.arm_at(a).is_some_and(|i| j.arms[i].gate_lanes().iter().any(|g| g.id == l)),
            Item::Island(i) => j.islands.iter().any(|x| x.id == i),
            Item::IslandPt(i, k) => j.islands.iter().any(|x| x.id == i && k < x.pts.len()),
            Item::Crossing(c) => j.crossings.iter().any(|x| x.id == c),
            Item::Link(_) => true,
        })
        .collect()
}

/// Ways through that start or end on an arm, or on one of its lanes, forgotten.
fn forget_links(j: &mut Junction, gone: impl Fn(&(u32, u32)) -> bool) {
    let keep = |k: &LinkKey| !gone(&k.from) && !gone(&k.to);
    j.cut.retain(keep);
    j.added.retain(keep);
    j.bends.retain(|(k, _)| keep(k));
}

/// Delete what is picked: arms (two stay at least), lanes (one stays), islands and their
/// corners (three stay), crossings, ways through (taken away); a corner goes back to round,
/// a crossing or stop line across an arm goes. Gives back what could not go, said.
pub fn delete(d: &mut Draft, sel: &Selection) -> Option<String> {
    let mut said = None;
    let mut pts: Vec<(u32, usize)> = Vec::new();
    for it in sel.iter().rev() {
        let j = &mut d.junction;
        match *it {
            Item::Arm(a) => {
                if j.arms.len() <= 2 {
                    said = Some(tr("A junction keeps two arms at least", "У перекрёстка остаётся хотя бы два въезда").to_string());
                    continue;
                }
                if let Some(i) = j.arm_at(a) {
                    d.remove_arm(i);
                    forget_links(&mut d.junction, |e| e.0 == a);
                }
            }
            Item::Lane(a, l) => {
                let Some(i) = j.arm_at(a) else { continue };
                let lanes = j.arms[i].own_lanes();
                if lanes.len() <= 1 {
                    said = Some(tr("An arm keeps one lane at least", "У въезда остаётся хотя бы одна полоса").to_string());
                    continue;
                }
                lanes.retain(|g| g.id != l);
                forget_links(j, |e| *e == (a, l));
            }
            Item::Corner(a) => {
                if let Some(i) = j.arm_at(a) {
                    let arm = &mut j.arms[i];
                    arm.corner_free = None;
                    arm.slip = None;
                    arm.corner_walk = None;
                }
            }
            Item::Crosswalk(a) => {
                if let Some(i) = j.arm_at(a) {
                    j.arms[i].crosswalk = false;
                }
            }
            Item::Stop(a) => {
                if let Some(i) = j.arm_at(a) {
                    j.arms[i].stop_line = false;
                }
            }
            Item::Island(i) => j.islands.retain(|x| x.id != i),
            Item::IslandPt(i, k) => pts.push((i, k)),
            Item::Crossing(c) => j.crossings.retain(|x| x.id != c),
            Item::Link(k) => {
                if j.added.contains(&k) {
                    j.added.retain(|x| *x != k);
                } else if !j.cut.contains(&k) {
                    j.cut.push(k);
                }
                j.bends.retain(|(x, _)| *x != k);
            }
        }
    }
    // (an island's corners, the last first so the others keep their places)
    pts.sort();
    for (i, k) in pts.into_iter().rev() {
        if let Some(isl) = d.junction.islands.iter_mut().find(|x| x.id == i) {
            if isl.pts.len() > 3 {
                isl.pts.remove(k);
            } else {
                said = Some(tr("An island keeps three corners at least: delete the island instead", "У островка остаётся хотя бы три угла: удалите островок целиком").to_string());
            }
        }
    }
    said
}

/// A lane beside lane `l` of arm `a`, the same way and width, on its `left` (looking out
/// along the arm) or right; the lanes further that way move over to make room. Gives back
/// the new lane's name.
pub fn add_lane(j: &mut Junction, a: u32, l: u32, left: bool) -> Option<u32> {
    let i = j.arm_at(a)?;
    let arm = &mut j.arms[i];
    let id = arm.new_lane_id();
    let lanes = arm.own_lanes();
    let k = lanes.iter().position(|g| g.id == l)?;
    let base = lanes[k].clone();
    let w = base.width;
    let s = if left { -1.0 } else { 1.0 };
    for g in lanes.iter_mut() {
        if (g.x - base.x) * s > 1e-6 {
            g.x += s * w;
        }
    }
    lanes.push(GateLane { id, x: base.x + s * w, width: w, way: base.way, arrows: None, kind: base.kind });
    lanes.sort_by(|p, q| p.x.total_cmp(&q.x));
    Some(id)
}

/// The side a new lane of a lane's way goes on: away from the lanes the other way.
pub fn outward_left(arm: &Arm, l: u32) -> bool {
    let lanes = arm.gate_lanes();
    let Some(me) = lanes.iter().find(|g| g.id == l) else { return true };
    let others: Vec<f64> = lanes.iter().filter(|g| g.way != me.way).map(|g| g.x).collect();
    if others.is_empty() {
        return me.x < 0.0;
    }
    me.x < others.iter().sum::<f64>() / others.len() as f64
}

/// A turn lane for arm `a`: one more lane in, by the middle (turning across: the lanes in
/// move over toward the kerb to make room) or by the kerb. The roadway widens to it over the
/// arm's taper. Gives back the new lane's name.
pub fn add_turn_lane(j: &mut Junction, a: u32, by_kerb: bool) -> Option<u32> {
    let i = j.arm_at(a)?;
    let (kerb_turn, across) = if j.left_hand { (arrow::LEFT, arrow::RIGHT) } else { (arrow::RIGHT, arrow::LEFT) };
    let arm = &mut j.arms[i];
    let id = arm.new_lane_id();
    let lanes = arm.own_lanes();
    let outs: Vec<f64> = lanes.iter().filter(|g| g.way == Way::Out).map(|g| g.x).collect();
    let ins: Vec<usize> = (0..lanes.len()).filter(|k| lanes[*k].way == Way::In).collect();
    let mid = if outs.is_empty() { 0.0 } else { outs.iter().sum::<f64>() / outs.len() as f64 };
    let far = |k: &usize| (lanes[*k].x - mid).abs();
    let base = if by_kerb { ins.iter().copied().max_by(|p, q| far(p).total_cmp(&far(q)))? } else { ins.iter().copied().min_by(|p, q| far(p).total_cmp(&far(q)))? };
    let (bx, w) = (lanes[base].x, lanes[base].width);
    // (toward the kerb: away from the lanes out)
    let kerb = if bx < mid { -1.0 } else { 1.0 };
    let x = if by_kerb {
        bx + kerb * w
    } else {
        for k in &ins {
            lanes[*k].x += kerb * w;
        }
        bx
    };
    lanes.push(GateLane { id, x, width: w, way: Way::In, arrows: Some(if by_kerb { kerb_turn } else { across }), ..Default::default() });
    lanes.sort_by(|p, q| p.x.total_cmp(&q.x));
    // (the lanes that were there give up that turn)
    let turn = if by_kerb { kerb_turn } else { across };
    for g in lanes.iter_mut().filter(|g| g.way == Way::In && g.id != id) {
        if let Some(b) = g.arrows {
            g.arrows = Some(b & !turn).filter(|b| *b != 0);
        }
    }
    Some(id)
}

/// Copies of what is picked: islands and crossings a little aside, lanes beside their own,
/// arms halfway round the widest gap next to them. Gives back the copies.
pub fn duplicate(d: &mut Draft, sel: &Selection) -> Selection {
    let mut out = Selection::new();
    let off = DVec2::new(2.0, -2.0);
    for it in sel {
        match *it {
            Item::Island(i) => {
                if let Some(mut isl) = d.junction.islands.iter().find(|x| x.id == i).cloned() {
                    isl.id = d.junction.new_id();
                    isl.pts.iter_mut().for_each(|p| *p += off);
                    out.insert(Item::Island(isl.id));
                    d.junction.islands.push(isl);
                }
            }
            Item::Crossing(c) => {
                if let Some(mut x) = d.junction.crossings.iter().find(|x| x.id == c).cloned() {
                    x.id = d.junction.new_id();
                    x.a += off;
                    x.b += off;
                    out.insert(Item::Crossing(x.id));
                    d.junction.crossings.push(x);
                }
            }
            Item::Lane(a, l) => {
                let Some(i) = d.junction.arm_at(a) else { continue };
                let left = outward_left(&d.junction.arms[i], l);
                if let Some(id) = add_lane(&mut d.junction, a, l, left) {
                    out.insert(Item::Lane(a, id));
                }
            }
            Item::Arm(a) => {
                let Some(i) = d.junction.arm_at(a) else { continue };
                let n = d.junction.arms.len();
                let me = &d.junction.arms[i];
                // (into the wider of the gaps either side)
                let after = roads::norm_deg(d.junction.arms[(i + 1) % n].heading - me.heading);
                let before = roads::norm_deg(me.heading - d.junction.arms[(i + n - 1) % n].heading);
                let (after, before) = (if after == 0.0 { 360.0 } else { after }, if before == 0.0 { 360.0 } else { before });
                let heading = if after >= before { me.heading + after / 2.0 } else { me.heading - before / 2.0 };
                let mut copy = Arm { id: 0, heading: roads::norm_deg(heading), shift: 0.0, length: None, ..me.clone() };
                copy.corner_free = None;
                copy.id = d.junction.new_id();
                let id = copy.id;
                d.junction.arms.push(copy);
                d.links.push(None);
                d.sort();
                out.insert(Item::Arm(id));
            }
            _ => {}
        }
    }
    out
}

/// Mirror what is picked: islands and crossings about the upright line through their middle;
/// with arms picked (or nothing), the whole junction east to west, each road's lanes kept
/// the way traffic keeps. Gives back why it could not, said.
pub fn mirror(d: &mut Draft, sel: &Selection) -> Option<String> {
    let parts = sel.iter().any(|i| matches!(i, Item::Island(_) | Item::IslandPt(..) | Item::Crossing(_)));
    let j = &mut d.junction;
    if parts {
        let mut pts: Vec<DVec2> = Vec::new();
        for it in sel {
            match *it {
                Item::Island(i) | Item::IslandPt(i, _) => pts.extend(j.islands.iter().filter(|x| x.id == i).flat_map(|x| x.pts.iter().copied())),
                Item::Crossing(c) => pts.extend(j.crossings.iter().filter(|x| x.id == c).flat_map(|x| [x.a, x.b])),
                _ => {}
            }
        }
        let (lo, hi) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.x), h.max(p.x)));
        let cx = (lo + hi) / 2.0;
        let flip = |p: &mut DVec2| p.x = 2.0 * cx - p.x;
        for it in sel {
            match *it {
                Item::Island(i) => j.islands.iter_mut().filter(|x| x.id == i).for_each(|x| x.pts.iter_mut().for_each(flip)),
                Item::Crossing(c) => j.crossings.iter_mut().filter(|x| x.id == c).for_each(|x| {
                    flip(&mut x.a);
                    flip(&mut x.b);
                }),
                _ => {}
            }
        }
        return None;
    }
    if d.links.iter().any(|l| l.is_some()) {
        return Some(tr("Arms joined to roads on the map cannot be mirrored: mirror it before putting it on the map", "Въезды, присоединённые к дорогам карты, не отразить: отразите до того, как ставить на карту").to_string());
    }
    let n = j.arms.len();
    // (the corner after arm k comes to lie after what was arm k + 1, drawn the other way)
    let corners: Vec<_> = j.arms.iter().map(|a| (a.corner, a.corner_free, a.slip, a.corner_walk)).collect();
    for k in 0..n {
        let (r, f, s, w) = corners[k];
        let a = &mut j.arms[(k + 1) % n];
        a.corner = r;
        a.corner_free = f.map(|f| crate::cjunction::Free { ta: f.tb, la: f.lb, tb: f.ta, lb: f.la });
        a.slip = s;
        a.corner_walk = w;
    }
    for a in &mut j.arms {
        a.heading = roads::norm_deg(-a.heading);
        a.shift = -a.shift;
    }
    for isl in &mut j.islands {
        isl.pts.iter_mut().for_each(|p| p.x = -p.x);
    }
    for c in &mut j.crossings {
        c.a.x = -c.a.x;
        c.b.x = -c.b.x;
    }
    d.sort();
    None
}

/// Move what is picked of the drawn things (islands, their corners, crossings) by `v`.
pub fn move_by(j: &mut Junction, sel: &Selection, v: DVec2) {
    let whole: Vec<u32> = sel.iter().filter_map(|i| if let Item::Island(x) = i { Some(*x) } else { None }).collect();
    for isl in &mut j.islands {
        if whole.contains(&isl.id) {
            isl.pts.iter_mut().for_each(|p| *p += v);
            continue;
        }
        for (k, p) in isl.pts.iter_mut().enumerate() {
            if sel.contains(&Item::IslandPt(isl.id, k)) {
                *p += v;
            }
        }
    }
    for c in &mut j.crossings {
        if sel.contains(&Item::Crossing(c.id)) {
            c.a += v;
            c.b += v;
        }
    }
}

/// A new island of `pts` (drawn), raised or painted.
pub fn add_island(j: &mut Junction, pts: Vec<DVec2>, raised: bool) -> u32 {
    let id = j.new_id();
    j.islands.push(Island { id, pts, raised, round: if raised { 0.5 } else { 0.0 }, ..Default::default() });
    id
}

pub fn add_crossing(j: &mut Junction, a: DVec2, b: DVec2) -> u32 {
    let id = j.new_id();
    j.crossings.push(Crossing { id, a, b, width: j.crosswalk_width });
    id
}

/// A way through added from lane `from` to lane `to` (one taken away is given back).
pub fn connect(j: &mut Junction, from: (u32, u32), to: (u32, u32)) -> LinkKey {
    let key = LinkKey { from, to };
    if j.cut.contains(&key) {
        j.cut.retain(|k| *k != key);
    } else if !j.added.contains(&key) {
        j.added.push(key);
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cjunction::{Junction, Profile};

    fn draft(hs: &[f64]) -> Draft {
        let mut d = Draft { junction: Junction::even(hs.len(), 0.0, "r.sli", &Profile::default()), ..Default::default() };
        for (a, h) in d.junction.arms.iter_mut().zip(hs) {
            a.heading = *h;
        }
        d.links = vec![None; hs.len()];
        d.sort();
        d
    }

    #[test]
    fn turn_lanes_widen_the_arm_and_take_the_turn() {
        let mut d = draft(&[0.0, 90.0, 180.0, 270.0]);
        let a = d.junction.arms[2].id;
        let id = add_turn_lane(&mut d.junction, a, false).unwrap();
        let arm = &d.junction.arms[2];
        assert_eq!(arm.lanes.len(), 3);
        let ins: Vec<&GateLane> = arm.lanes.iter().filter(|l| l.way == Way::In).collect();
        assert_eq!(ins.len(), 2);
        // (the new lane by the middle turns left; the road's own lane moved over to the kerb)
        let new = arm.lanes.iter().find(|l| l.id == id).unwrap();
        assert_eq!(new.arrows, Some(crate::cjunction::arrow::LEFT));
        assert!(arm.lanes.iter().filter(|l| l.id != id && l.way == Way::In).all(|l| l.x < new.x));
        let plan = d.junction.plan();
        assert!(plan.problems.is_empty(), "{:?}", plan.problems);
        let ap = &plan.arms[2];
        assert!(ap.gate_kerb.0 < ap.mouth_kerb.0 - 2.9, "the roadway widens by a lane: {:?}", ap.gate_kerb);
        assert!(ap.taper > 0.0 && ap.zone > ap.gate_t);
        // the left turn leaves from the new lane only
        let lefts: Vec<_> = plan.links.iter().filter(|l| l.from.0 == 2 && l.blinker == 2).collect();
        assert!(!lefts.is_empty() && lefts.iter().all(|l| plan.arms[2].gate[l.from.1].id == id));
    }

    #[test]
    fn delete_duplicate_and_mirror_keep_the_junction_whole() {
        let mut d = draft(&[10.0, 100.0, 200.0]);
        let island = add_island(&mut d.junction, vec![DVec2::new(-1.0, -1.0), DVec2::new(1.0, -1.0), DVec2::new(0.0, 1.0)], true);
        let first = d.junction.arms[0].id;
        let copies = duplicate(&mut d, &Selection::from([Item::Island(island), Item::Arm(first)]));
        assert_eq!(copies.len(), 2);
        assert_eq!(d.junction.islands.len(), 2);
        assert_eq!(d.junction.arms.len(), 4);
        assert_eq!(d.links.len(), 4);
        // an island keeps three corners
        assert!(delete(&mut d, &Selection::from([Item::IslandPt(island, 0)])).is_some());
        // a way taken away, and given back by connecting it again
        let plan = d.junction.plan();
        let key = plan.links[0].key;
        delete(&mut d, &Selection::from([Item::Link(key)]));
        assert!(!d.junction.plan().links.iter().any(|l| l.key == key));
        connect(&mut d.junction, key.from, key.to);
        assert!(d.junction.plan().links.iter().any(|l| l.key == key));
        // mirrored east to west: headings and islands flip, a free corner goes with its arms
        let a0 = d.junction.arms[0].id;
        d.junction.arms[0].corner_free = Some(crate::cjunction::Free { ta: 9.0, la: 3.0, tb: 8.0, lb: 2.0 });
        let before: Vec<f64> = d.junction.arms.iter().map(|a| a.heading).collect();
        assert!(mirror(&mut d, &Selection::new()).is_none());
        let after: Vec<f64> = d.junction.arms.iter().map(|a| a.heading).collect();
        for h in before {
            assert!(after.iter().any(|g| (roads::norm_deg(-h) - g).abs() < 1e-9));
        }
        let free: Vec<_> = d.junction.arms.iter().filter_map(|a| a.corner_free).collect();
        assert_eq!(free.len(), 1);
        assert_eq!((free[0].ta, free[0].tb), (8.0, 9.0));
        assert!(d.junction.arms.iter().find(|a| a.id == a0).unwrap().corner_free.is_none());
        assert!(delete(&mut d, &Selection::from([Item::Arm(a0)])).is_none());
        assert_eq!(d.junction.arms.len(), 3);
    }
}
