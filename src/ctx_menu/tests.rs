use glam::{DVec2, DVec3};

use super::draw::offered;
use super::items::{flat, items, Coords, Do, Facts, Target};
use super::run::{coords_text, run, Run};
use crate::doc::{tile_size, Sel};
use crate::editor::Editor;
use crate::library::Library;
use crate::selection::tests::{add_object, add_spline, flat_map};
use crate::ui::Action;

/// A map of `tiles` flat tiles in a row: objects 1 and 2 on the first tile, 3 on the second
/// (all of one type), a 40 m bend (10) and a straight piece after it (11, joined), and a lone
/// straight road (20).
fn editor(tiles: i32) -> Editor {
    let mut doc = flat_map(tiles);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    add_object(&mut doc, (0, 0), 2, 120.0, 130.0);
    if tiles > 1 {
        add_object(&mut doc, (1, 0), 3, 50.0, 50.0);
    }
    add_spline(&mut doc, (0, 0), 10, 200.0, 50.0, 0.0, 40.0, 0, 11);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].radius = 200.0;
    let end = omsi_geometry::SplineCurve::from_map(&doc.tiles[&(0, 0)].tile.splines[0], DVec2::ZERO);
    let (e, h) = (end.end_point(), end.heading_at(40.0));
    add_spline(&mut doc, (0, 0), 11, e.x, e.y, h, 30.0, 10, 0);
    add_spline(&mut doc, (0, 0), 20, 400.0, 50.0, 0.0, 60.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed
}

fn spline_count(ed: &Editor) -> usize {
    ed.doc.as_ref().unwrap().tiles.values().map(|t| t.tile.splines.iter().filter(|s| !s.deleted).count()).sum()
}

/// What a right click would offer on `hit` / `ground`, after it selected what it was on.
fn menu(ed: &mut Editor, hit: Option<Sel>, ground: Option<DVec3>) -> Vec<(Do, Option<&'static str>)> {
    if let Some(h) = hit.filter(|h| !ed.is_selected(*h)) {
        ed.set_selection(vec![h]);
    }
    let lib = Library::default();
    let mut actions = Vec::new();
    let r = Run { ed, lib: &lib, assets: None, cam: None, actions: &mut actions, clipboard: None };
    offered(&r, hit, ground, &[])
}

