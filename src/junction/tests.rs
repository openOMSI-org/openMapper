#[test]
fn options_are_read_back_from_the_line_written() {
    let o = Options { lights: true, main_green: 42.0, side_green: 17.0, crossings: vec![90.0, 270.5], fork: true };
    let text = format!("{}\r\n\r\n[friendlyname]\r\nJunction 1\r\n", o.line());
    let back = Options::parse(&text);
    assert_eq!(back.lights, true);
    assert_eq!((back.main_green, back.side_green), (42.0, 17.0));
    assert!(back.crossing_at(91.0) && back.crossing_at(270.0) && !back.crossing_at(0.0));
    assert!(back.fork);
    assert!(!Options::default().line().contains("fork"), "a junction says nothing of forks");
    assert_eq!(Options::parse("[friendlyname]\nx"), Options::default());
}

/// A one-way road of two lanes with a slip road leaving it to the right: the slip road
/// takes the right lane, blinking right (3, as a right turn here); the road on takes both,
/// blinking not. As a Y, each branch blinks its own way (the left one 2).
#[test]
fn a_fork_sends_each_lane_into_the_branch_on_its_side() {
    let lane = |arm: usize, x: f64, y: f64, flow: f64, side: f64, incoming: bool| LaneEnd { arm, pos: DVec3::new(x, y, 0.0), flow, kind: 0, width: 3.5, side, incoming };
    let exit = |slip_out: f64, main_out: f64| {
        vec![
            // (the road, coming in from the south)
            lane(0, 1.75, 0.0, 0.0, 1.75, true),
            lane(0, -1.75, 0.0, 0.0, -1.75, true),
            // (going on north, and the slip road beside it to the east)
            lane(1, 1.75, 30.0, main_out, -1.75, false),
            lane(1, -1.75, 30.0, main_out, 1.75, false),
            lane(2, 9.0, 30.0, slip_out, 0.0, false),
        ]
    };
    let lanes = exit(20.0, 0.0);
    let ways: Vec<(f64, usize, f64, i32)> = fork_ways(&lanes, 3).unwrap().into_iter().map(|(a, b, k, _)| (a.pos.x, b.arm, b.pos.x, k)).collect();
    assert_eq!(ways.len(), 3, "{ways:?}");
    assert!(ways.contains(&(1.75, 2, 9.0, 3)), "{ways:?}");
    assert!(ways.contains(&(1.75, 1, 1.75, 0)) && ways.contains(&(-1.75, 1, -1.75, 0)), "{ways:?}");
    // (a Y: the left branch turned 15° left)
    let lanes = exit(15.0, 345.0);
    let blink: Vec<(usize, i32)> = fork_ways(&lanes, 3).unwrap().into_iter().map(|(_, b, k, _)| (b.arm, k)).collect();
    assert!(blink.iter().all(|(arm, k)| *k == if *arm == 2 { 3 } else { 2 }), "{blink:?}");
    // (made with the paths: none from a branch into the other, nor a lane crossing over)
    let recs = paths(&lanes, DVec3::ZERO, &[None; 3], true);
    assert_eq!(recs.iter().filter(|r| r.kind == 0).map(|r| r.blinker).collect::<std::collections::BTreeSet<_>>(), [2, 3].into());
}

/// The roadway of a plate whose streets come in offset (a Z, seen from its middle bending
/// back on itself) is cut into triangles that cover it once: fanned from the middle, they
/// folded over one another and over its footways (#152). An outline seen whole from its
/// middle is fanned as before.
#[test]
fn an_offset_junctions_roadway_covers_it_once() {
    let ring: Vec<DVec3> = [(-30.0, -6.0), (-6.0, -6.0), (-6.0, -20.0), (6.0, -20.0), (6.0, 6.0), (30.0, 6.0), (30.0, 20.0), (-6.0, 20.0)]
        .map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec();
    // (shifted so its middle sees part of the outline from behind)
    let ring: Vec<DVec3> = ring.iter().map(|p| *p + DVec3::new(0.0, -3.0, 0.0)).chain(std::iter::once(DVec3::new(-30.0, -9.0, 0.0))).collect();
    let area = |t: &[DVec3; 3]| (t[1] - t[0]).truncate().perp_dot((t[2] - t[0]).truncate()) / 2.0;
    let shoelace = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f64>() / 2.0;
    let tris = roadway_tris(&ring, DVec3::new(5.0, 10.0, 0.0));
    assert!(tris.iter().all(|t| area(t) > -1e-9), "every one counter-clockwise");
    assert!((tris.iter().map(area).sum::<f64>() - shoelace).abs() < 1e-6, "once over: {} against {shoelace}", tris.iter().map(area).sum::<f64>());
    // (a square round its middle: the fan, as it always was)
    let square: Vec<DVec3> = [(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0)].map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec();
    let fan = roadway_tris(&square, DVec3::ZERO);
    assert_eq!(fan.len(), 4);
    assert!(fan.iter().all(|t| t[0] == DVec3::ZERO));
}

