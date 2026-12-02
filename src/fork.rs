//! A fork: one road splitting in two at a free end, a Y or a slip road leaving the road
//! (a motorway exit), made in one step. Two branch roads are laid side by side out of the
//! end, their kerbs meeting at a narrow gore so that nothing of one lies over the other (no
//! two roadways drawn on one another flicker), and the gap between the road's end and theirs
//! is filled by a junction plate of its own (see [`crate::junction::Options::fork`]): its
//! asphalt, kerbs and markings carried on from the roads, and an AI path for every lane, each
//! going on into the branch on its side, the blinker set for the branch that turns off.
//! The branches are short stubs: the Roads tool draws on from their free ends.

use glam::{DVec2, DVec3};

use crate::assets::Assets;
use crate::doc::{tile_origin, Document, TileKey};
use crate::editor::Editor;
use crate::i18n::tr;
use crate::roads::{self, Anchor, Seg};

/// How the road splits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// Both branches turn away, one each side.
    #[default]
    Y,
    /// The road goes on straight; a branch leaves it to the right.
    ExitRight,
    /// The road goes on straight; a branch leaves it to the left.
    ExitLeft,
}

/// What the fork tool lays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    pub shape: Shape,
    /// Between the two branches (degrees).
    pub angle: f64,
    /// How long each branch stub is (m).
    pub branch: f64,
    /// How long the fork's plate is, from the road's end to the branches' (m; 0: as long as
    /// a taper of 1 in 4 needs for the branches to come apart).
    pub length: f64,
    /// The slip road of an exit has the Roads tool's chosen road type (else the road's own).
    pub slip_type: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params { shape: Shape::Y, angle: 30.0, branch: 30.0, length: 0.0, slip_type: true }
    }
}

/// The gap left between the two branches' kerbs where they start (m).
const GORE: f64 = 1.0;

/// Where a branch starts and how it runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Branch {
    pub start: DVec2,
    pub heading: f64,
    pub half: f64,
}

/// The two branches out of a road end at `end` running `ahead` (its way on), the left one
/// `left` and the right one `right` metres wide each side of their middle: (the plate's
/// length, the left branch, the right branch).
pub fn layout(end: DVec2, ahead: f64, left: f64, right: f64, p: &Params) -> (f64, Branch, Branch) {
    let angle = p.angle.clamp(5.0, 90.0);
    // (across the way on, right of it positive: their middles, their headings)
    let (xl, xr, hl, hr) = match p.shape {
        Shape::Y => (-(left + GORE / 2.0), right + GORE / 2.0, ahead - angle / 2.0, ahead + angle / 2.0),
        Shape::ExitRight => (0.0, left + right + GORE, ahead, ahead + angle),
        Shape::ExitLeft => (-(left + right + GORE), 0.0, ahead - angle, ahead),
    };
    let apart = xl.abs().max(xr.abs());
    let length = if p.length > 0.5 { p.length.clamp(5.0, 150.0) } else { (apart * 4.0).clamp(15.0, 80.0) };
    let at = |x: f64| end + roads::dir(ahead) * length + roads::right(ahead) * x;
    (length, Branch { start: at(xl), heading: roads::norm_deg(hl), half: left }, Branch { start: at(xr), heading: roads::norm_deg(hr), half: right })
}

/// A road end: (tile, spline, at its end rather than its start, the point, the way on out
/// of it).
type RoadEnd = (TileKey, i64, bool, DVec3, f64);