fn has(list: &[(Do, Option<&'static str>)], d: &Do) -> bool {
    list.iter().any(|(x, _)| x == d)
}

fn why(list: &[(Do, Option<&'static str>)], d: &Do) -> Option<&'static str> {
    list.iter().find(|(x, _)| x == d).and_then(|(_, w)| *w)
}

/// Run `d` on what `t` names; the actions it asked the app for and the text for the clipboard.
fn act(ed: &mut Editor, d: Do, t: Target, at: Option<DVec3>) -> (Vec<Action>, Option<String>) {
    let lib = Library::default();
    let mut actions = Vec::new();
    let mut r = Run { ed, lib: &lib, assets: None, cam: None, actions: &mut actions, clipboard: None };
    run(&d, t, at, &mut r);
    let clip = r.clipboard.take();
    (actions, clip)
}

#[test]
fn the_click_decides_what_the_menu_is_about() {
    let mut ed = editor(2);
    let obj = Sel::Object((0, 0), 1);
    let road = Sel::Spline((0, 0), 20);
    ed.set_selection(vec![obj]);
    assert_eq!(Target::of(&ed, Some(obj), None), Target::Object(obj));
    ed.set_selection(vec![road]);
    assert_eq!(Target::of(&ed, Some(road), None), Target::Spline((0, 0), 20));
    // (the click on one of several selected: about all of them)
    ed.set_selection(vec![obj, Sel::Object((0, 0), 2)]);
    assert_eq!(Target::of(&ed, Some(obj), None), Target::Many(2));
    // (on the ground: the ground of its tile; off the map: beside it; the sky: the selection)
    let g = DVec3::new(10.0, 10.0, 0.0);
    assert_eq!(Target::of(&ed, None, Some(g)), Target::Ground(g, (0, 0)));
    let off = DVec3::new(-10.0, 10.0, 0.0);
    assert_eq!(Target::of(&ed, None, Some(off)), Target::Beyond(off));
    assert_eq!(Target::of(&ed, None, None), Target::Many(2));
    ed.select(None);
    assert_eq!(Target::of(&ed, None, None), Target::Nothing);
    assert_eq!(Target::of_selection(&ed), None);
}

#[test]
fn an_object_gets_object_entries_and_a_road_road_entries() {
    let mut ed = editor(1);
    let obj = menu(&mut ed, Some(Sel::Object((0, 0), 1)), Some(DVec3::new(100.0, 100.0, 0.0)));
    for d in [Do::AlikeTile, Do::AlikeMap, Do::Hide, Do::Lock, Do::ResetRotation, Do::ResetScale, Do::OntoRoad, Do::LeanGround, Do::Delete, Do::GoTo, Do::Duplicate] {
        assert!(has(&obj, &d), "an object offers {d:?}");
    }
    assert!(has(&obj, &Do::Reveal("Sceneryobjects\\x.sco".into())));
    for d in [Do::Straighten, Do::JoinNext, Do::SplitHere, Do::Level(10), Do::AddTile, Do::LineUp] {
        assert!(!has(&obj, &d), "no {d:?} for an object");
    }
    // (greyed out, saying why)
    assert!(why(&obj, &Do::ResetRotation).is_some(), "it is not turned");
    assert!(why(&obj, &Do::ResetScale).is_some(), "it is not scaled");
    assert!(why(&obj, &Do::Group).is_some(), "one thing alone is no group");
    assert!(why(&obj, &Do::Paste).is_some(), "nothing copied");

    // a road: its own entries; joined after it, a bend (it can be straightened)
    let on_road = DVec3::new(200.5, 60.0, 0.0);
    let road = menu(&mut ed, Some(Sel::Spline((0, 0), 10)), Some(on_road));
    for d in [Do::WholeRoad, Do::Reverse, Do::SplitHere, Do::JoinNext, Do::JoinPrev, Do::Straighten, Do::EvenSlope, Do::LayOnGround, Do::JunctionHere, Do::BayHere, Do::Lock] {
        assert!(has(&road, &d), "a road offers {d:?}");
    }
    assert!(has(&road, &Do::SplineEditor("Splines\\road.sli".into())));
    assert!(has(&road, &Do::CopyProfile("Splines\\road.sli".into())));
    assert!(!has(&road, &Do::Hide), "roads are not hidden");
    assert!(!has(&road, &Do::ResetScale));
    assert_eq!(why(&road, &Do::SplitHere), None, "the click was on it");
    assert_eq!(why(&road, &Do::JoinNext), None);
    assert!(why(&road, &Do::JoinPrev).is_some(), "nothing before it");
    assert_eq!(why(&road, &Do::Straighten), None);
    assert!(why(&road, &Do::BayHere).is_some(), "no models in a test");
    // (the lone straight road: nothing to join, already straight, the click off it)
    let lone = menu(&mut ed, Some(Sel::Spline((0, 0), 20)), Some(DVec3::new(10.0, 10.0, 0.0)));
    assert!(why(&lone, &Do::JoinNext).is_some());
    assert!(why(&lone, &Do::Straighten).is_some());
    assert!(why(&lone, &Do::SplitHere).is_some());
}

#[test]
fn several_things_get_align_group_and_preset() {
    let mut ed = editor(2);
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 2)]);
    let two = menu(&mut ed, Some(Sel::Object((0, 0), 1)), None);
    for d in [Do::LineUp, Do::SpaceEvenly, Do::SameEast, Do::SameNorth, Do::SameHeading, Do::Group, Do::SavePreset, Do::Delete, Do::Deselect, Do::Hide, Do::Lock] {
        assert!(has(&two, &d), "several offer {d:?}");
    }
    assert!(why(&two, &Do::LineUp).is_some(), "two cannot be lined up between the farthest");
    assert_eq!(why(&two, &Do::Group), None);
    assert_eq!(why(&two, &Do::SameEast), None);
    assert!(!has(&two, &Do::Reverse), "no road among them");
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 2), Sel::Object((1, 0), 3), Sel::Spline((0, 0), 20)]);
    let four = menu(&mut ed, Some(Sel::Object((0, 0), 1)), None);
    assert_eq!(why(&four, &Do::LineUp), None);
    assert!(has(&four, &Do::Reverse), "a road among them");
}

