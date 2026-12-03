//! What openMapper writes, pinned byte for byte: a sample map's tiles, ground, painting and
//! global.cfg, a road made in the road maker, a junction's object and the timetable's files.
//! Changes of structure must leave these as they are; a change meant to alter a file updates its
//! hash here, on purpose. The program's version in the files' headers is left out.

use std::collections::BTreeMap;
use std::path::Path;

use glam::{DVec2, DVec3};

use crate::doc::tests::{sample_map, scratch};

/// A file's bytes without the version that wrote it (UTF-16 text read as text first).
fn normal(bytes: &[u8]) -> Vec<u8> {
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).into_bytes()
    } else {
        bytes.to_vec()
    };
    let v = env!("CARGO_PKG_VERSION").as_bytes();
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(v) {
            out.extend_from_slice(b"<version>");
            i += v.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// Every file under `dir` (relative path, `/`) and its normalised content's hash.
fn hashes(dir: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, String>) {
        let mut entries: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(rel, crate::vcs::hash(&normal(&std::fs::read(&p).unwrap()))[..16].to_string());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// `actual` against the pinned table, the whole of it shown when they differ (to pin anew).
fn check(what: &str, actual: &BTreeMap<String, String>, pinned: &[(&str, &str)]) {
    let pinned: BTreeMap<String, String> = pinned.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    if *actual != pinned {
        let table: String = actual.iter().map(|(k, v)| format!("        (\"{k}\", \"{v}\"),\n")).collect();
        panic!("{what} is not written as it was pinned. Now:\n{table}");
    }
}

#[test]
fn the_sample_map_is_written_byte_for_byte() {
    let _map = crate::doc::one_map();
    let roots = scratch("golden-map");
    let mut doc = sample_map(&roots);
    crate::doc::save(&mut doc).unwrap();
    let first = hashes(&doc.dir);
    check(
        "the sample map",
        &first,
        &[
            ("global.cfg", "18eb8ebd4d95d0f1"),
            ("texture/map/tile_0_0.map.1.dds", "59d8931ec70c68be"),
            ("tile_0_-1.map", "80fb9b50d77f43a8"),
            ("tile_0_-1.map.terrain", "5d35d8d8f007fd6a"),
            ("tile_0_0.map", "c514e61f87160d21"),
            ("tile_0_0.map.terrain", "583e455ee83ee853"),
            ("tile_0_0.map.water", "7948646de6d99b40"),
            ("tile_1_0.map", "22ff3fd7ab29d096"),
            ("tile_1_0.map.terrain", "5d35d8d8f007fd6a"),
        ],
    );
    // read and saved whole again, nothing changes
    let mut again = crate::doc::Document::load(&roots, &doc.dir.join("global.cfg"), |_| {}).unwrap();
    again.tiles.values_mut().for_each(|t| t.dirty = true);
    again.global_dirty = true;
    crate::doc::save(&mut again).unwrap();
    assert_eq!(hashes(&doc.dir), first, "a map read and saved again is written otherwise");
    let _ = std::fs::remove_dir_all(&roots.content);
}

#[test]
fn a_made_road_is_written_byte_for_byte() {
    let dir = std::env::temp_dir().join(format!("om-golden-road-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tex = dir.join("asph.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([80, 80, 80, 255])).save(&tex).unwrap();
    let side = dir.join("side.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([150, 150, 150, 255])).save(&side).unwrap();
    let spec = crate::road_maker::RoadSpec { name: "Main street 4".into(), lanes_fwd: 2, lanes_back: 1, lane_width: 3.25, median: 1.0, footway: 2.5, kerb: 0.15, roadway_tex: tex, footway_tex: side, ..Default::default() };
    let content = dir.join("content");
    spec.write(&content).unwrap();
    // (the road's own settings name where its textures came from, here a folder of this run:
    // they are read back instead)
    let sli = content.join("Splines/openMapper/Main_street_4.sli");
    assert_eq!(crate::road_maker::RoadSpec::of(&sli).unwrap(), spec);
    let mut files = hashes(&content);
    files.remove("Splines/openMapper/Main_street_4.road.json");
    check(
        "a made road",
        &files,
        &[
            ("Splines/openMapper/Main_street_4.sli", "d61ce30870140af0"),
            ("Splines/openMapper/texture/asph.png", "65b243dd7ba46bc0"),
            ("Splines/openMapper/texture/side.png", "224dc68a2c96b5fc"),
        ],
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A T junction of a plain two-lane road, made in a content folder of its own.
fn junction_files(name: &str) -> BTreeMap<String, String> {
    let _map = crate::doc::one_map();
    let roots = scratch(name);
    let content = roots.content.clone();
    std::fs::create_dir_all(content.join("Sceneryobjects")).unwrap();
    let mut doc = crate::selection::tests::flat_map(1);
    doc.dir = content.join("maps").join("golden");
    let mut assets = crate::assets::Assets::new(roots.omsi.clone(), content.clone());
    let lane = |x: f32, direction: i32| omsi_scenery::PathDef { kind: 0, start: [x, 0.0, 0.0], width: 3.0, direction, ..Default::default() };
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile { texture: 0, points: vec![omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() }, omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() }] }],
            paths: vec![lane(2.0, 0), lane(-2.0, 1)],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    let centre = DVec2::new(100.0, 100.0);
    let mut arms = Vec::new();
    for (out, id) in [(0.0, 1), (90.0, 2), (270.0, 3)] {
        let p = centre + crate::roads::dir(out) * 10.0;
        crate::selection::tests::add_spline(&mut doc, (0, 0), id, p.x, p.y, out, 20.0, 0, 0);
        arms.push(crate::junction::Arm { key: (0, 0), id, at_end: false });
    }
    crate::junction::make_with(&mut doc, &mut assets, &content, None, DVec3::new(centre.x, centre.y, 0.0), &arms, &Default::default()).unwrap();
    let out = hashes(&content.join("Sceneryobjects"));
    let _ = std::fs::remove_dir_all(&content);
    out
}

#[test]
fn a_junction_object_is_written_byte_for_byte() {
    let a = junction_files("golden-junction-a");
    assert_eq!(junction_files("golden-junction-b"), a, "the same junction made twice is written otherwise");
    check(
        "a junction",
        &a,
        &[
            ("openMapper/golden/junction_ea74fc751985d6a9.sco", "298071f51aa414bf"),
            ("openMapper/golden/model/junction_ea74fc751985d6a9.x", "e0f4faaa0b3eb311"),
        ],
    );
}

#[test]
fn the_timetable_files_are_written_byte_for_byte() {
    use omsi_timetable::{BusStopEntry, Line, StnLink, StnLinkEntry, Tour, TourTrip, Track, TrackEntry, Trip, TripProfile};
    use crate::timetable as tt;
    let stops = vec![
        BusStopEntry { name: "Rathaus".into(), group: 0, object_id: 7, params: [1.5, 0.0, 12.25] },
        BusStopEntry { name: "Bahnhof Süd".into(), group: 1, object_id: 9, params: [0.0, 2.0, 3.0] },
    ];
    let links = vec![StnLink { length: 412.375, from_id: 7, to_id: 9, params: [0.0, 1.0, 2.0, 3.0, 4.0, 5.0], entries: vec![StnLinkEntry { values: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0] }] }];
    let trip = Trip {
        name: "34_Rathaus".into(),
        display_name: String::new(),
        terminus: "Bahnhof Süd".into(),
        line: "34".into(),
        stations: vec![7, 9],
        profiles: vec![TripProfile { name: "Normal".into(), factor: 1.0, man_arr_time: vec![(1, 2.5)], man_dep_time: vec![(0, 0.0)], other_stopping: vec![(1, 1)] }],
        ..Default::default()
    };
    let track = Track { entries: vec![TrackEntry { values: vec![0.0, 1.0, 2.0, 3.5] }], ..Default::default() };
    let line = Line { name: "34".into(), user_allowed: true, priority: 2, tours: vec![Tour { number: "1".into(), ai_group: "Bus".into(), extra: String::new(), trips: vec![TourTrip { trip: "34_Rathaus".into(), profile: 0, departure: 365.5 }] }], ..Default::default() };
    let files: BTreeMap<String, String> = [
        ("Busstops.cfg", tt::busstops_text(&stops)),
        ("StnLinks.cfg", tt::stnlinks_text(&links, &stops)),
        ("34_Rathaus.ttp", tt::trip_text(&trip)),
        ("34_Rathaus.ttr", tt::track_text(&track)),
        ("34.ttl", tt::line_text(&line)),
    ]
    .into_iter()
    .map(|(n, t)| (n.to_string(), crate::vcs::hash(&normal(&tt::encode(&t)))[..16].to_string()))
    .collect();
    check(
        "the timetable",
        &files,
        &[
            ("34.ttl", "f7edb8646fcea9a8"),
            ("34_Rathaus.ttp", "e779b1b0ea054a71"),
            ("34_Rathaus.ttr", "ed10f65b6fe5c49d"),
            ("Busstops.cfg", "1cbc0f66e9303ea1"),
            ("StnLinks.cfg", "f43ad22e076b3096"),
        ],
    );
}