/// A road type listing its kerb face and footway in one order on one side and the other
/// order on the other (the kerb face's points turned round too): each part grows into its
/// own along a corner, not the kerb face into the footway. Parts already in step stay so.
#[test]
fn a_corner_grows_each_part_of_the_footway_into_its_own() {
    let part = |pts: &[(f64, f64)]| SideProfile { texture: None, points: pts.iter().map(|(d, z)| (*d, *z, 0.0, 0.0)).collect() };
    let kerb = part(&[(0.0, 0.1), (0.0, 0.25)]);
    let walk = part(&[(0.0, 0.25), (4.0, 0.25)]);
    let from = vec![part(&[(0.0, 0.1), (0.0, 0.25)]), part(&[(0.0, 0.25), (4.0, 0.25)])];
    let to = vec![part(&[(0.0, 0.25), (4.0, 0.25)]), part(&[(0.0, 0.25), (0.0, 0.1)])];
    let m = matched_parts(&from, &to);
    let flat = |v: &[(f64, f64, f64, f64)]| v.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>();
    assert_eq!(flat(&m[0].2), flat(&kerb.points), "the kerb face into the kerb face, the same way up");
    assert_eq!(flat(&m[1].2), flat(&walk.points));
    let same = matched_parts(&from, &from);
    assert!(same.iter().zip(&from).all(|(x, f)| flat(&x.2) == flat(&f.points)));
}

#[test]
fn the_main_road_is_the_pair_most_in_line_and_its_light_comes_first() {
    assert_eq!(main_road(&[0.5, 90.0, 270.0]), (1, 2));
    let p = light_program(&Options { lights: true, main_green: 30.0, side_green: 20.0, crossings: vec![], fork: false });
    // a cycle of both greens, their yellows, red-yellows and all-red times
    assert!(p.starts_with("[traffic_lights_group]\n64\n"), "{p}");
    assert_eq!(p.matches("[traffic_light]").count(), 2);
}