#[test]
fn the_ground_and_beside_the_map_get_their_own() {
    let mut ed = editor(1);
    let g = DVec3::new(10.0, 10.0, 0.0);
    let ground = menu(&mut ed, None, Some(g));
    for d in [Do::Paste, Do::Level(5), Do::Level(40), Do::Measure, Do::Pivot, Do::EyeHeight(100), Do::CopyCoords(Coords::Map), Do::CopyCoords(Coords::Tile), Do::TilePick((0, 0)), Do::TileExport((0, 0)), Do::TileRemove((0, 0)), Do::SelectAll] {
        assert!(has(&ground, &d), "the ground offers {d:?}");
    }
    assert!(why(&ground, &Do::TileRemove((0, 0))).is_some(), "the last tile stays");
    assert!(why(&ground, &Do::PlaceHere(String::new())).is_some(), "nothing chosen to place");
    assert!(!has(&ground, &Do::AddTile));
    assert!(!has(&ground, &Do::ShowHidden) && !has(&ground, &Do::UnlockAll), "nothing hidden or locked");
    // (what was used lately is offered to place)
    let lib = Library::default();
    let f = Facts::of(&ed, &lib, Target::Ground(g, (0, 0)), Some(g), &["Sceneryobjects\\tree.sco".to_string()], false);
    assert!(has(&flat(&items(&Target::Ground(g, (0, 0)), &f)), &Do::PlaceHere("Sceneryobjects\\tree.sco".into())));
    // beside the map: a tile can go next to it, not far off
    let next = menu(&mut ed, None, Some(DVec3::new(tile_size() + 5.0, 10.0, 0.0)));
    assert_eq!(why(&next, &Do::AddTile), None);
    let far = menu(&mut ed, None, Some(DVec3::new(tile_size() * 3.5, 10.0, 0.0)));
    assert!(why(&far, &Do::AddTile).is_some());
    // something hidden: the way back is offered
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    ed.hide_selected();
    assert!(has(&menu(&mut ed, None, Some(g)), &Do::ShowHidden));
}

/// Every entry says what it does, has words and an icon; a greyed-out one says why.
#[test]
fn every_entry_has_words_a_hint_and_a_reason_when_greyed_out() {
    let mut ed = editor(2);
    let lib = Library::default();
    let mut all = Vec::new();
    all.extend(menu(&mut ed, Some(Sel::Object((0, 0), 1)), Some(DVec3::new(100.0, 100.0, 0.0))));
    all.extend(menu(&mut ed, Some(Sel::Spline((0, 0), 10)), Some(DVec3::new(200.5, 60.0, 0.0))));
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Spline((0, 0), 20)]);
    all.extend(menu(&mut ed, Some(Sel::Object((0, 0), 1)), None));
    all.extend(menu(&mut ed, None, Some(DVec3::new(10.0, 10.0, 0.0))));
    all.extend(menu(&mut ed, None, Some(DVec3::new(-10.0, 10.0, 0.0))));
    ed.select(None);
    all.extend(menu(&mut ed, None, None));
    assert!(all.len() > 60);
    for (d, w) in &all {
        assert!(!d.label(&lib).is_empty() || matches!(d, Do::PlaceHere(r) if r.is_empty()), "{d:?} has words");
        assert!(!d.help().is_empty(), "{d:?} has a hint");
        let _ = d.icon();
        if let Some(w) = w {
            assert!(!w.is_empty(), "{d:?} greyed out says why");
        }
    }
    // (the keys are the user's: Copy shows its key)
    assert!(!Do::Copy.keys().is_empty());
    assert!(!Do::Delete.keys().is_empty());
}

