//! The window driven as a person drives it, with pointer events: what comes out must be
//! straight (snapped, joined) and one step of the history.

use egui::{Event, Modifiers, PointerButton, Pos2, Vec2};

use super::view::Plane;
use super::*;
use crate::sli::edit::Item;

/// A footway, a kerb face and a road of two faces, a lane on the road.
const KERB: &str = "[texture]\r\na.bmp\r\n[texture]\r\nb.bmp\r\n[profile]\r\n1\r\n[profilepnt]\r\n-3\r\n0.15\r\n0\r\n0.2\r\n[profilepnt]\r\n-1\r\n0.15\r\n1\r\n0.2\r\n[profile]\r\n1\r\n[profilepnt]\r\n-1\r\n0.15\r\n0\r\n0.2\r\n[profilepnt]\r\n-1\r\n0\r\n0.1\r\n0.2\r\n[profile]\r\n0\r\n[profilepnt]\r\n-1\r\n0\r\n0\r\n0.2\r\n[profilepnt]\r\n2.5\r\n0\r\n0.5\r\n0.2\r\n[profilepnt]\r\n6\r\n0\r\n1\r\n0.2\r\n[path]\r\n0\r\n1\r\n0\r\n3.5\r\n0\r\n";

fn editor(views: Views) -> SplineEditor {
    let mut ed = SplineEditor { open: true, views, ..Default::default() };
    ed.reset(Sli::from_bytes(KERB.as_bytes()), None);
    ed
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(crate::icons::fonts());
    ctx
}

struct Run {
    ctx: egui::Context,
    time: f64,
    /// The keys held (egui takes them from the frame's input, not from its events).
    mods: Modifiers,
}

impl Run {
    fn new() -> Run {
        Run { ctx: context(), time: 0.0, mods: Modifiers::NONE }
    }
    fn frame(&mut self, ed: &mut SplineEditor, events: Vec<Event>) {
        self.time += 1.0 / 30.0;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1000.0))), time: Some(self.time), modifiers: self.mods, events, ..Default::default() };
        let mut actions = Vec::new();
        let _ = self.ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            ed.window(&ctx, None, None, &mut actions);
        });
    }
    fn settle(&mut self, ed: &mut SplineEditor) {
        for _ in 0..3 {
            self.frame(ed, vec![]);
        }
    }
    /// Press at `a`, move to `b` in steps, let go.
    fn drag(&mut self, ed: &mut SplineEditor, a: Pos2, b: Pos2, mods: Modifiers) {
        self.mods = mods;
        self.frame(ed, vec![Event::PointerMoved(a)]);
        self.frame(ed, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: mods }]);
        for k in 1..=6 {
            let p = a + (b - a) * (k as f32 / 6.0);
            self.frame(ed, vec![Event::PointerMoved(p)]);
        }
        self.frame(ed, vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: mods }]);
        self.mods = Modifiers::NONE;
        self.settle(ed);
    }
    fn click(&mut self, ed: &mut SplineEditor, a: Pos2, mods: Modifiers) {
        self.drag(ed, a, a, mods);
    }
}

fn flat(ed: &SplineEditor, x: f64, h: f64) -> Pos2 {
    ed.last_flat.as_ref().expect("the 2D view is drawn").screen(x, h).unwrap()
}

fn xs(ed: &SplineEditor, p: usize) -> Vec<(f64, f64)> {
    ed.doc.profiles[p].pts.iter().map(|q| (q.x, q.h)).collect()
}