#[test]
fn only_junction_files_nothing_uses_from_before_are_removed() {
    let dir = std::env::temp_dir().join(format!("om-gc-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("model")).unwrap();
    for n in [5, 6, 50] {
        std::fs::write(dir.join(format!("junction_{n}.sco")), "x").unwrap();
        std::fs::write(dir.join("model").join(format!("junction_{n}.x")), "x").unwrap();
    }
    std::fs::write(dir.join("other.sco"), "x").unwrap();
    let used: std::collections::HashSet<String> = ["sceneryobjects\\openmapper\\m\\junction_6.sco".to_string()].into();
    // 5 unused and old: removed; 6 used; 50 made this session (from 40 on)
    assert_eq!(remove_unused(&dir, "m", &used, 40), 1);
    assert!(!dir.join("junction_5.sco").exists() && !dir.join("model/junction_5.x").exists());
    assert!(dir.join("junction_6.sco").exists() && dir.join("junction_50.sco").exists() && dir.join("other.sco").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

use super::*;

#[test]
fn two_roads_crossing_meet_once() {
    let a: Vec<(DVec2, f64)> = (0..=10).map(|i| (DVec2::new(i as f64 * 10.0 - 50.0, 0.0), i as f64 * 10.0)).collect();
    let b: Vec<(DVec2, f64)> = (0..=10).map(|i| (DVec2::new(5.0, i as f64 * 10.0 - 50.0), i as f64 * 10.0)).collect();
    let x = crossings(&a, &b);
    assert_eq!(x.len(), 1);
    assert!((x[0].0 - DVec2::new(5.0, 0.0)).length() < 1e-9);
    assert!((x[0].1 - 55.0).abs() < 1e-9 && (x[0].2 - 50.0).abs() < 1e-9);
}

/// A road crossing another right where two of its pieces join (one ending a hair short of
/// where the next begins) meets it: it fell between the two pieces and got no junction.
#[test]
fn a_road_crossing_at_a_joint_meets_it() {
    let road: Vec<(DVec2, f64)> = (0..=10).map(|i| (DVec2::new(i as f64 * 10.0 - 50.0, 0.0), i as f64 * 10.0)).collect();
    let first: Vec<(DVec2, f64)> = (0..=5).map(|i| (DVec2::new(5.0, i as f64 * 2.0 - 10.0 - 1e-6), i as f64 * 2.0)).collect();
    let next: Vec<(DVec2, f64)> = (0..=5).map(|i| (DVec2::new(5.0, i as f64 * 2.0 + 1e-6), i as f64 * 2.0)).collect();
    let found: Vec<_> = [&first, &next].iter().flat_map(|piece| crossings(piece, &road)).collect();
    assert!(!found.is_empty(), "the crossing at the joint is found");
    assert!(found.iter().all(|x| (x.0 - DVec2::new(5.0, 0.0)).length() < 1e-5), "{found:?}");
    // (and nothing a centimetre off the end)
    let short: Vec<(DVec2, f64)> = (0..=5).map(|i| (DVec2::new(5.0, i as f64 * 2.0 - 10.01), i as f64 * 2.0)).collect();
    assert!(crossings(&short, &road).is_empty());
}

#[test]
fn a_kerb_rounds_a_corner_smoothly() {
    // an arm running out east with its left kerb 4 m north of the centre line, ending
    // 12 m out; the next arm running out north with its right kerb 4 m east
    let a = DVec2::new(12.0, 4.0);
    let b = DVec2::new(4.0, 12.0);
    let segs = kerb_round(a, 90.0, b, 0.0);
    assert!(!segs.is_empty(), "{segs:?}");
    let end = segs.last().unwrap();
    assert!((end.end() - b).length() < 1e-6, "ends at {:?}", end.end());
    for w in segs.windows(2) {
        assert!((w[0].end() - w[1].start).length() < 1e-6);
        assert!((roads::norm_deg(w[0].end_heading() - w[1].heading + 180.0) - 180.0).abs() < 1e-6);
    }
    // it rounds the corner through its inside
    let mid = segs[segs.len() / 2].point(segs[segs.len() / 2].length * 0.5);
    assert!(mid.x > 4.0 && mid.y > 4.0 && mid.x < 12.0 && mid.y < 12.0, "{mid:?}");
}

fn test_road() -> SplineModel {
    let lane = |x: f32, direction: i32| omsi_scenery::PathDef { kind: 0, start: [x, 0.0, 0.0], width: 3.0, direction, ..Default::default() };
    SplineModel {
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

/// Three roads out of `centre`, turned by `turn`, made into a junction: its object.
fn t_junction(doc: &mut Document, assets: &mut Assets, content: &Path, centre: DVec2, turn: f64, ids: [i64; 3], lengths: [f64; 3]) -> MapObject {
    let mut arms = Vec::new();
    for ((rel, id), length) in [0.0, 90.0, 270.0].into_iter().zip(ids).zip(lengths) {
        let out = roads::norm_deg(turn + rel);
        let p = centre + roads::dir(out) * 10.0;
        crate::selection::tests::add_spline(doc, (0, 0), id, p.x, p.y, out, length, 0, 0);
        arms.push(Arm { key: (0, 0), id, at_end: false });
    }
    let id = make_with(doc, assets, content, None, DVec3::new(centre.x, centre.y, 0.0), &arms, &Options::default()).unwrap();
    doc.tiles[&(0, 0)].tile.objects.iter().find(|o| o.id == id).unwrap().clone()
}

/// The same roads meeting at the same angles make one object, wherever the junction lies, whichever
/// way it faces, whichever road came first and however long the roads run on.
#[test]
fn junctions_of_the_same_shape_share_one_object() {
    let roots = crate::doc::tests::scratch("junction-shared");
    let content = roots.content.clone();
    std::fs::create_dir_all(content.join("Sceneryobjects")).unwrap();
    let mut doc = crate::selection::tests::flat_map(1);
    doc.dir = content.join("maps").join("shared");
    let mut assets = Assets::new(roots.omsi.clone(), content.clone());
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(test_road())));
    let a = t_junction(&mut doc, &mut assets, &content, DVec2::new(100.0, 100.0), 0.0, [1, 2, 3], [20.0, 20.0, 20.0]);
    let b = t_junction(&mut doc, &mut assets, &content, DVec2::new(200.0, 200.0), 37.0, [6, 5, 4], [13.5, 41.2, 27.3]);
    assert_eq!(a.file, b.file);
    assert!((roads::norm_deg(b.rot[0] - a.rot[0]) - 37.0).abs() < 1e-6, "{:?} {:?}", a.rot, b.rot);
    let dir = omsi_cfg::resolve_path(&content, &a.file);
    let dir = dir.parent().unwrap();
    let scos = std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "sco")).count();
    assert_eq!(scos, 1);
    // each junction's lanes meet its roads' lanes on the map, however it is turned
    assets.object_wait(&a.file, 5000).expect("the object reads back");
    for centre in [DVec2::new(100.0, 100.0), DVec2::new(200.0, 200.0)] {
        let (_, ends) = crate::lanes::near(&doc, &mut assets, centre, 14.0);
        let inner: Vec<_> = ends.iter().filter(|e| (e.pos.truncate() - centre).length() < 12.5).collect();
        assert!(inner.len() >= 12, "{}", inner.len());
        assert!(inner.iter().all(|e| e.linked), "{centre:?} {inner:?}");
    }
    let _ = std::fs::remove_dir_all(&content);
}

/// Zebra crossings on a junction of roads with footways: the crossing's path runs on to the
/// footways either side, so a pedestrian walking over the road can leave it (it ended on the
/// kerb, linked to nothing, and the pedestrians stood on the crossing holding the traffic up).
#[test]
fn a_crossing_runs_on_to_the_footways() {
    let roots = crate::doc::tests::scratch("junction-crossing");
    let content = roots.content.clone();
    std::fs::create_dir_all(content.join("Sceneryobjects")).unwrap();
    let mut doc = crate::selection::tests::flat_map(1);
    doc.dir = content.join("maps").join("crossing");
    let mut assets = Assets::new(roots.omsi.clone(), content.clone());
    let mut road = test_road();
    for x in [5.5f32, -5.5] {
        road.def.paths.push(omsi_scenery::PathDef { kind: 1, start: [x, 0.0, 0.15], width: 2.0, direction: 2, ..Default::default() });
    }
    road.def.profiles[0].points[0].x = -7.0;
    road.def.profiles[0].points[1].x = 7.0;
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    let centre = DVec2::new(100.0, 100.0);
    let mut arms = Vec::new();
    for (out, id) in [(0.0, 1), (90.0, 2), (180.0, 3), (270.0, 4)] {
        let p = centre + roads::dir(out) * 14.0;
        crate::selection::tests::add_spline(&mut doc, (0, 0), id, p.x, p.y, out, 30.0, 0, 0);
        arms.push(Arm { key: (0, 0), id, at_end: false });
    }
    let opts = Options { crossings: vec![0.0, 90.0, 180.0, 270.0], ..Options::default() };
    let id = make_with(&mut doc, &mut assets, &content, None, DVec3::new(centre.x, centre.y, 0.0), &arms, &opts).unwrap();
    let file = doc.tiles[&(0, 0)].tile.objects.iter().find(|o| o.id == id).unwrap().file.clone();
    assets.object_wait(&file, 5000).expect("the object reads back");
    let (_, ends) = crate::lanes::near(&doc, &mut assets, centre, 17.0);
    let walks: Vec<_> = ends.iter().filter(|e| e.kind == 1 && (e.pos.truncate() - centre).length() < 15.5).collect();
    // (four crossings, four footways round the corners, each crossing on to two footways)
    assert!(walks.len() >= 2 * (4 + 4 + 8), "{}", walks.len());
    assert!(walks.iter().all(|e| e.linked), "{:?}", walks.iter().filter(|e| !e.linked).map(|e| e.pos).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&content);
}

/// A road 8 m wide (lanes 3 m each way at ±2 m, or both forward when `one_way`) whose
/// texture runs once across it: grey asphalt, with (when `painted`) a dashed white line
/// down its middle and a solid one 32 cm in from each edge. The texture is written in `dir`.
fn painted_road(dir: &Path, painted: bool, one_way: bool) -> SplineModel {
    let (w, h) = (256u32, 64u32);
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([92, 92, 90, 255]));
    if painted {
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            for y in 0..h {
                let edge = (0.03..0.05).contains(&u) || (0.95..0.97).contains(&u);
                let dash = (0.49..0.51).contains(&u) && y < h / 2;
                if edge || dash {
                    img.put_pixel(x, y, image::Rgba([228, 228, 220, 255]));
                }
            }
        }
    }
    let tex = dir.join(if painted { "painted.png" } else { "plain.png" });
    img.save(&tex).unwrap();
    let mut m = test_road();
    m.def.profiles[0].points[0].u = 0.0;
    m.def.profiles[0].points[1].u = 1.0;
    m.materials = vec![crate::assets::Material { texture: Some(tex), color: [1.0; 4], alpha: crate::assets::Alpha::Opaque, glow: None }];
    if one_way {
        for p in &mut m.def.paths {
            p.direction = 0;
        }
    }
    m
}