#[test]
fn the_clipboard_and_window_entries_ask_the_app() {
    let mut ed = editor(1);
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    let t = Target::Object(Sel::Object((0, 0), 1));
    let p = DVec3::new(5.0, 6.0, 0.0);
    let at = Some(p);
    for (d, want) in [
        (Do::Copy, Action::Copy),
        (Do::Cut, Action::Cut),
        (Do::Duplicate, Action::Duplicate),
        (Do::SelectAll, Action::SelectAll),
        (Do::GoTo, Action::FocusSelection),
        (Do::LeanSurface, Action::LeanToSurface),
        (Do::CrossingEditor, Action::CrossingPaths),
        (Do::TileExport((0, 0)), Action::ExportTiles),
    ] {
        let (a, _) = act(&mut ed, d.clone(), t, at);
        assert_eq!(a.len(), 1, "{d:?}");
        assert_eq!(std::mem::discriminant(&a[0]), std::mem::discriminant(&want), "{d:?}");
    }
    let (a, _) = act(&mut ed, Do::Paste, t, at);
    assert!(matches!(a[..], [Action::PasteAt(Some(q))] if q == p), "pasted where the click was");
    let (a, _) = act(&mut ed, Do::Reveal("Sceneryobjects\\x.sco".into()), t, at);
    assert!(matches!(&a[..], [Action::RevealAsset(r)] if r == "Sceneryobjects\\x.sco"));
    let (a, _) = act(&mut ed, Do::SplineEditor("Splines\\road.sli".into()), t, at);
    assert!(matches!(&a[..], [Action::SplineEditor(Some(_))]));
    // MERGE HOOK (presets toolbox): until the presets are merged, "Save as preset…" keeps the
    // selection as a saved group
    let (a, _) = act(&mut ed, Do::SavePreset, Target::Many(2), at);
    assert!(matches!(a[..], [Action::SavedGroups]));
    // the coordinates go to the clipboard
    let (_, clip) = act(&mut ed, Do::CopyCoords(Coords::Map), Target::Ground(p, (0, 0)), at);
    assert_eq!(clip.as_deref(), Some("5.00, 6.00, 0.00"));
    assert!(coords_text(Coords::Tile, DVec3::new(tile_size() + 3.0, 4.0, 1.5)).contains("1, 0: 3.00, 4.00, 1.50"));
}

#[test]
fn hiding_and_locking_last_until_shown_or_unlocked() {
    let mut ed = editor(1);
    let a = Sel::Object((0, 0), 1);
    let road = Sel::Spline((0, 0), 20);
    ed.set_selection(vec![a, road]);
    act(&mut ed, Do::Hide, Target::Many(2), None);
    assert!(ed.view_marks.hidden.contains(&a));
    assert!(!ed.view_marks.hidden.contains(&road), "roads are not hidden");
    assert!(ed.view_marks.skips(a));
    assert!(ed.selection().is_empty(), "what is hidden is let go");
    act(&mut ed, Do::ShowHidden, Target::Nothing, None);
    assert!(ed.view_marks.hidden.is_empty());
    assert_eq!(ed.selection(), vec![a], "shown again and selected");
    ed.set_selection(vec![road]);
    act(&mut ed, Do::Lock, Target::Spline((0, 0), 20), None);
    assert!(ed.view_marks.skips(road));
    act(&mut ed, Do::UnlockAll, Target::Nothing, None);
    assert!(!ed.view_marks.skips(road));
    // (another map: nothing of the last one stays hidden)
    ed.set_selection(vec![a]);
    ed.hide_selected();
    ed.open(flat_map(1));
    assert!(ed.view_marks.hidden.is_empty());
}

#[test]
fn same_type_on_the_tile_or_the_map() {
    let mut ed = editor(2);
    let a = Sel::Object((0, 0), 1);
    ed.set_selection(vec![a]);
    act(&mut ed, Do::AlikeTile, Target::Object(a), None);
    assert_eq!(ed.selection().len(), 2, "the two on its tile");
    act(&mut ed, Do::AlikeMap, Target::Object(a), None);
    assert_eq!(ed.selection().len(), 3, "and the one on the next tile");
}

