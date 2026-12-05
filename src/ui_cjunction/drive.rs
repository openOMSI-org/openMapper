//! The plan driven as a person drives it, with pointer events and keys: arms turned by their
//! ends, corners pulled, lanes moved, islands drawn, moved and deleted, ways drawn and bent,
//! each one step of the editor's own history.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use glam::DVec2;

use super::*;

fn editor(t: Template) -> ComplexJunctions {
    let mut cj = ComplexJunctions { open: true, ..Default::default() };
    let j = t.make("r.sli", &Profile::default(), false);
    let n = j.arms.len();
    cj.set_draft(Some(Draft { junction: j, links: vec![None; n], ..Default::default() }), false, false);
    cj.views = Views::Plan;
    cj
}

struct Run {
    ctx: egui::Context,
    time: f64,
    mods: Modifiers,
    at: Pos2,
}

impl Run {
    fn new() -> Run {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::icons::fonts());
        Run { ctx, time: 0.0, mods: Modifiers::NONE, at: Pos2::new(400.0, 400.0) }
    }
    fn frame(&mut self, cj: &mut ComplexJunctions, events: Vec<Event>) {
        self.time += 1.0 / 30.0;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 900.0))), time: Some(self.time), modifiers: self.mods, events, ..Default::default() };
        let _ = self.ctx.run_ui(input, |ui| cj.plan_frame(ui));
    }
    fn settle(&mut self, cj: &mut ComplexJunctions) {
        for _ in 0..3 {
            self.frame(cj, vec![]);
        }
    }
    /// Press at `a`, move to `b` in steps, let go.
    fn drag(&mut self, cj: &mut ComplexJunctions, a: Pos2, b: Pos2, mods: Modifiers) {
        self.mods = mods;
        self.at = b;
        self.frame(cj, vec![Event::PointerMoved(a)]);
        self.frame(cj, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: mods }]);
        for k in 1..=8 {
            self.frame(cj, vec![Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]);
        }
        self.frame(cj, vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: mods }]);
        self.mods = Modifiers::NONE;
        self.settle(cj);
    }
    fn click(&mut self, cj: &mut ComplexJunctions, a: Pos2, mods: Modifiers) {
        self.mods = mods;
        self.at = a;
        self.frame(cj, vec![Event::PointerMoved(a)]);
        self.frame(cj, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: mods }]);
        self.frame(cj, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: false, modifiers: mods }]);
        self.mods = Modifiers::NONE;
        // (far enough apart in time not to be taken for a double click)
        self.time += 1.0;
        self.settle(cj);
    }
    fn key(&mut self, cj: &mut ComplexJunctions, key: Key, mods: Modifiers) {
        self.mods = mods;
        // (the pointer over the plan, so the keys go to the editor)
        let at = Pos2::new(600.0, 450.0);
        self.frame(cj, vec![Event::PointerMoved(at), Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: mods }]);
        self.frame(cj, vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: mods }]);
        self.mods = Modifiers::NONE;
        self.settle(cj);
    }
}

fn at(cj: &ComplexJunctions, p: DVec2) -> Pos2 {
    cj.last_view.as_ref().expect("the plan is drawn").screen(p)
}

fn j(cj: &ComplexJunctions) -> &Junction {
    &cj.draft.as_ref().unwrap().junction
}

fn plan(cj: &ComplexJunctions) -> Plan {
    j(cj).plan()
}

const CMD: Modifiers = Modifiers { alt: false, ctrl: false, shift: false, mac_cmd: false, command: true };

