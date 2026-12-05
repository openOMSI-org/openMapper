use glam::{DVec2, DVec3};
use omsi_map::{EntryPoint, MapObject, SplineAttachment};

use super::place::{self, End};
use super::*;
use crate::doc::{Document, Sel};
use crate::editor::preset_tool::Placing;
use crate::editor::Editor;
use crate::library::Library;
use crate::selection::tests::{add_object, add_spline, flat_map};

fn no_assets() -> crate::assets::Assets {
    crate::assets::Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"))
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("openmapper-presets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A stop with its sign hanging on it, a start point, and a road of two linked pieces with a
/// row of lamps, linked at its start to a road left behind.
fn sample_doc() -> Document {
    let mut doc = flat_map(2);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    add_object(&mut doc, (0, 0), 4, 104.0, 96.0);
    add_spline(&mut doc, (0, 0), 2, 90.0, 80.0, 0.0, 20.0, 9, 3);
    add_spline(&mut doc, (0, 0), 3, 90.0, 100.0, 0.0, 20.0, 2, 0);
    add_spline(&mut doc, (0, 0), 9, 90.0, 60.0, 0.0, 20.0, 0, 2);
    let t = doc.tiles.get_mut(&(0, 0)).unwrap();
    t.tile.spline_attachments.push(SplineAttachment { file: "Sceneryobjects\\lamp.sco".into(), id: 5, spline_index: 1, interval: 10.0, range: 20.0, ..Default::default() });
    t.tile.attach_objects.push(MapObject { file: "Sceneryobjects\\sign.sco".into(), id: 6, parent_id: Some(1), ..Default::default() });
    doc.global.entry_points.push(EntryPoint { object_id: 4, name: "Depot".into(), ..Default::default() });
    doc
}

fn selection() -> Vec<Sel> {
    vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 4), Sel::Spline((0, 0), 2), Sel::Spline((0, 0), 3)]
}

/// The preset a selection makes, as the toolbox's "Save as preset…" makes it.
fn preset_of(doc: &Document, sels: &[Sel]) -> (Meta, Tile) {
    let clip = crate::clipboard::copy(doc, sels, |_| false);
    let mut tile = clip.to_tile();
    place::own_links_only(&mut tile);
    let mut meta = Meta::new("Stop with road", "Stops", &["tram, shelter".into(), " city ".into(), "Tram".into()]);
    meta.describe(&tile, &clip.entries());
    (meta, tile)
}