#[test]
fn road_entries_change_the_road() {
    // straighten: a bend becomes a straight line between its ends
    let mut ed = editor(1);
    let t = Target::Spline((0, 0), 10);
    ed.set_selection(vec![Sel::Spline((0, 0), 10)]);
    let ends = |ed: &Editor| {
        let s = ed.doc.as_ref().unwrap().spline((0, 0), 10).unwrap().clone();
        let c = omsi_geometry::SplineCurve::from_map(&s, DVec2::ZERO);
        (c.point_at(0.0), c.end_point(), s.radius)
    };
    let (a0, b0, r0) = ends(&ed);
    assert!(r0 != 0.0);
    act(&mut ed, Do::Straighten, t, None);
    let (a1, b1, r1) = ends(&ed);
    assert_eq!(r1, 0.0, "straight");
    assert!((a1 - a0).length() < 0.01 && (b1 - b0).length() < 0.01, "its ends stay");
    ed.undo();
    assert_eq!(ends(&ed).2, r0, "one undo step");

    // cut where the click was, then joined again with the piece before
    let mut ed = editor(1);
    ed.set_selection(vec![Sel::Spline((0, 0), 20)]);
    let n = spline_count(&ed);
    act(&mut ed, Do::SplitHere, Target::Spline((0, 0), 20), Some(DVec3::new(400.0, 80.0, 0.0)));
    assert_eq!(spline_count(&ed), n + 1, "two pieces");
    let after = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().find(|s| !s.deleted && s.prev_id == 20).map(|s| s.id).expect("a piece after the first");
    assert!(ed.joinable_previous((0, 0), after).is_some());
    act(&mut ed, Do::JoinPrev, Target::Spline((0, 0), after), None);
    assert_eq!(spline_count(&ed), n, "one piece again");

    // reversed, retyped
    ed.set_selection(vec![Sel::Spline((0, 0), 20)]);
    let h0 = ed.doc.as_ref().unwrap().spline((0, 0), 20).unwrap().heading;
    act(&mut ed, Do::Reverse, Target::Spline((0, 0), 20), None);
    let h1 = ed.doc.as_ref().unwrap().spline((0, 0), 20).unwrap().heading;
    assert!((crate::roads::norm_deg(h1 - h0) - 180.0).abs() < 0.5, "it runs the other way: {h0} → {h1}");
    act(&mut ed, Do::Retype("Splines\\other.sli".into()), Target::Spline((0, 0), 20), None);
    assert_eq!(ed.doc.as_ref().unwrap().spline((0, 0), 20).unwrap().file, "Splines\\other.sli");
    // (its profile copied: the Roads tool draws with it)
    act(&mut ed, Do::CopyProfile("Splines\\third.sli".into()), Target::Spline((0, 0), 20), None);
    assert_eq!(ed.road_type.as_deref(), Some("Splines\\third.sli"));
    assert_eq!(super::run::copied_profile().as_deref(), Some("Splines\\third.sli"));
    // (the whole road: the bend and the piece after it)
    act(&mut ed, Do::WholeRoad, Target::Spline((0, 0), 10), None);
    assert_eq!(ed.selection().len(), 2);
}

#[test]
fn object_entries_change_the_object() {
    let mut ed = editor(2);
    let a = Sel::Object((0, 0), 1);
    let set = |ed: &mut Editor, rot: [f64; 3], file: &str| {
        let o = ed.doc.as_mut().unwrap().object_mut((0, 0), 1).unwrap();
        o.rot = rot;
        o.file = file.into();
    };
    let obj = |ed: &Editor| ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().clone();
    // reset rotation: north and upright, one undo step
    set(&mut ed, [30.0, 5.0, -3.0], "Sceneryobjects\\x.sco");
    ed.set_selection(vec![a]);
    act(&mut ed, Do::ResetRotation, Target::Object(a), None);
    assert!(obj(&ed).rot.iter().all(|r| r.abs() < 1e-6), "{:?}", obj(&ed).rot);
    ed.undo();
    assert!((obj(&ed).rot[0] - 30.0).abs() < 1e-6, "undone at once: {:?}", obj(&ed).rot);
    // reset scale: a scaled copy back to its original
    let scaled = "Sceneryobjects\\x_scaled_2000_2000_2000.sco";
    assert_eq!(crate::scaled::base_of(scaled).1, DVec3::splat(2.0));
    set(&mut ed, [0.0; 3], scaled);
    ed.set_selection(vec![a]);
    let lib = Library::default();
    let f = Facts::of(&ed, &lib, Target::Object(a), None, &[], false);
    assert!(f.scaled);
    act(&mut ed, Do::ResetScale, Target::Object(a), None);
    assert_eq!(obj(&ed).file, "Sceneryobjects\\x.sco");
    // same east: the second moves to the first's east, keeping its north
    ed.set_selection(vec![a, Sel::Object((0, 0), 2)]);
    act(&mut ed, Do::SameEast, Target::Many(2), None);
    let o2 = ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap();
    assert!((o2.pos[0] - 100.0).abs() < 1e-6 && (o2.pos[1] - 130.0).abs() < 1e-6, "{:?}", o2.pos);
    act(&mut ed, Do::SameNorth, Target::Many(2), None);
    let o2 = ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap();
    assert!((o2.pos[1] - 100.0).abs() < 1e-6, "{:?}", o2.pos);
    // group, ungroup
    ed.set_selection(vec![a, Sel::Object((0, 0), 2)]);
    act(&mut ed, Do::Group, Target::Many(2), None);
    assert!(ed.selection_grouped());
    act(&mut ed, Do::Ungroup, Target::Many(2), None);
    assert!(!ed.selection_grouped());
    // deleted
    ed.set_selection(vec![a]);
    act(&mut ed, Do::Delete, Target::Object(a), None);
    assert!(ed.doc.as_ref().unwrap().object((0, 0), 1).is_none());
}