#[test]
fn a_face_dragged_up_in_2d_lands_on_the_grid_and_takes_its_joined_corners() {
    let mut ed = editor(Views::Flat);
    ed.mode = Mode::Faces;
    let mut r = Run::new();
    r.settle(&mut ed);
    // the road's right face, from 2.5 to 6, grabbed in its middle and lifted about 0.4 m
    let a = flat(&ed, 4.25, 0.0);
    let ppm = (flat(&ed, 1.0, 0.0) - flat(&ed, 0.0, 0.0)).x;
    assert!(ppm > 20.0, "the cross-section is fitted to the view: {ppm} px a metre");
    let b = a + Vec2::new(0.2 * 0.05 * ppm, -0.43 * ppm);
    r.drag(&mut ed, a, b, Modifiers::default());
    assert_eq!(ed.sel, Selection::from([Item::Face(2, 1)]));
    assert_eq!(xs(&ed, 2), vec![(-1.0, 0.0), (2.5, 0.45), (6.0, 0.45)], "snapped to 5 cm, straight up (a hand's drift across under half a step snaps back)");
    // the lane at 1 m stood on the other face and stays
    assert_eq!((ed.doc.paths[0].x, ed.doc.paths[0].h), (1.0, 0.0));
    // one step back is the whole drag
    assert_eq!(ed.undo.len(), 1);
    ed.undo();
    assert_eq!(xs(&ed, 2), vec![(-1.0, 0.0), (2.5, 0.0), (6.0, 0.0)]);
    ed.redo();
    assert_eq!(xs(&ed, 2)[1], (2.5, 0.45));
}

#[test]
fn a_corner_dragged_in_2d_moves_the_strips_joined_there_and_a_box_picks_corners() {
    let mut ed = editor(Views::Flat);
    let mut r = Run::new();
    r.settle(&mut ed);
    let ppm = (flat(&ed, 1.0, 0.0) - flat(&ed, 0.0, 0.0)).x;
    // the kerb's top corner at (-1, 0.15) pulled half a metre to the left
    let a = flat(&ed, -1.0, 0.15);
    r.drag(&mut ed, a, a + Vec2::new(-0.52 * ppm, 0.0), Modifiers::default());
    assert_eq!(xs(&ed, 0)[1], (-1.5, 0.15), "the footway's corner");
    assert_eq!(xs(&ed, 1)[0], (-1.5, 0.15), "the kerb face's top, joined to it");
    assert_eq!(xs(&ed, 1)[1], (-1.0, 0.0), "the kerb face's foot stays");
    // a box round the road's two right corners
    let tl = flat(&ed, 2.0, 0.5);
    let br = flat(&ed, 6.5, -0.3);
    r.drag(&mut ed, tl, br, Modifiers::default());
    assert_eq!(ed.sel, Selection::from([Item::Vert(2, 1), Item::Vert(2, 2)]));
    // Shift adds a click
    let at = flat(&ed, -3.0, 0.15);
    r.click(&mut ed, at, Modifiers::SHIFT);
    assert_eq!(ed.sel.len(), 3);
    assert!(ed.sel.contains(&Item::Vert(0, 0)));
}

#[test]
fn the_move_arrow_moves_along_its_axis_only() {
    let mut ed = editor(Views::Flat);
    ed.mode = Mode::Faces;
    ed.sel = Selection::from([Item::Face(2, 1)]);
    let mut r = Run::new();
    r.settle(&mut ed);
    let ppm = (flat(&ed, 1.0, 0.0) - flat(&ed, 0.0, 0.0)).x;
    // the arrow across starts at the handles' middle (4.25, 0) and points right
    let on_arrow = flat(&ed, 4.25, 0.0) + Vec2::new(45.0, 0.0);
    r.drag(&mut ed, on_arrow, on_arrow + Vec2::new(1.0 * ppm, -0.8 * ppm), Modifiers::default());
    assert_eq!(xs(&ed, 2), vec![(-1.0, 0.0), (3.5, 0.0), (7.0, 0.0)], "a metre right, no height");
}