fn test_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("om-junction-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_roads_lines_are_read_from_its_texture() {
    let dir = test_dir("scan");
    let p = scan_paint(&painted_road(&dir, true, false));
    assert_eq!(p.lines.len(), 3, "{p:?}");
    let (l, c, r) = (p.lines[0], p.lines[1], p.lines[2]);
    // (the texture's u runs 0..1 over x -4..4: the lines' middles at -3.68, 0 and 3.68)
    assert!((l.x + 3.68).abs() < 0.05 && (c.x).abs() < 0.05 && (r.x - 3.68).abs() < 0.05, "{p:?}");
    assert!(l.solid && !c.solid && r.solid, "{p:?}");
    assert!(p.lines.iter().all(|l| l.inner && (0.1..0.25).contains(&l.width)), "{p:?}");
    assert!(p.rgb.iter().all(|c| *c >= 200), "{p:?}");
    // a road with no paint has no lines
    assert!(scan_paint(&painted_road(&dir, false, false)).lines.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The plate where roads of the type meet, coming in along `outs` (each road's spline starting at
/// the plate, or ending there with `at_end`).
fn plate_of(model: SplineModel, dir: &Path, outs: &[(f64, bool)]) -> Plate {
    plate_at(model, dir, outs, 12.0)
}

/// The same with the roads' ends `reach` metres out of the middle.
fn plate_at(model: SplineModel, dir: &Path, outs: &[(f64, bool)], reach: f64) -> Plate {
    let roots = crate::doc::tests::scratch(&format!("plate-{}", dir.file_name().unwrap().to_string_lossy()));
    let mut assets = Assets::new(roots.omsi.clone(), roots.content.clone());
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let arms: Vec<PlateArm> = outs.iter().map(|(out, at_end)| PlateArm { file: "Splines\\road.sli".into(), pos: DVec2::new(50.0, 50.0) + roads::dir(*out) * reach, out: *out, at_end: *at_end }).collect();
    let plate = layout_plate(&mut assets, &arms, Some(dir), None).unwrap();
    let _ = std::fs::remove_dir_all(&roots.content);
    plate
}

/// Where a mark lies on arm `out` (its mouth 12 m out of (50, 50)): how far in from the
/// mouth, and its span across (right of the way out).
fn mark_place(m: &Mark, out: f64) -> (f64, f64, f64) {
    mark_place_at(m, out, 12.0)
}

fn mark_place_at(m: &Mark, out: f64, reach: f64) -> (f64, f64, f64) {
    let mouth = DVec2::new(50.0, 50.0) + roads::dir(out) * reach;
    let (d, r) = (roads::dir(out), roads::right(out));
    let (a, b) = (m.a - mouth, m.b - mouth);
    (-(a + b).dot(d) * 0.5, a.dot(r).min(b.dot(r)), a.dot(r).max(b.dot(r)))
}

#[test]
fn three_and_four_arm_plates_carry_stop_lines_on_their_incoming_arms() {
    for outs in [vec![0.0, 90.0, 270.0], vec![0.0, 90.0, 180.0, 270.0]] {
        let dir = test_dir(&format!("stop{}", outs.len()));
        let arms: Vec<(f64, bool)> = outs.iter().map(|o| (*o, false)).collect();
        let plate = plate_of(painted_road(&dir, true, false), &dir, &arms);
        for (i, out) in outs.iter().enumerate() {
            let stops: Vec<&Mark> = plate.marks.iter().filter(|m| m.arm == i && m.stop).collect();
            // (a T: the road running on through, east-west, keeps its way and has none)
            if outs.len() == 3 && i > 0 {
                assert!(stops.is_empty(), "arm {i}: {:?}", plate.marks);
                continue;
            }
            assert_eq!(stops.len(), 1, "arm {i}: {:?}", plate.marks);
            // across the lane coming in (left of the way out: -3.5..-0.5), from the edge line
            // to the middle line, a few metres in from the mouth, short of the crossing road
            let (t, s0, s1) = mark_place(stops[0], *out);
            assert!((s0 + 3.76).abs() < 0.1 && (s1 + 0.08).abs() < 0.1, "arm {i}: {s0} {s1}");
            assert!(t > 2.0 && t < 7.5, "arm {i}: {t}");
            // the road's three lines run on in up to it
            let lines: Vec<&Mark> = plate.marks.iter().filter(|m| m.arm == i && !m.stop).collect();
            assert_eq!(lines.len(), 3, "arm {i}: {lines:?}");
            for l in &lines {
                let (tl, _, _) = mark_place(l, *out);
                assert!(tl > 1.0 && tl * 2.0 <= t - STOP_W * 0.5 + 0.05, "arm {i}: {tl} {t}");
            }
        }
        // drawn as quads with the paint's own picture, over the roadway
        let mat = plate.mesh.textures.iter().position(|t| t.as_ref().is_some_and(|p| p.file_name().unwrap().to_string_lossy().starts_with("om_marking_"))).expect("a marking texture");
        assert!(plate.mesh.textures[mat].as_ref().unwrap().is_file());
        let tris: Vec<_> = plate.mesh.tris.iter().filter(|(_, m)| *m == mat).collect();
        assert!(tris.len() >= outs.len() * 4 * 2, "{}", tris.len());
        for (f, _) in tris {
            for v in f {
                let p = plate.mesh.verts[*v].0;
                assert!((p[2] - MARK_LIFT).abs() < 1e-6, "{p:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A lane's texture: grey grain (deterministic), with a thin dashed line (3 px of 256,
/// half the length) near its right edge at px 109..=111 when `dashed`.
fn lane_texture(dashed: bool) -> omsi_texture::Image {
    let (w, h) = (256usize, 128usize);
    let mut seed = 12345u32;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let g = if dashed && (109..=111).contains(&x) && y < h / 2 { 225 } else { 84 + ((seed >> 24) % 16) as u8 };
            rgba.extend_from_slice(&[g, g, g, 255]);
        }
    }
    omsi_texture::Image { width: w as u32, height: h as u32, rgba, has_alpha: false }
}

/// The plate's asphalt is cut from a lane of the road's texture; a dashed line in it, however
/// thin (one the old test, looking at seven columns at each edge of the lane, stepped
/// over), is left out, so the plate shows no stripes of dashes.
#[test]
fn plain_asphalt_leaves_out_a_thin_dashed_line() {
    let dir = test_dir("asphalt");
    // (the texture runs once over 8 m; the lane's middle at u 0.25, a lane 3 m of path)
    let (u, u_per_m, lane_m) = (0.25, 0.125, 3.0 / 0.9);
    let img = lane_texture(true);
    let (c, band_m, band_u, mirror) = clean_band(&img, u, u_per_m, lane_m);
    assert!(mirror && band_m >= 0.8, "{c} {band_m} {band_u}");
    let (a, b) = ((c - band_u * 0.5) * 256.0, (c + band_u * 0.5) * 256.0);
    assert!(b < 109.0 - 2.0 || a > 112.0 + 2.0, "the band {a}..{b} takes in the line");
    // and the picture made from it has no stripe brighter or darker than the grain
    let tex = dir.join("lane.png");
    image::RgbaImage::from_raw(256, 128, img.rgba.clone()).unwrap().save(&tex).unwrap();
    let out = clean_asphalt_image(&tex, u, u_per_m, 8.0, lane_m).unwrap();
    let lum = |p: &image::Rgba<u8>| (p[0] as f32 + p[1] as f32 + p[2] as f32) / 765.0;
    let mut all: Vec<f32> = out.pixels().map(lum).collect();
    all.sort_by(f32::total_cmp);
    let base = all[all.len() / 2];
    assert!(out.pixels().all(|p| (lum(p) - base).abs() < 0.1), "{base} {:?} {:?}", all.first(), all.last());
    // with no paint in the lane, the whole lane is taken, repeated (slabs keep their grid)
    let (c, band_m, _, mirror) = clean_band(&lane_texture(false), u, u_per_m, lane_m);
    assert!(!mirror && (c - u).abs() < 1e-9 && (band_m - lane_m).abs() < 1e-9);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plate's asphalt goes with everything its road's texture has beside it (#41): its winter
/// pictures made the same way, in their own format, and its .cfg and .surf copied, all under
/// the plate texture's name; a file only starting with the same letters is not taken.
#[test]
fn a_plates_asphalt_brings_its_seasons_cfg_and_surf() {
    let dir = test_dir("companions");
    let road = dir.join("road");
    let to = dir.join("made");
    std::fs::create_dir_all(&road).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let img = lane_texture(false);
    let save = |name: &str| image::RgbaImage::from_raw(256, 128, img.rgba.clone()).unwrap().save(road.join(name)).unwrap();
    save("asph.png");
    save("asph_wintersnow.png");
    save("asphalt_old.png");
    std::fs::write(road.join("asph.png.cfg"), "[matl_nightmap]\r\n").unwrap();
    std::fs::write(road.join("asph.surf"), "[surface]\r\n1\r\n").unwrap();
    let out = plain_like(&road.join("asph.png"), 0.25, 0.125, 8.0, 3.0 / 0.9, &to).expect("the plate's asphalt");
    assert_eq!(out, to.join("asph_junction2_800.png"));
    assert!(omsi_texture::decode_file(&to.join("asph_junction2_800_wintersnow.png")).is_ok(), "the winter picture, made the same way");
    assert_eq!(std::fs::read_to_string(to.join("asph_junction2_800.png.cfg")).unwrap(), "[matl_nightmap]\r\n");
    assert_eq!(std::fs::read_to_string(to.join("asph_junction2_800.surf")).unwrap(), "[surface]\r\n1\r\n");
    assert!(!std::fs::read_dir(&to).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("old")), "another texture taken along");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Where the arms come in at different heights the roadway folds along its fan; the paint
/// lies on it all the same, every piece just over the triangle it is on.
#[test]
fn paint_lies_on_a_plate_whose_arms_are_at_different_heights() {
    let dir = test_dir("fold");
    let model = painted_road(&dir, true, false);
    let paint = scan_paint(&model);
    let (mut geo, mut lanes) = (Vec::new(), Vec::new());
    for (i, (out, h)) in [0.0, 90.0, 180.0, 270.0].into_iter().zip([0.0, 0.3, -0.2, 0.1]).enumerate() {
        let end = DVec3::new(0.0, 0.0, h) + (roads::dir(out) * 7.0).extend(0.0);
        let r = roads::right(out);
        geo.push(arm_geo_of(&model, false, false, end, out, 0.0));
        lanes.extend(lanes_at(&model, 1.0, i, false, |x, z| end + DVec3::new(r.x * x, r.y * x, z), out));
    }
    let mut mesh = junction_mesh(&geo, DVec3::ZERO, None, 8.0, 0.0);
    let arm_paints: Vec<Option<ArmPaint>> = geo.iter().map(|g| arm_paint(&paint, g.vdir)).collect();
    let marks = plate_marks(&mesh, &geo, &lanes, &arm_paints, &[], true, DVec3::ZERO);
    assert_eq!(marks.iter().filter(|m| m.stop).count(), 4, "{marks:?}");
    let before = mesh.tris.len();
    add_marks(&mut mesh, &marks, &dir, DVec3::ZERO);
    assert!(mesh.tris.len() > before + 8);
    for (f, _) in &mesh.tris[before..] {
        let c = f.iter().map(|v| DVec3::from(mesh.verts[*v].0)).sum::<DVec3>() / 3.0;
        let z = mesh.roadway_z(c.truncate()).expect("paint on the roadway");
        assert!((c.z - z - MARK_LIFT).abs() < 1e-6, "{c:?} over {z}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Roads cut back only just clear of each other (tight corners): no room for the lines to
/// run on, but each arm still stops at its mouth, short of the crossing road's lanes.
#[test]
fn a_tight_plate_has_its_stop_lines_at_the_mouths() {
    let dir = test_dir("tight");
    let outs = [0.0, 90.0, 180.0, 270.0];
    let arms: Vec<(f64, bool)> = outs.iter().map(|o| (*o, false)).collect();
    let plate = plate_at(painted_road(&dir, true, false), &dir, &arms, 4.3);
    assert!(plate.marks.iter().all(|m| m.stop), "{:?}", plate.marks);
    for (i, out) in outs.iter().enumerate() {
        let stop = plate.marks.iter().find(|m| m.arm == i).unwrap_or_else(|| panic!("arm {i}: {:?}", plate.marks));
        let (t, s0, s1) = mark_place_at(stop, *out, 4.3);
        assert!(t > 0.0 && t + STOP_W * 0.5 <= 4.3 - 3.5, "arm {i}: {t}");
        assert!(s0 < -3.0 && s1 > -0.5 && s1 < 0.0, "arm {i}: {s0} {s1}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_one_way_road_leaving_has_no_stop_line_and_unpainted_roads_have_no_marks() {
    let dir = test_dir("oneway");
    // a one-way road running in from the east and on out to the north and the south...
    let plate = plate_of(painted_road(&dir, true, true), &dir, &[(90.0, true), (0.0, false), (180.0, false), (270.0, true)]);
    let stops: Vec<usize> = plate.marks.iter().filter(|m| m.stop).map(|m| m.arm).collect();
    assert_eq!(stops, vec![0, 3], "{:?}", plate.marks);
    // ...stops right across its whole roadway, edge line to edge line
    let (_, s0, s1) = mark_place(plate.marks.iter().find(|m| m.stop).unwrap(), 90.0);
    assert!((s0 + 3.76).abs() < 0.1 && (s1 - 3.76).abs() < 0.1, "{s0} {s1}");
    // a yard drive's plate: nothing painted, no paint's picture
    let plain = plate_of(painted_road(&dir, false, false), &dir, &[(0.0, false), (90.0, false), (270.0, false)]);
    assert!(plain.marks.is_empty());
    assert!(!plain.mesh.textures.iter().flatten().any(|p| p.to_string_lossy().contains("om_marking_")));
    // two roads joined: lines, no stop line
    let joint = plate_of(painted_road(&dir, true, false), &dir, &[(0.0, false), (150.0, false)]);
    assert!(!joint.marks.is_empty() && joint.marks.iter().all(|m| !m.stop), "{:?}", joint.marks);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An automatic junction's object carries the paint, and the plate made without it is
/// another object (named by what is in it).
#[test]
fn a_junction_object_carries_its_roads_markings() {
    let roots = crate::doc::tests::scratch("junction-paint");
    let content = roots.content.clone();
    std::fs::create_dir_all(content.join("Sceneryobjects")).unwrap();
    let mut doc = crate::selection::tests::flat_map(1);
    doc.dir = content.join("maps").join("paint");
    let mut assets = Assets::new(roots.omsi.clone(), content.clone());
    let tex = test_dir("object");
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(painted_road(&tex, true, false))));
    let a = t_junction(&mut doc, &mut assets, &content, DVec2::new(100.0, 100.0), 0.0, [1, 2, 3], [20.0, 20.0, 20.0]);
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(painted_road(&tex, false, false))));
    let b = t_junction(&mut doc, &mut assets, &content, DVec2::new(200.0, 200.0), 0.0, [4, 5, 6], [20.0, 20.0, 20.0]);
    assert_ne!(a.file, b.file);
    let sco = omsi_cfg::resolve_path(&content, &a.file);
    let x = std::fs::read_to_string(sco.parent().unwrap().join("model").join(format!("{}.x", sco.file_stem().unwrap().to_string_lossy()))).unwrap();
    let name = x.lines().find(|l| l.contains("om_marking_")).expect("the paint's texture in the model").trim().trim_matches(|c| c == '"' || c == ';').to_string();
    assert!(sco.parent().unwrap().join("texture").join(&name).is_file(), "{name}");
    let _ = std::fs::remove_dir_all(&content);
    let _ = std::fs::remove_dir_all(&tex);
}

#[test]
fn a_junction_mesh_reads_back_through_openomsi() {
    let arm = |end: DVec3, out: f64| ArmGeo {
        end,
        out,
        right_w: 3.5,
        left_w: 3.5,
        right: vec![SideProfile { texture: None, points: vec![(0.0, 0.0, 0.0, 0.2), (0.0, 0.15, 0.1, 0.2), (2.0, 0.15, 0.5, 0.2)] }],
        left: vec![SideProfile { texture: None, points: vec![(0.0, 0.0, 0.0, 0.2), (0.0, 0.15, 0.1, 0.2), (2.0, 0.15, 0.5, 0.2)] }],
        v0: 0.0,
        vdir: 1.0,
        road_tex: None,
        road_z: 0.0,
    };
    let arms = vec![arm(DVec3::new(10.0, 0.0, 0.0), 90.0), arm(DVec3::new(-10.0, 0.0, 0.0), 270.0), arm(DVec3::new(0.0, 10.0, 0.0), 0.0)];
    let mesh = junction_mesh(&arms, DVec3::ZERO, None, 8.0, 0.0);
    assert!(mesh.tris.len() > 20);
    // every roadway triangle faces up
    for (f, mat) in &mesh.tris {
        if *mat == 0 {
            let p: Vec<DVec3> = f.iter().map(|i| DVec3::from(mesh.verts[*i].0)).collect();
            assert!((p[1] - p[0]).cross(p[2] - p[0]).z >= 0.0);
        }
    }
    let x = mesh_x(&mesh, &[String::new()]);
    let dir = std::env::temp_dir().join(format!("om-junction-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("j.x"), x).unwrap();
    let m = omsi_o3d::load_mesh(&dir.join("j.x")).unwrap();
    assert_eq!(m.triangles.len(), mesh.tris.len() * 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A road `half` metres each side of its line whose texture (the painted one of
/// `painted_road`) repeats every 8 m along it.
fn textured_road(dir: &Path, half: f32) -> SplineModel {
    let mut m = painted_road(dir, true, false);
    m.def.profiles[0].points[0].x = -half;
    m.def.profiles[0].points[1].x = half;
    for p in &mut m.def.profiles[0].points {
        p.v_scale = 0.125;
    }
    m.half_width = half;
    m
}

/// The plate `make_with` makes where `roads` meet (each its road type, its heading out of the
/// junction on the map, and whether its spline ends there rather than starts), the roads' ends
/// 10 m out: the way its roadway's asphalt runs on the map (a heading, 0..180) and the metres
/// it repeats over across and along, triangle by triangle.
fn asphalt_on_map(roads: &[(&SplineModel, f64, bool)], dir: &Path) -> Vec<Asphalt> {
    let centre = DVec3::new(300.0, 200.0, 0.0);
    let geo: Vec<ArmGeo> = roads.iter().map(|(m, out, at_end)| arm_geo_of(m, false, *at_end, centre + (roads::dir(*out) * 10.0).extend(0.0), *out, 0.0)).collect();
    let files: Vec<String> = roads.iter().map(|(m, _, _)| format!("splines\\w{}.sli", m.half_width)).collect();
    let plate = plate_frame(&geo, &files, &[], centre, false);
    let (tex, period, along) = roadway_texture(&plate.arms, Some(dir), None);
    assert!(tex.is_some(), "the plate's asphalt is made from its roads'");
    let mesh = junction_mesh(&plate.arms, DVec3::ZERO, tex, period, along);
    let tris: Vec<_> = mesh.tris.iter().filter(|(_, mat)| *mat == 0).collect();
    assert!(!tris.is_empty());
    tris.iter()
        .filter_map(|(t, _)| {
            let p = |k: usize| DVec2::new(mesh.verts[t[k]].0[0], mesh.verts[t[k]].0[1]);
            let uv = |k: usize| DVec2::from(mesh.verts[t[k]].2);
            let (e1, e2) = (p(1) - p(0), p(2) - p(0));
            let det = e1.perp_dot(e2);
            if det.abs() < 1e-3 {
                return None;
            }
            // (how u and v change over the map: solved from the triangle's two sides)
            let grad = |d1: f64, d2: f64| DVec2::new(d1 * e2.y - d2 * e1.y, d2 * e1.x - d1 * e2.x) / det;
            let (du, dv) = ((uv(1) - uv(0)), (uv(2) - uv(0)));
            let (gu, gv) = (grad(du.x, dv.x), grad(du.y, dv.y));
            assert!(gu.dot(gv).abs() < 1e-9, "the asphalt is not sheared");
            let way = roads::norm_deg(roads::heading_of(gv) + plate.turn) % 180.0;
            Some((way, 1.0 / gu.length(), 1.0 / gv.length()))
        })
        .collect()
}

/// A plate's asphalt, triangle by triangle: its way on the map (0..180), the metres it repeats
/// over across and along.
type Asphalt = (f64, f64, f64);

/// Headings the same way along a line (mod 180), to a tenth of a degree.
fn same_way(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d) < 0.1
}

/// Every order the arms can be listed in (turned round) and both ways each spline can run (its
/// end or its start at the junction: bit `r` of `ends` for road `r`), the junction turned to
/// `turns` on the map: `check` sees the turn, `ends` and each plate's asphalt (its way on the
/// map, its repeat across and along).
fn every_way(roads: &[(&SplineModel, f64)], turns: &[f64], dir: &Path, check: &dyn Fn(f64, u32, &[Asphalt])) {
    let n = roads.len();
    for &turn in turns {
        for ends in 0..(1u32 << n) {
            for first in 0..n {
                let arms: Vec<(&SplineModel, f64, bool)> = (0..n).map(|k| {
                    let r = (first + k) % n;
                    (roads[r].0, roads::norm_deg(turn + roads[r].1), ends >> r & 1 == 1)
                }).collect();
                check(turn, ends, &asphalt_on_map(&arms, dir));
            }
        }
    }
}

/// A plate's asphalt runs along the main road through it, at the roads' own scale, however the
/// junction is turned on the map, in whatever order its roads are listed and whichever way
/// their splines run. (It ran along the widest arm, the last of equals in the plate's order of
/// arms: as often the side road of a T, the asphalt then slanting across the road carried on.)
#[test]
fn a_plates_asphalt_runs_along_its_main_road() {
    let dir = test_dir("asphalt-way");
    let road = textured_road(&dir, 4.0);
    let turns = [0.0, 23.0, 37.5, 101.0, 200.0, 333.0];
    // a T: along the road carried on, not the side road
    every_way(&[(&road, 0.0), (&road, 90.0), (&road, 270.0)], &turns, &dir, &|turn, _, a| {
        for (way, across, along) in a {
            assert!(same_way(*way, turn + 90.0), "turned {turn}: {way}");
            assert!((across - 8.0).abs() < 1e-6 && (along - 8.0).abs() < 1e-6, "the road's 8 m: {across} {along}");
        }
    });
    // the main road bent 10° at the T: along the middle of its two arms
    every_way(&[(&road, 0.0), (&road, 85.0), (&road, 275.0)], &turns, &dir, &|turn, _, a| {
        assert!(a.iter().all(|(way, _, _)| same_way(*way, turn + 90.0)), "turned {turn}: {a:?}");
    });
    // a side road at a slant (a T at 50°)
    every_way(&[(&road, 50.0), (&road, 90.0), (&road, 270.0)], &turns, &dir, &|turn, _, a| {
        assert!(a.iter().all(|(way, _, _)| same_way(*way, turn + 90.0)), "turned {turn}: {a:?}");
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two roads crossing at 60°: of equals, the asphalt runs along one of them, the same one
/// whichever order and way they come in; of a wide and a narrow one, along the wide one.
#[test]
fn a_crossings_asphalt_runs_along_one_of_its_roads() {
    let dir = test_dir("asphalt-cross");
    let (road, wide) = (textured_road(&dir, 4.0), textured_road(&dir, 6.0));
    let turns = [0.0, 37.5, 200.0];
    // (the road the asphalt follows, by how the roads' splines run)
    let seen = std::cell::RefCell::new(std::collections::HashMap::<u32, f64>::new());
    every_way(&[(&road, 0.0), (&road, 60.0), (&road, 180.0), (&road, 240.0)], &turns, &dir, &|turn, ends, a| {
        let way = a[0].0;
        assert!(a.iter().all(|(w, _, _)| same_way(*w, way)), "one way over the whole plate: {a:?}");
        let rel = roads::norm_deg(way - turn) % 180.0;
        assert!(same_way(rel, 0.0) || same_way(rel, 60.0), "turned {turn}: {way}");
        let first = *seen.borrow_mut().entry(ends).or_insert(rel);
        assert!(same_way(rel, first), "turned {turn}, ends {ends:b}: {rel} where it was {first}");
    });
    every_way(&[(&road, 0.0), (&wide, 60.0), (&road, 180.0), (&wide, 240.0)], &turns, &dir, &|turn, _, a| {
        assert!(a.iter().all(|(way, _, _)| same_way(*way, turn + 60.0)), "turned {turn}: {a:?}");
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fork: the asphalt runs along the road that splits, not along a branch.
#[test]
fn a_forks_asphalt_runs_along_the_road_that_splits() {
    let dir = test_dir("asphalt-fork");
    let road = textured_road(&dir, 4.0);
    every_way(&[(&road, 0.0), (&road, 165.0), (&road, 195.0)], &[0.0, 71.0], &dir, &|turn, _, a| {
        assert!(a.iter().all(|(way, _, _)| same_way(*way, turn)), "turned {turn}: {a:?}");
    });
    let _ = std::fs::remove_dir_all(&dir);
}