#[test]
fn ground_entries_work_where_the_click_was() {
    let mut ed = editor(1);
    let g = DVec3::new(150.0, 150.0, 0.0);
    // placed there, and noted as used
    let (a, _) = act(&mut ed, Do::PlaceHere("Sceneryobjects\\bench.sco".into()), Target::Ground(g, (0, 0)), Some(g));
    let Some(Sel::Object(k, id)) = ed.selected else { panic!("the new object is selected") };
    let o = ed.doc.as_ref().unwrap().object(k, id).unwrap();
    assert_eq!(o.file, "Sceneryobjects\\bench.sco");
    assert!((o.pos[0] - 150.0).abs() < 1e-6 && (o.pos[1] - 150.0).abs() < 1e-6);
    assert!(matches!(&a[..], [Action::UsedAsset(r)] if r == "Sceneryobjects\\bench.sco"));
    // the ground levelled round the point: a bump 5 m off goes, one 60 m off stays
    let n = (omsi_map::TERRAIN_SAMPLES - 1) as i64;
    let cell = tile_size() / n as f64;
    let at = |ed: &Editor, p: DVec2| ed.doc.as_ref().unwrap().ground(p);
    {
        let doc = ed.doc.as_mut().unwrap();
        let mut h = crate::history::History::default();
        for (x, y) in [(150.0 + 5.0, 150.0), (150.0 + 60.0, 150.0)] {
            crate::editor::set_world_sample(doc, &mut h, (x / cell).round() as i64, (y / cell).round() as i64, n, 3.0);
        }
    }
    let near = DVec2::new(((155.0 / cell).round()) * cell, ((150.0 / cell).round()) * cell);
    let far = DVec2::new(((210.0 / cell).round()) * cell, ((150.0 / cell).round()) * cell);
    assert!(at(&ed, near) > 2.9 && at(&ed, far) > 2.9);
    act(&mut ed, Do::Level(10), Target::Ground(g, (0, 0)), Some(g));
    assert!(at(&ed, near).abs() < 1e-3, "levelled: {}", at(&ed, near));
    assert!(at(&ed, far) > 2.9, "out of reach");
    ed.undo();
    assert!(at(&ed, near) > 2.9, "one undo step");
    // the ruler starts there
    act(&mut ed, Do::Measure, Target::Ground(g, (0, 0)), Some(g));
    assert_eq!(ed.ruler, Some((Some(g), None)));
    // a tile added beside the map, then the tile picked and taken away again
    let beside = DVec3::new(tile_size() + 10.0, 10.0, 0.0);
    act(&mut ed, Do::AddTile, Target::Beyond(beside), Some(beside));
    assert!(ed.doc.as_ref().unwrap().tiles.contains_key(&(1, 0)));
    act(&mut ed, Do::TilePick((1, 0)), Target::Ground(beside, (1, 0)), Some(beside));
    assert_eq!(ed.tool, crate::editor::Tool::Tiles);
    assert_eq!(ed.picked_tile, Some((1, 0)));
    act(&mut ed, Do::TileRemove((1, 0)), Target::Ground(beside, (1, 0)), Some(beside));
    assert!(!ed.doc.as_ref().unwrap().tiles.contains_key(&(1, 0)));
    // (far off the map: no tile, and it says so)
    let far_off = DVec3::new(tile_size() * 4.5, 10.0, 0.0);
    act(&mut ed, Do::AddTile, Target::Beyond(far_off), Some(far_off));
    assert_eq!(ed.doc.as_ref().unwrap().tiles.len(), 1);
}