#[test]
fn a_preset_survives_its_files() {
    let doc = sample_doc();
    let (meta, tile) = preset_of(&doc, &selection());
    assert_eq!(meta.tags, ["tram", "shelter", "city"], "trimmed, split at commas, each once");
    assert_eq!(meta.entries, [EntryName { object: 4, name: "Depot".into() }]);
    assert_eq!(meta.files, ["Sceneryobjects\\lamp.sco", "Sceneryobjects\\sign.sco", "Sceneryobjects\\x.sco", "Splines\\road.sli"]);
    assert_eq!((meta.objects, meta.splines), (4, 2));
    // (the link to the road left behind is let go; the one between the two pieces kept)
    let first = tile.splines.iter().find(|s| s.id == 2).unwrap();
    assert_eq!((first.prev_id, first.next_id), (0, 3));
    let base = temp("roundtrip");
    let root = base.join("presets");
    let dir = save_new(&root, &meta, &tile, Some(&[1, 2, 3])).unwrap();
    // a second of the same name goes beside it
    let dir2 = save_new(&root, &meta, &tile, None).unwrap();
    assert_ne!(dir, dir2);
    let listed = list(&root);
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].meta, meta);
    let back = read_content(&dir).unwrap();
    assert_eq!(back.objects.len(), tile.objects.len());
    assert_eq!(back.attach_objects.len(), 1);
    assert_eq!(back.spline_attachments.len(), 1);
    for (a, b) in tile.splines.iter().zip(&back.splines) {
        assert_eq!((a.id, a.prev_id, a.next_id, &a.file), (b.id, b.prev_id, b.next_id, &b.file));
        assert!(a.pos.iter().zip(b.pos).all(|(p, q)| (p - q).abs() < 1e-6), "{:?} {:?}", a.pos, b.pos);
        assert!((a.length - b.length).abs() < 1e-9 && (a.heading - b.heading).abs() < 1e-9);
    }
    for (a, b) in tile.objects.iter().zip(&back.objects) {
        assert_eq!((a.id, &a.file), (b.id, &b.file));
        assert!(a.pos.iter().zip(b.pos).all(|(p, q)| (p - q).abs() < 1e-6));
    }
    // the text written is the text read again
    assert_eq!(content_text(&back), content_text(&tile));
    assert_eq!(std::fs::read(dir.join("thumb.png")).unwrap(), [1, 2, 3]);
    // shared as one file and taken in elsewhere: the same
    let out = base.join("shared.ompreset");
    export(&dir, &out).unwrap();
    let other = temp("roundtrip-other");
    let got = import(&out, &other).unwrap();
    assert_eq!(read_meta(&got).unwrap(), meta);
    assert_eq!(std::fs::read(got.join("content.map")).unwrap(), std::fs::read(dir.join("content.map")).unwrap());
    // (taken in twice: beside the first, never over it)
    assert_ne!(import(&out, &other).unwrap(), got);
    // deleted: into the bin beside the presets' folder
    delete(&dir2).unwrap();
    assert!(!dir2.exists());
    assert_eq!(list(&root).len(), 1);
    assert_eq!(base.join("bin").join("presets").read_dir().unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn a_file_that_is_not_a_preset_is_refused() {
    let root = temp("refused");
    let f = root.join("x.ompreset");
    {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
        z.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"hello").unwrap();
        z.finish().unwrap();
    }
    assert!(import(&f, &root.join("presets")).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

/// Put down turned a quarter clockwise: each thing's place turned round the cursor, its
/// heading a quarter on; the pieces still linked to each other, the hanging sign and the row on
/// the new copies, the start point named; one undo takes all of it away.
#[test]
fn a_preset_goes_down_turned_in_one_step() {
    let (meta, tile) = preset_of(&sample_doc(), &selection());
    let mut ed = Editor::default();
    let mut doc = flat_map(2);
    add_object(&mut doc, (0, 0), 50, 10.0, 10.0);
    ed.open(doc);
    let lib = Library::default();
    ed.start_placing(Placing::new("stop", meta.clone(), tile.clone(), Vec::new()));
    assert!(ed.placing().is_some());
    ed.rotate(90.0);
    ed.cursor = Some(DVec3::new(150.0, 150.0, 0.0));
    let before = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len();
    ed.left_press(&mut no_assets(), &lib, false);
    let doc = ed.doc.as_ref().unwrap();
    let placed = ed.selection();
    assert_eq!(placed.len(), 4);
    // the stop: 100,100 was its place, the middle the selection's (98, 95)... its offset
    // turned a quarter clockwise round the cursor
    let mid = crate::selection::centre(&sample_doc(), &selection()).unwrap();
    let off = DVec2::new(100.0, 100.0) - mid;
    let want = DVec2::new(150.0, 150.0) + crate::selection::turn_point(off, DVec2::ZERO, 90.0);
    let stop = placed.iter().find_map(|s| if let Sel::Object(k, id) = *s { doc.object(k, id).filter(|o| o.file.ends_with("x.sco") && !doc.global.entry_points.iter().any(|e| e.object_id == id)).map(|o| (k, o.clone())) } else { None }).unwrap();
    let at = crate::doc::tile_origin(stop.0) + DVec2::new(stop.1.pos[0], stop.1.pos[1]);
    assert!((at - want).length() < 1e-6, "{at} {want}");
    assert!((stop.1.rot[0] - 90.0).abs() < 1e-9);
    // the two pieces: turned, still one after the other, linked only to each other
    let pieces: Vec<&omsi_map::MapSpline> = placed.iter().filter_map(|s| if let Sel::Spline(k, id) = *s { doc.spline(k, id) } else { None }).collect();
    assert_eq!(pieces.len(), 2);
    assert!(pieces.iter().all(|s| (s.heading - 90.0).abs() < 1e-9));
    assert_eq!((pieces[0].prev_id, pieces[0].next_id), (0, pieces[1].id));
    assert_eq!((pieces[1].prev_id, pieces[1].next_id), (pieces[0].id, 0));
    let end = omsi_geometry::SplineCurve::from_map(pieces[0], crate::doc::tile_origin(placed.iter().find_map(|s| if let Sel::Spline(k, _) = s { Some(*k) } else { None }).unwrap())).end_point();
    let next = DVec2::new(pieces[1].pos[0], pieces[1].pos[1]) + crate::doc::tile_origin(crate::doc::tile_of(end.truncate()));
    assert!((end.truncate() - next).length() < 1e-6, "the second piece starts where the first ends");
    // the row and the sign came along, on the new copies
    let rows: usize = doc.tiles.values().map(|t| t.tile.spline_attachments.len()).sum();
    let signs: usize = doc.tiles.values().map(|t| t.tile.attach_objects.len()).sum();
    assert_eq!((rows, signs), (1, 1));
    assert!(doc.global.entry_points.iter().any(|e| e.name.starts_with("Depot")));
    // still being put down (a click picks it, the next clicks put more), and one undo takes it away
    assert!(ed.placing().is_some());
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    let doc = ed.doc.as_ref().unwrap();
    assert_eq!(doc.tiles[&(0, 0)].tile.objects.len(), before);
    assert!(doc.tiles.values().all(|t| t.tile.splines.is_empty() && t.tile.attach_objects.is_empty()));
    // Esc (or a right click) ends it
    assert!(!ed.right_click());
    assert!(ed.placing().is_none());
}

#[test]
fn turning_a_preset_turns_places_and_headings_clockwise() {
    let mut t = Tile::default();
    t.objects.push(MapObject { file: "a.sco".into(), id: 1, pos: [10.0, 0.0, 0.5], rot: [0.0, 2.0, 3.0], ..Default::default() });
    t.splines.push(omsi_map::MapSpline { file: "r.sli".into(), id: 2, pos: [0.0, 10.0, 1.0], heading: 350.0, length: 5.0, ..Default::default() });
    let r = place::turned(&t, 90.0);
    // east goes south, north goes east; heights, pitch and bank stay
    assert!((r.objects[0].pos[0]).abs() < 1e-9 && (r.objects[0].pos[1] + 10.0).abs() < 1e-9);
    assert_eq!(r.objects[0].pos[2], 0.5);
    assert_eq!(r.objects[0].rot, [90.0, 2.0, 3.0]);
    assert!((r.splines[0].pos[0] - 10.0).abs() < 1e-9 && r.splines[0].pos[1].abs() < 1e-9);
    assert!((r.splines[0].heading - 80.0).abs() < 1e-9, "350 + 90 comes round to 80");
    // a whole turn is where it was
    let back = place::turned(&place::turned(&r, 180.0), 90.0);
    assert!((back.objects[0].pos[0] - 10.0).abs() < 1e-9 && back.objects[0].pos[1].abs() < 1e-9);
}

/// A road of the map ends at (100, 120) running north. A preset's piece, its middle a little
/// beside and turned 10° off, is caught: turned to run on straight, moved so its start is the
/// road's end, raised to the road's height; put down, the two are linked.
#[test]
fn a_free_end_is_caught_by_a_road_end_and_linked() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 7, 100.0, 100.0, 0.0, 20.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].pos[2] = 2.0;
    let mut t = Tile::default();
    // (the piece's start 5 m behind its middle)
    t.splines.push(omsi_map::MapSpline { file: "Splines\\road.sli".into(), id: 1, pos: [0.0, -5.0, 0.0], heading: 0.0, length: 10.0, ..Default::default() });
    let ends = place::free_ends(&t);
    assert_eq!(ends.len(), 2);
    assert_eq!(ends[0], End { pos: DVec3::new(0.0, -5.0, 0.0), out: 180.0, index: 0, at_end: false });
    let catches: Vec<(DVec3, f64)> = place::map_free_ends(&doc, DVec2::new(100.0, 125.0), 30.0, &Default::default()).into_iter().map(|e| (e.0, e.1)).collect();
    assert_eq!(catches.len(), 2, "both ends of the lone road");
    let pose = place::catch(&ends, DVec2::new(101.5, 126.0), 10.0, &catches).expect("caught");
    assert!(pose.turn.abs() < 1e-9 || (pose.turn - 360.0).abs() < 1e-9, "{}", pose.turn);
    assert!((pose.at - DVec3::new(100.0, 125.0, 2.0)).length() < 1e-9, "{}", pose.at);
    assert_eq!(pose.caught, Some(DVec3::new(100.0, 120.0, 2.0)));
    // too far, or facing away: not caught
    assert!(place::catch(&ends, DVec2::new(110.0, 126.0), 0.0, &catches).is_none());
    assert!(place::catch(&ends, DVec2::new(100.0, 126.0), 90.0, &catches).is_none());
    // put down there: linked both ways
    let mut ed = Editor::default();
    ed.open(doc);
    let meta = Meta::new("Piece", "Streets", &[]);
    ed.start_placing(Placing::new("piece", meta, t, Vec::new()));
    ed.cursor = Some(DVec3::new(101.5, 126.0, 0.0));
    ed.left_press(&mut no_assets(), &Library::default(), false);
    let doc = ed.doc.as_ref().unwrap();
    let Some(Sel::Spline(k, id)) = ed.selection().first().copied() else { panic!() };
    let s = doc.spline(k, id).unwrap();
    assert_eq!(s.prev_id, 7);
    assert!((s.pos[2] - 2.0).abs() < 1e-9, "at the road's height");
    assert_eq!(doc.spline((0, 0), 7).unwrap().next_id, id);
    // one undo: the link on the road it joined goes too
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert_eq!(ed.doc.as_ref().unwrap().spline((0, 0), 7).unwrap().next_id, 0);
}