#[test]
fn keys_delete_duplicate_and_undo_in_the_window() {
    let mut ed = editor(Views::Flat);
    ed.mode = Mode::Faces;
    ed.sel = Selection::from([Item::Face(0, 0)]);
    let mut r = Run::new();
    r.settle(&mut ed);
    let over = flat(&ed, 0.0, 1.0);
    r.frame(&mut ed, vec![Event::PointerMoved(over)]);
    let key = |k: egui::Key, m: Modifiers| Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m };
    r.mods = Modifiers::COMMAND;
    r.frame(&mut ed, vec![key(egui::Key::D, Modifiers::COMMAND)]);
    r.mods = Modifiers::NONE;
    r.settle(&mut ed);
    assert_eq!(ed.doc.profiles.len(), 4, "a copy of the footway");
    assert_eq!(xs(&ed, 3), vec![(-1.0, 0.15), (1.0, 0.15)], "beside it, to its right");
    r.frame(&mut ed, vec![key(egui::Key::Delete, Modifiers::NONE)]);
    r.settle(&mut ed);
    assert_eq!(ed.doc.profiles.len(), 3);
    r.mods = Modifiers::COMMAND;
    r.frame(&mut ed, vec![key(egui::Key::Z, Modifiers::COMMAND)]);
    r.mods = Modifiers::NONE;
    r.settle(&mut ed);
    assert_eq!(ed.doc.profiles.len(), 4, "the delete undone");
    r.mods = Modifiers::COMMAND;
    r.frame(&mut ed, vec![key(egui::Key::Z, Modifiers::COMMAND)]);
    r.mods = Modifiers::NONE;
    r.settle(&mut ed);
    assert_eq!(ed.doc.profiles.len(), 3, "the duplicate undone");
    assert!(ed.takes_keys, "the map does not take the keys meanwhile");
}

#[test]
fn a_face_is_picked_where_it_is_seen_in_3d_and_dragged_up_on_its_slice() {
    let mut ed = editor(Views::Solid);
    ed.mode = Mode::Faces;
    let mut r = Run::new();
    r.settle(&mut ed);
    let eye = ed.last_eye.clone().expect("the 3D view is drawn");
    // the middle of the road's right face, halfway along the stretch
    let s = ed.v3.len * 0.5;
    let at = eye.project(view3d::world(&ed.v3, 4.25, 0.0, s)).unwrap().0;
    let up = eye.project(view3d::world(&ed.v3, 4.25, 0.6, s)).unwrap().0;
    r.drag(&mut ed, at, up, Modifiers::default());
    assert_eq!(ed.sel, Selection::from([Item::Face(2, 1)]));
    let got = xs(&ed, 2);
    assert_eq!(got[0], (-1.0, 0.0));
    assert_eq!(got[1].0, 2.5, "no sideways drift: {got:?}");
    assert_eq!(got[2].0, 6.0, "no sideways drift: {got:?}");
    assert!((got[1].1 - 0.6).abs() < 0.051 && got[1].1 == got[2].1, "lifted level by about 0.6 m: {got:?}");
}

#[test]
fn a_spline_saved_and_opened_again_is_what_was_edited() {
    let dir = std::env::temp_dir().join(format!("openmapper-spline-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("road.sli");
    std::fs::write(&file, KERB).unwrap();
    let mut ed = SplineEditor::default();
    ed.load(&file);
    let hs = edit::handles(&ed.doc, &Selection::from([Item::Face(2, 1)]), true);
    edit::move_by(&mut ed.doc, &hs, 0.0, 0.25);
    let mut actions = Vec::new();
    assert!(ed.save_to(&file, None, &mut actions));
    assert!(!ed.dirty());
    let back = Sli::from_bytes(&std::fs::read(&file).unwrap());
    assert_eq!(back.profiles[2].pts[2].h, 0.25);
    assert_eq!(back.profiles[0].pts, ed.doc.profiles[0].pts);
    // the untouched footway is written as it was
    assert!(String::from_utf8_lossy(&std::fs::read(&file).unwrap()).starts_with("[texture]\r\na.bmp\r\n[texture]\r\nb.bmp\r\n[profile]\r\n1\r\n[profilepnt]\r\n-3\r\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The window keeps its size frame after frame: a window whose content asks for a few
/// pixels more grows every frame, and what is under the pointer slides away from it.
#[test]
fn the_window_and_its_views_keep_their_place() {
    for views in [Views::Both, Views::Flat, Views::Solid] {
        let mut ed = editor(views);
        let mut r = Run::new();
        r.settle(&mut ed);
        let first = (ed.last_flat.as_ref().map(|f| f.rect_dbg()), ed.last_eye.as_ref().map(|e| e.rect));
        for _ in 0..6 {
            r.frame(&mut ed, vec![]);
        }
        let now = (ed.last_flat.as_ref().map(|f| f.rect_dbg()), ed.last_eye.as_ref().map(|e| e.rect));
        assert_eq!(first, now, "{views:?}");
    }
}