#[test]
fn the_camera_entries_move_the_camera() {
    let mut ed = editor(1);
    let mut cam = crate::camera::Camera::default();
    let p = DVec3::new(300.0, 300.0, 4.0);
    let lib = Library::default();
    let mut actions = Vec::new();
    let mut r = Run { ed: &mut ed, lib: &lib, assets: None, cam: Some(&mut cam), actions: &mut actions, clipboard: None };
    run(&Do::EyeHeight(100), Target::Ground(p, (0, 0)), Some(p), &mut r);
    assert_eq!(cam.target, p);
    assert!((cam.wanted_eye().z - (p.z + 100.0)).abs() < 0.5, "the eye 100 m above: {}", cam.wanted_eye().z);
    let mut r = Run { ed: &mut ed, lib: &lib, assets: None, cam: Some(&mut cam), actions: &mut actions, clipboard: None };
    let q = DVec3::new(320.0, 310.0, 0.0);
    run(&Do::Pivot, Target::Ground(q, (0, 0)), Some(q), &mut r);
    assert!((cam.target - q).length() < 1e-6, "turns round the new point");
}

/// Where a text was drawn (the first shape carrying it).
fn text_at(out: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
    fn walk(s: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match s {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => Some(t.pos + t.galley.rect.center().to_vec2()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
            _ => None,
        }
    }
    out.shapes.iter().find_map(|c| walk(&c.shape, needle))
}

/// The menu drawn without a window: it stays open over frames, a click on an entry does it
/// and closes the menu, a submenu opens on hover, Esc closes it.
#[test]
fn the_menu_draws_and_a_click_does_the_entry() {
    let mut ed = editor(1);
    let a = Sel::Object((0, 0), 1);
    ed.set_selection(vec![a]);
    let lib = Library::default();
    let ctx = egui::Context::default();
    ctx.set_fonts(crate::icons::fonts());
    let open = || Some(crate::ui_menu::ViewMenu { at: egui::pos2(100.0, 100.0), ground: Some(DVec3::new(100.0, 100.0, 0.0)), hit: Some(a) });
    let mut menu = open();
    let frame = |ed: &mut Editor, menu: &mut Option<crate::ui_menu::ViewMenu>, events: Vec<egui::Event>| {
        let mut actions = Vec::new();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), events, ..Default::default() };
        let out = ctx.run_ui(input, |ui| {
            let mut r = Run { ed: &mut *ed, lib: &lib, assets: None, cam: None, actions: &mut actions, clipboard: None };
            super::show(ui.ctx(), menu, &mut r, &[]);
        });
        (out, actions)
    };
    let mut out = None;
    for _ in 0..3 {
        out = Some(frame(&mut ed, &mut menu, Vec::new()).0);
    }
    assert!(menu.is_some(), "it stays open");
    let out = out.unwrap();
    // (its words are drawn: the entries and the submenus)
    for w in [Do::Copy.label(&lib), Do::Hide.label(&lib), Do::GoTo.label(&lib), "Select".to_string(), "Align".to_string()] {
        assert!(text_at(&out, &w).is_some(), "{w} is in the menu");
    }
    // a submenu opens on hover: its entries are drawn
    let align = text_at(&out, "Align").unwrap();
    let mut sub = None;
    for _ in 0..3 {
        sub = Some(frame(&mut ed, &mut menu, vec![egui::Event::PointerMoved(align)]).0);
    }
    assert!(text_at(&sub.unwrap(), &Do::LeanGround.label(&lib)).is_some(), "Align shows its entries on hover");
    // a click on Copy: the app is asked to copy, the menu goes
    let copy = text_at(&out, &Do::Copy.label(&lib)).unwrap();
    let click = |pressed| egui::Event::PointerButton { pos: copy, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(&mut ed, &mut menu, vec![egui::Event::PointerMoved(copy)]);
    frame(&mut ed, &mut menu, vec![click(true)]);
    let (_, actions) = frame(&mut ed, &mut menu, vec![click(false)]);
    assert!(matches!(actions[..], [Action::Copy]), "{} actions", actions.len());
    assert!(menu.is_none(), "a choice closes it");
    // Esc closes it
    menu = open();
    frame(&mut ed, &mut menu, Vec::new());
    frame(&mut ed, &mut menu, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    assert!(menu.is_none(), "Esc closes it");
    // a press elsewhere in the view closes it
    menu = open();
    frame(&mut ed, &mut menu, Vec::new());
    let off = egui::pos2(900.0, 700.0);
    frame(&mut ed, &mut menu, vec![egui::Event::PointerMoved(off), egui::Event::PointerButton { pos: off, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
    assert!(menu.is_none(), "a press off it closes it");
}