/// What the install lacks is listed, and left out only when asked: a spline left out stays in
/// the list marked gone (its rows name it by its place) and the links to it are let go.
#[test]
fn what_is_missing_is_listed_and_left_out_only_when_asked() {
    let (meta, tile) = preset_of(&sample_doc(), &selection());
    let has = |f: &str| !f.ends_with("road.sli") && !f.ends_with("sign.sco");
    let missing = missing(&meta.files, has);
    assert_eq!(missing, ["Sceneryobjects\\sign.sco", "Splines\\road.sli"]);
    let mut p = Placing::new("stop", meta, tile.clone(), missing);
    assert_eq!(p.content().splines.iter().filter(|s| !s.deleted).count(), 2, "kept unless asked");
    p.leave_out_missing = true;
    let c = p.content();
    assert!(c.splines.iter().all(|s| s.deleted && s.prev_id == 0 && s.next_id == 0));
    assert!(c.attach_objects.is_empty());
    assert_eq!(c.objects.len(), 2);
}

#[test]
fn favourites_and_the_recently_used() {
    let mut m = Marks::default();
    for id in ["a", "b", "c", "a"] {
        m.used(id);
    }
    assert_eq!(m.recent, ["a", "c", "b"]);
    for i in 0..20 {
        m.used(&i.to_string());
    }
    assert_eq!(m.recent.len(), RECENT);
    m.toggle_favourite("x");
    m.toggle_favourite("y");
    m.toggle_favourite("x");
    assert_eq!(m.favourites, ["y"]);
    m.keep_only(&["19", "y"]);
    assert_eq!((m.favourites.len(), m.recent.as_slice()), (1, &["19".to_string()][..]));
    let root = temp("marks");
    m.save(&root).unwrap();
    assert_eq!(Marks::load(&root), m);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_search_finds_every_word_anywhere() {
    let mut m = Meta::new("Tram stop", "Stops", &["shelter".into()]);
    m.description = "with a bench".into();
    assert!(m.matches("tram SHELTER"));
    assert!(m.matches("bench stops"));
    assert!(!m.matches("tram bus"));
    assert_eq!(folder_name(" a/b:c? "), "a_b_c_");
    assert_eq!(folder_name("..."), "preset");
}

/// The picture shows the road (grey) and the house (its colour) on the ground's green.
#[test]
fn the_picture_draws_what_the_preset_holds() {
    let (_, tile) = preset_of(&sample_doc(), &selection());
    let img = thumb::draw(&tile, &|_, spline| if spline { thumb::Look { category: Some(crate::library::Category::Roads), half_width: 3.5, outline: None } } else { thumb::Look { outline: Some((DVec2::splat(-2.0), DVec2::splat(2.0))), ..Default::default() } });
    assert_eq!(img.dimensions(), (thumb::SIZE, thumb::SIZE));
    let ground = *img.get_pixel(0, 0);
    let road = img.pixels().filter(|p| p.0[0] < 100 && p.0[1] < 100 && p.0[2] < 110).count();
    let house = img.pixels().filter(|p| p.0[0] > 180 && p.0[1] < 140 && p.0[2] < 110).count();
    assert!(road > 500 && house > 50, "road {road}, house {house}");
    assert_ne!(ground.0, [86, 90, 97, 255]);
    let png = thumb::png(&img);
    assert_eq!(&png[1..4], b"PNG");
}

/// The groups kept by earlier versions become presets once, the files going to the bin.
#[test]
fn kept_groups_become_presets() {
    let base = temp("adopt");
    let groups = base.join("groups");
    std::fs::create_dir_all(&groups).unwrap();
    let doc = sample_doc();
    let clip = crate::clipboard::copy(&doc, &selection(), |_| false);
    std::fs::write(groups.join("Stop.map"), crate::doc::save::utf16(&crate::doc::save::tile_text(&clip.to_tile()))).unwrap();
    let root = base.join("presets");
    assert_eq!(adopt_groups(&groups, &root, "Groups", |_| None), 1);
    let l = list(&root);
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].meta.name.as_str(), l[0].meta.category.as_str(), l[0].meta.splines), ("Stop", "Groups", 2));
    assert!(!groups.join("Stop.map").exists());
    assert!(base.join("bin").join("groups").join("Stop.map").exists());
    assert_eq!(adopt_groups(&groups, &root, "Groups", |_| None), 0);
    let _ = std::fs::remove_dir_all(&base);
}