/// A free road end near `p`, within its road's half width and a few metres more.
fn free_end_near(doc: &Document, assets: &mut Assets, p: DVec2) -> Option<RoadEnd> {
    let mut best: Option<(f64, RoadEnd)> = None;
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        for s in t.tile.splines.iter().filter(|s| !s.deleted && (s.prev_id == 0 || s.next_id == 0)) {
            let start = org + DVec2::new(s.pos[0], s.pos[1]);
            if (start - p).length() > s.length + 30.0 {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(s, org);
            for (free, q, at_end, on) in [(s.prev_id == 0, c.point_at(0.0), false, roads::norm_deg(s.heading + 180.0)), (s.next_id == 0, c.end_point(), true, roads::norm_deg(c.heading_at(s.length)))] {
                let d = (q.truncate() - p).length();
                if !free || d > 12.0 || best.as_ref().is_some_and(|b| d >= b.0) {
                    continue;
                }
                let Some(m) = assets.spline_wait(&s.file, 1000) else { continue };
                if !m.joinable() || m.is_track() || d > m.half_width as f64 + 4.0 {
                    continue;
                }
                best = Some((d, (*k, s.id, at_end, q, on)));
            }
        }
    }
    best.map(|b| b.1)
}

impl Editor {
    /// The fork tool's click: the road end nearest the cursor splits in two as `self.fork`
    /// says, the branches and the plate in one undo step.
    pub fn fork_click(&mut self, assets: &mut Assets) {
        let Some(c) = self.cursor else { return };
        let Some(doc) = self.doc.as_ref() else { return };
        let Some((k, id, at_end, end, ahead)) = free_end_near(doc, assets, c.truncate()) else {
            self.toast(tr("Press on a road's free end", "Нажмите на свободный конец дороги"));
            return;
        };
        let Some(trunk_file) = doc.spline(k, id).map(|s| s.file.clone()) else { return };
        let (Some(content), asphalt) = (self.content_dir.clone(), self.asphalt.clone()) else {
            self.error(tr("The fork's plate needs a content folder to be written into", "Для площадки развилки нужна папка контента"));
            return;
        };
        let p = self.fork;
        // (an exit's slip road: the road type chosen in the Roads tool, when it is one a
        // junction can join)
        let slip = self.road_type.clone().filter(|t| p.slip_type && p.shape != Shape::Y && !t.eq_ignore_ascii_case(&trunk_file)).filter(|t| assets.spline_wait(t, 3000).is_some_and(|m| m.joinable() && !m.is_track()));
        let (left_file, right_file) = match p.shape {
            Shape::Y => (trunk_file.clone(), trunk_file.clone()),
            Shape::ExitRight => (trunk_file.clone(), slip.unwrap_or_else(|| trunk_file.clone())),
            Shape::ExitLeft => (slip.unwrap_or_else(|| trunk_file.clone()), trunk_file.clone()),
        };
        let half = |f: &str, a: &mut Assets| a.spline_wait(f, 3000).map(|m| m.half_width as f64);
        let (Some(hl), Some(hr)) = (half(&left_file, assets), half(&right_file, assets)) else {
            self.error(tr("The road type could not be read", "Не удалось прочитать тип дороги"));
            return;
        };
        let (_, bl, br) = layout(end.truncate(), ahead, hl, hr, &p);
        if [bl, br].iter().any(|b| !doc.tiles.contains_key(&crate::doc::tile_of(b.start + roads::dir(b.heading) * p.branch))) {
            self.error(tr("The fork leaves the map: add tiles there first", "Развилка выходит за карту: сначала добавьте тайлы"));
            return;
        }
        let z = end.z;
        // (one step keeping every tile, as laying a road wants: the branches, the plate and
        // the ground brought to them are undone at once)
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Fork", "Развилка"));
        let keys: Vec<TileKey> = doc.tiles.keys().copied().collect();
        for key in keys {
            self.history.touch_tile(doc, key);
        }
        self.history.touch_global(doc);
        let mut arms = vec![crate::junction::Arm { key: k, id, at_end }];
        for (b, file) in [(bl, &left_file), (br, &right_file)] {
            let Some(seg) = roads::straight(b.start, b.start + roads::dir(b.heading) * p.branch.clamp(5.0, 500.0)) else { continue };
            let Some(doc) = self.doc.as_ref() else { return };
            let z1 = if self.auto_terrain && !self.keep_height { doc.ground(seg.end()) } else { z };
            let start = Anchor { pos: DVec3::new(b.start.x, b.start.y, z), heading: b.heading, ..Default::default() };
            let pieces: Vec<Seg> = roads::split(&[seg], 50.0);
            let Some(made) = self.lay_road(assets, file, &pieces, z, z1, start, None, b.half) else { continue };
            arms.push(crate::junction::Arm { key: made[0].0, id: made[0].1, at_end: false });
        }
        let Some(doc) = self.doc.as_mut() else { return };
        if arms.len() < 3 {
            self.history.rollback(doc);
            self.error(tr("The branches could not be laid", "Не удалось проложить ветви"));
            return;
        }
        let ends: Vec<DVec3> = [end, DVec3::new(bl.start.x, bl.start.y, z), DVec3::new(br.start.x, br.start.y, z)].into();
        let centre = ends.iter().sum::<DVec3>() / 3.0;
        let opts = crate::junction::Options { fork: true, ..Default::default() };
        match crate::junction::make_with(doc, assets, &content, asphalt.as_deref(), centre, &arms, &opts) {
            Ok(_) => {
                self.history.commit();
                self.toast(tr("Fork made: draw on from the branches' ends with the Roads tool", "Развилка сделана: продолжайте дороги от концов ветвей инструментом «Дороги»"));
            }
            Err(e) => {
                // (no branches left without their plate)
                self.history.rollback(doc);
                self.error(format!("{}: {e}", tr("The fork's plate could not be made", "Не удалось сделать площадку развилки")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::tests::{add_spline, flat_map};

    /// A road of two lanes, one each way, 8 m wide.
    fn two_way() -> crate::assets::SplineModel {
        let lane = |x: f32, direction: i32| omsi_scenery::PathDef { kind: 0, start: [x, 0.0, 0.0], width: 3.0, direction, ..Default::default() };
        crate::assets::SplineModel {
            def: omsi_scenery::Spline {
                profiles: vec![omsi_scenery::SplineProfile {
                    texture: 0,
                    points: vec![omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() }, omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() }],
                }],
                paths: vec![lane(2.0, 0), lane(-2.0, 1)],
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: 4.0,
        }
    }

    /// A click by a road's free end lays two branches and a fork plate between, in one undo
    /// step: the plate says it is a fork, its paths lead into both branches and none from one
    /// branch into the other.
    #[test]
    fn a_click_on_a_road_end_splits_it_in_two_in_one_step() {
        let roots = crate::doc::tests::scratch("fork-tool");
        let content = roots.content.clone();
        std::fs::create_dir_all(content.join("Sceneryobjects")).unwrap();
        let mut assets = Assets::new(roots.omsi.clone(), content.clone());
        assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(two_way())));
        let mut doc = flat_map(1);
        doc.dir = content.join("maps").join("fork");
        // (north from (100, 50) to (100, 90))
        add_spline(&mut doc, (0, 0), 3, 100.0, 50.0, 0.0, 40.0, 0, 0);
        let mut ed = Editor::default();
        ed.content_dir = Some(content.clone());
        ed.follow_ground = false;
        ed.open(doc);
        ed.set_tool(crate::editor::Tool::Roads);
        ed.fork_tool = true;
        ed.cursor = Some(DVec3::new(101.0, 89.0, 0.0));
        ed.fork_click(&mut assets);
        let doc = ed.doc.as_ref().unwrap();
        let t = &doc.tiles[&(0, 0)].tile;
        let plates: Vec<_> = t.objects.iter().filter(|o| o.file.contains("junction_")).collect();
        assert_eq!(plates.len(), 1, "{:?}", t.objects);
        assert_eq!(t.splines.iter().filter(|s| !s.deleted).count(), 3);
        let (len, l, r) = layout(DVec2::new(100.0, 90.0), 0.0, 4.0, 4.0, &Params::default());
        for b in [l, r] {
            let s = t.splines.iter().find(|s| s.id != 3 && (DVec2::new(s.pos[0], s.pos[1]) - b.start).length() < 1e-6).expect("a branch starts there");
            assert!((roads::norm_deg(s.heading - b.heading + 180.0) - 180.0).abs() < 1e-6);
        }
        assert!(len > 10.0);
        // (the plate: a fork, paths into both branches and back, blinking each its way)
        let sco = std::fs::read(omsi_cfg::resolve_path(&content, &plates[0].file)).unwrap();
        let sco = omsi_cfg::decode_text(&sco);
        assert!(sco.contains("fork=1"), "{sco}");
        let mut blinkers = std::collections::BTreeSet::new();
        let lines: Vec<&str> = sco.lines().map(str::trim).collect();
        for (i, _) in lines.iter().enumerate().filter(|(_, l)| **l == "[path]") {
            if lines[i + 9] == "0" {
                blinkers.insert(lines[i + 12].to_string());
            }
        }
        assert_eq!(blinkers, ["0", "2", "3"].into_iter().map(String::from).collect(), "in: right and left; back: none");
        // (made again, as when a road of it moves: still a fork, its branches where they were)
        let before: Vec<[f64; 3]> = t.splines.iter().filter(|s| !s.deleted).map(|s| s.pos).collect();
        assert_eq!(ed.remake_all_junctions(), 1);
        ed.tick(&mut assets, 0.0, false);
        let doc = ed.doc.as_ref().unwrap();
        let t = &doc.tiles[&(0, 0)].tile;
        let plates: Vec<_> = t.objects.iter().filter(|o| o.file.contains("junction_")).collect();
        assert_eq!(plates.len(), 1);
        let sco = omsi_cfg::decode_text(&std::fs::read(omsi_cfg::resolve_path(&content, &plates[0].file)).unwrap());
        assert!(sco.contains("fork=1"));
        let after: Vec<[f64; 3]> = t.splines.iter().filter(|s| !s.deleted).map(|s| s.pos).collect();
        assert_eq!(after, before);
        // (one step undoes all of it)
        ed.undo();
        ed.undo();
        let doc = ed.doc.as_ref().unwrap();
        let t = &doc.tiles[&(0, 0)].tile;
        assert_eq!(t.splines.iter().filter(|s| !s.deleted).count(), 1);
        assert!(!t.objects.iter().any(|o| o.file.contains("junction_")));
    }

    /// A Y: the branches start side by side a gore apart, turned half the angle each way;
    /// an exit: the road goes on straight and the slip road starts beside it.
    #[test]
    fn branches_start_side_by_side_a_gore_apart() {
        let p = Params { angle: 30.0, ..Default::default() };
        let (len, l, r) = layout(DVec2::ZERO, 0.0, 4.0, 4.0, &p);
        assert!(len >= 15.0, "{len}");
        assert!((l.start - DVec2::new(-4.5, len)).length() < 1e-9 && (r.start - DVec2::new(4.5, len)).length() < 1e-9, "{l:?} {r:?}");
        assert_eq!((l.heading, r.heading), (345.0, 15.0));
        let (len, main, slip) = layout(DVec2::ZERO, 90.0, 5.0, 3.0, &Params { shape: Shape::ExitRight, angle: 20.0, ..Default::default() });
        assert!((main.start - DVec2::new(len, 0.0)).length() < 1e-9, "{main:?}");
        // (east, its right is south)
        assert!((slip.start - DVec2::new(len, -9.0)).length() < 1e-9, "{slip:?}");
        assert_eq!((main.heading, slip.heading), (90.0, 110.0));
        // (the kerbs do not meet anywhere along the branches: they part from the gore on)
        for d in [0.0, 5.0, 20.0] {
            let inner_main = main.start + roads::dir(main.heading) * d + roads::right(main.heading) * main.half;
            let inner_slip = slip.start + roads::dir(slip.heading) * d - roads::right(slip.heading) * slip.half;
            assert!((inner_main - inner_slip).length() >= GORE - 1e-9, "{d}");
        }
    }
}