#[test]
fn an_arms_end_dragged_turns_and_lengthens_it_and_undoes_in_one_step() {
    let mut cj = editor(Template::Cross);
    let mut r = Run::new();
    r.settle(&mut cj);
    let before = j(&cj).clone();
    let east = j(&cj).arms[1].clone();
    let p = plan(&cj);
    let end = east.at(p.arms[1].reach, 0.0);
    // (dragged to 20° south of east, 30 m out)
    let to = crate::roads::dir(110.0) * 30.0;
    { let p1 = at(&cj, end); let p2 = at(&cj, to); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    let a = &j(&cj).arms[j(&cj).arm_at(east.id).unwrap()];
    assert!((a.heading - 110.0).abs() < 1.01, "turned: {}", a.heading);
    assert!((a.length.unwrap() - 30.0).abs() < 0.6, "lengthened: {:?}", a.length);
    assert_eq!(cj.undo.len(), 1, "one step");
    r.key(&mut cj, Key::Z, CMD);
    assert_eq!(*j(&cj), before);
    r.key(&mut cj, Key::Y, CMD);
    assert!((j(&cj).arms[j(&cj).arm_at(east.id).unwrap()].heading - 110.0).abs() < 1.01);
}

#[test]
fn a_corners_diamond_pulled_out_makes_it_rounder_and_a_lane_moves_sideways() {
    let mut cj = editor(Template::Cross);
    let mut r = Run::new();
    r.settle(&mut cj);
    let p = plan(&cj);
    let mid = p.corners[0].mid.unwrap();
    // (away from the junction's centre, along the corner's bisector)
    let out = mid + mid.normalize() * 2.0;
    { let p1 = at(&cj, mid); let p2 = at(&cj, out); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    assert!(j(&cj).arms[0].corner > 8.0, "radius {}", j(&cj).arms[0].corner);
    // a lane picked, then dragged a metre to the left (looking out along the north arm: west)
    cj.v2.fitted = false;
    r.settle(&mut cj);
    let north = j(&cj).arms[0].clone();
    let p = plan(&cj);
    let lane = p.arms[0].gate[0].clone();
    let t = super::view2d::lane_t_for_tests(&p.arms[0]);
    let grab = north.at(t, lane.x);
    { let p1 = at(&cj, grab); let p2 = at(&cj, grab - DVec2::X); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    let moved = j(&cj).arms[0].gate_lanes().into_iter().find(|g| g.id == lane.id).unwrap();
    assert!((moved.x - (lane.x - 1.0)).abs() < 0.06, "{} → {}", lane.x, moved.x);
    assert!(plan(&cj).arms[0].gate_kerb.0 < p.arms[0].gate_kerb.0 - 0.9, "the roadway widens with it");
}

#[test]
fn an_island_drawn_corner_by_corner_moves_and_goes_with_delete() {
    let mut cj = editor(Template::Cross);
    let mut r = Run::new();
    r.settle(&mut cj);
    r.key(&mut cj, Key::I, Modifiers::NONE);
    assert_eq!(cj.tool, Tool::Island);
    let pts = [DVec2::new(-2.0, -2.0), DVec2::new(2.0, -2.0), DVec2::new(2.0, 2.0), DVec2::new(-2.0, 2.0)];
    for p in pts {
        { let p1 = at(&cj, p); r.click(&mut cj, p1, Modifiers::NONE); }
    }
    { let p1 = at(&cj, pts[0]); r.click(&mut cj, p1, Modifiers::NONE); }
    assert_eq!(j(&cj).islands.len(), 1, "closed on its first corner");
    let isl = j(&cj).islands[0].clone();
    assert_eq!(isl.pts.len(), 4);
    assert!((isl.pts[0] - pts[0]).length() < 0.2);
    assert_eq!(cj.sel, Selection::from([Item::Island(isl.id)]));
    // moved by dragging its inside (with the Select tool)
    r.key(&mut cj, Key::V, Modifiers::NONE);
    { let p1 = at(&cj, DVec2::new(0.5, 0.3)); let p2 = at(&cj, DVec2::new(3.5, 0.3)); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    let moved = j(&cj).islands[0].clone();
    assert!((moved.pts[0].x - (isl.pts[0].x + 3.0)).abs() < 0.2, "{:?}", moved.pts[0]);
    // one corner dragged alone
    let c = moved.pts[2];
    { let p1 = at(&cj, c); let p2 = at(&cj, c + DVec2::new(1.0, 1.0)); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    let after = &j(&cj).islands[0];
    assert!((after.pts[2] - (c + DVec2::new(1.0, 1.0))).length() < 0.2 && (after.pts[0] - moved.pts[0]).length() < 1e-9);
    // duplicated, mirrored, deleted
    { let p1 = at(&cj, DVec2::new(3.5, 0.0)); r.click(&mut cj, p1, Modifiers::NONE); }
    r.key(&mut cj, Key::D, CMD);
    assert_eq!(j(&cj).islands.len(), 2);
    r.key(&mut cj, Key::Delete, Modifiers::NONE);
    assert_eq!(j(&cj).islands.len(), 1);
    let steps = cj.undo.len();
    r.key(&mut cj, Key::Z, CMD);
    assert_eq!(j(&cj).islands.len(), 2);
    assert_eq!(cj.undo.len(), steps - 1);
}

#[test]
fn a_box_picks_islands_and_a_way_is_drawn_picked_and_bent() {
    let mut cj = editor(Template::Cross);
    let mut r = Run::new();
    r.settle(&mut cj);
    {
        let d = cj.draft.as_mut().unwrap();
        edit::add_island(&mut d.junction, vec![DVec2::new(-1.0, -1.0), DVec2::new(1.0, -1.0), DVec2::new(0.0, 1.0)], false);
    }
    cj.v2.fitted = false;
    r.settle(&mut cj);
    // (the box drawn from a place where no handle is: a way through there is not dragged)
    { let p1 = at(&cj, DVec2::new(-2.2, 2.4)); let p2 = at(&cj, DVec2::new(2.2, -2.0)); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    assert!(matches!(cj.sel.iter().next(), Some(Item::Island(_))), "{:?}", cj.sel);
    // a U-turn drawn with the Connect tool: from the north arm's lane in to its lane out
    r.key(&mut cj, Key::L, Modifiers::NONE);
    let p = plan(&cj);
    let n = &j(&cj).arms[0];
    let lin = p.arms[0].gate.iter().find(|g| g.way == crate::cjunction::Way::In).unwrap().clone();
    let lout = p.arms[0].gate.iter().find(|g| g.way == crate::cjunction::Way::Out).unwrap().clone();
    let (a, b) = (n.at(p.arms[0].gate_t, lin.x), n.at(p.arms[0].gate_t, lout.x));
    { let p1 = at(&cj, a); let p2 = at(&cj, b); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    assert_eq!(j(&cj).added.len(), 1, "a way added");
    let key = j(&cj).added[0];
    assert_eq!(cj.sel, Selection::from([Item::Link(key)]));
    // its pull dragged: it is bent
    r.key(&mut cj, Key::V, Modifiers::NONE);
    let l = plan(&cj).links.into_iter().find(|l| l.key == key).unwrap();
    let h = l.ctrl[1];
    let d0 = (l.ctrl[1] - l.ctrl[0]).normalize();
    { let p1 = at(&cj, h); let p2 = at(&cj, h + d0 * 4.0); r.drag(&mut cj, p1, p2, Modifiers::NONE); }
    let bend = j(&cj).bends.iter().find(|(k, _)| *k == key).map(|(_, b)| *b).expect("bent");
    assert!((bend[0] - ((h - l.ctrl[0]).length() + 4.0)).abs() < 0.3, "{bend:?}");
    // and taken away with Delete
    r.key(&mut cj, Key::Delete, Modifiers::NONE);
    assert!(j(&cj).added.is_empty() && j(&cj).bends.is_empty());
}
