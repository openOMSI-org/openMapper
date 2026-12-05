use super::*;
use crate::selection::tests::{add_object, add_spline, flat_map};

#[test]
fn a_click_on_the_drawn_surface_meets_it_and_the_centre_line_does_not() {
    // a piece running north. +x of a profile is east, the same side the mesh is drawn on.
    let a = DVec3::ZERO;
    let b = DVec3::new(0.0, 10.0, 0.0);
    let down = DVec3::new(0.0, 0.0, -1.0);
    // a 7 m road: the aim two metres off the line is on the surface
    let on = ray_on_ribbon(DVec3::new(2.0, 5.0, 20.0), down, a, b, -3.5, 3.5).expect("on the road");
    assert!(on.0 <= 0.05, "inside the ribbon");
    // and so is a slanted aim that crosses the surface there, not the line
    let eye = DVec3::new(8.0, 5.0, 8.0);
    let dir = (DVec3::new(2.0, 5.0, 0.0) - eye).normalize();
    let slant = ray_on_ribbon(eye, dir, a, b, -3.5, 3.5).expect("the slant meets the surface");
    assert!(slant.0 <= 0.05);
    // a kerb drawn from 1.8 to 2.1 m east: the line itself is not the kerb
    assert!(ray_on_ribbon(DVec3::new(0.0, 5.0, 20.0), down, a, b, 1.8, 2.1).unwrap().0 > 0.5, "the centre line misses the kerb");
    let kerb = ray_on_ribbon(DVec3::new(2.0, 5.0, 20.0), down, a, b, 1.8, 2.1).expect("on the kerb");
    assert!(kerb.0 <= 0.05, "the kerb's own surface");
}

/// Chevrons are drawn along a line, one for a line shorter than the step, and only the ways
/// asked for (a one-way lane gets one direction, a two-way one both).
#[test]
fn a_line_says_which_way_it_goes() {
    let cam = crate::camera::Camera::default();
    let long: Vec<DVec3> = (0..=20).map(|i| DVec3::new(0.0, i as f64 * 5.0, 0.0)).collect();
    let mut out = Vec::new();
    let n = chevrons(&mut out, &cam, &long, 0.05, 0.5, 20.0, true, false, [1.0, 1.0, 1.0, 1.0]);
    assert!(n >= 4, "a hundred metres of line shows {n} marks");
    assert_eq!(out.len(), n * 3, "each mark is one flat triangle");
    // (nothing for a lane that goes nowhere)
    assert_eq!(chevrons(&mut Vec::new(), &cam, &long, 0.05, 0.5, 20.0, false, false, [1.0; 4]), 0);
    // (both ways: two chevrons at each place)
    let mut both = Vec::new();
    let m = chevrons(&mut both, &cam, &long, 0.05, 0.5, 20.0, true, true, [1.0; 4]);
    assert_eq!(m, n * 2);
    // (a line shorter than the step still shows one)
    let short = [DVec3::ZERO, DVec3::new(0.0, 1.0, 0.0)];
    let mut out = Vec::new();
    assert_eq!(chevrons(&mut out, &cam, &short, 0.05, 0.5, 20.0, true, false, [1.0; 4]), 1);
    assert!(!out.is_empty());
}

/// A bend laid out as one ribbon has no notch on its outer edge: the edge a quad ends on is
/// the edge the next begins with, which per-segment lines do not do.
#[test]
fn a_bend_is_one_continuous_ribbon() {
    let cam = crate::camera::Camera::default();
    // (a quarter circle of radius 8 m, in fine steps: only a notch would show)
    let n = 40;
    let pts: Vec<DVec3> = (0..=n)
        .map(|i| {
            let a = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
            DVec3::new(8.0 - 8.0 * a.cos(), 8.0 * a.sin(), 0.0)
        })
        .collect();
    let mut out = Vec::new();
    ribbon(&mut out, &cam, &pts, 0.2, [1.0; 4]);
    assert_eq!(out.len(), n * 6, "one quad a segment, and no more");
    // (each quad ends on the two points the next one begins with: one edge, no seam)
    for k in 0..n - 1 {
        let here = &out[k * 6..k * 6 + 6];
        let next = &out[(k + 1) * 6..(k + 1) * 6 + 6];
        let ends: Vec<DVec3> = vec![here[4].pos, here[5].pos];
        let starts: Vec<DVec3> = vec![next[0].pos, next[1].pos];
        for e in &ends {
            assert!(starts.iter().any(|s| (*s - *e).length() < 1e-9), "a gap between quad {k} and {} at {e:?}", k + 1);
        }
    }
    // (the ribbon follows the arc: its outer edge is further out than its inner one, all
    // the way round, and the two do not swap over)
    let mut outer = 0.0f64;
    for k in 0..n {
        let d = (out[k * 6].pos - pts[k]).length();
        assert!((d - 0.1).abs() < 0.05, "the edge is about half a width off the line: {d}");
        outer += d;
    }
    assert!(outer / n as f64 > 0.09, "an edge, not the centre line");
    // (a degenerate line draws nothing)
    let mut none = Vec::new();
    ribbon(&mut none, &cam, &[DVec3::ZERO], 0.2, [1.0; 4]);
    assert!(none.is_empty());
}

/// A path running straight at the camera still has width. Falling back to world X makes
/// an east-west road edge-on from the east, so it vanishes until the view turns.
#[test]
fn a_path_aimed_at_the_camera_keeps_its_width() {
    let mut cam = crate::camera::Camera::default();
    cam.target = DVec3::new(0.0, 10.0, 0.0);
    cam.yaw = 90.0;
    cam.pitch = 0.0;
    cam.distance = 8.0;
    cam.snap();
    // (yaw 90 looks west: the eye sits to the east of the pivot, the path runs east-west
    // through both)
    let pts: Vec<DVec3> = (0..=8).map(|i| DVec3::new(i as f64 * 4.0 - 6.0, 10.0, 0.0)).collect();
    let mut out = Vec::new();
    ribbon(&mut out, &cam, &pts, 0.2, [1.0; 4]);
    assert!(!out.is_empty());
    let eye = cam.eye();
    for w in out.chunks(6) {
        let across = (w[0].pos - w[1].pos).length();
        assert!(across > 0.1, "the ribbon is edge-on: width {across}");
        let mid = (w[0].pos + w[1].pos) * 0.5;
        let view = (eye - mid).normalize_or_zero();
        let span = (w[0].pos - w[1].pos).normalize_or_zero();
        assert!(span.dot(view).abs() < 0.35, "the width must face the camera, not run along the view");
    }
}

/// The grey band of the picked path is one continuous strip too, not a row of quads with a
/// notch at every bend.
#[test]
fn a_band_has_no_notch_at_a_bend() {
    let n = 24;
    let pts: Vec<DVec3> = (0..=n)
        .map(|i| {
            let a = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
            DVec3::new(8.0 - 8.0 * a.cos(), 8.0 * a.sin(), 0.0)
        })
        .collect();
    let mut out = Vec::new();
    band(&mut out, &pts, 3.0, [1.0; 4]);
    assert_eq!(out.len(), n * 6, "{} points", out.len());
    // (every point of the band lies half a width off the line)
    for k in 0..n {
        let want = 1.5;
        let d = (out[k * 6].pos - pts[k]).length();
        assert!((d - want).abs() < 0.05 || d > want, "the edge is a width and a half out: {d}");
    }
    for k in 0..n - 1 {
        let here = &out[k * 6..k * 6 + 6];
        let next = &out[(k + 1) * 6..(k + 1) * 6 + 6];
        for e in [here[4].pos, here[5].pos] {
            assert!(next[..2].iter().any(|s| (s.pos - e).length() < 1e-9), "a gap at {k}");
        }
    }
}

/// A bend is as smooth as its radius needs, a straight line as few points as before: laid
/// out by the metre alone, a 3 m step across an 8 m radius was a 21° elbow.
#[test]
fn a_bend_is_sampled_by_its_turn() {
    let mut p = crate::crossing_edit::Path::default();
    // (a straight of 12 m: heading 0, radius 0, length 12)
    p.v = [0.0, 0.0, 0.0, 0.0, 0.0, 12.0, 0.0, 0.0, 0.0, 3.5, 0.0, 0.0];
    // (at a 3 m step: five points, as before)
    let straight = p.points_by_turn(3.0, 6.0);
    assert_eq!(straight.len(), 5, "{} points", straight.len());
    // (the same length on an 8 m radius: 12/8 rad is 86°, so 15 pieces at 6° each)
    p.v[4] = 8.0;
    let bend = p.points_by_turn(3.0, 6.0);
    assert!(bend.len() >= 15, "{} points on a bend", bend.len());
    // (and every piece of it turns no more than the 6 degrees asked for)
    for w in bend.windows(3) {
        let a = crate::roads::heading_of((w[1] - w[0]).truncate());
        let b = crate::roads::heading_of((w[2] - w[1]).truncate());
        let d = (b - a).rem_euclid(360.0);
        let d = if d > 180.0 { d - 360.0 } else { d };
        assert!(d.abs() <= 6.5, "a piece turns {} degrees", d.abs());
    }
    // (the cap still holds: no path asks for millions of points)
    let mut huge = crate::crossing_edit::Path::default();
    huge.v[5] = 16_340_103.0;
    huge.v[4] = 2000.0;
    assert!(huge.points_by_turn(0.5, 4.0).len() <= 4001);
}

/// The line between a record and what it takes its state from is dashed, thin, and cannot
/// turn a link across a town into a thousand ribbons.
#[test]
fn a_link_between_two_records_is_dashed() {
    let cam = crate::camera::Camera::default();
    let a = DVec3::ZERO;
    let b = DVec3::new(0.0, 10.0, 0.0);
    let mut out = Vec::new();
    dashed_line(&mut out, &cam, a, b, 0.05, 1.0, 0.5, [1.0; 4]);
    // (six points per ribbon, and a ten-metre line at a 1.5 m period is seven dashes)
    let n = out.len() / 6;
    assert_eq!(n, 7, "{n} dashes over ten metres");
    assert_eq!(out.len() % 6, 0);
    // (every dash starts where the one before ended plus the gap: none runs together)
    let mut starts: Vec<f64> = out.chunks(6).map(|c| c[0].pos.y).collect();
    starts.sort_by(f64::total_cmp);
    for w in starts.windows(2) {
        let step = w[1] - w[0];
        assert!((step - 1.5).abs() < 1e-6, "dashes {step} m apart, with a 1.5 m period");
    }
    // (a line across thirty kilometres is still a few hundred dashes, not millions)
    let mut far = Vec::new();
    dashed_line(&mut far, &cam, DVec3::ZERO, DVec3::new(0.0, 30_000.0, 0.0), 0.05, 1.0, 0.5, [1.0; 4]);
    assert!(far.len() / 6 <= 1201, "{} dashes", far.len() / 6);
    assert!(!far.is_empty());
    // (nothing of a line with no length)
    let mut none = Vec::new();
    dashed_line(&mut none, &cam, a, a, 0.05, 1.0, 0.5, [1.0; 4]);
    assert!(none.is_empty());
}

/// A record laid along a road (`[splineAttachement]`) is a record like any other: a signal
/// head on such a pole takes its state from it, and the line between them is drawn - where
/// the row's first copy stands, not where a bare object would.
#[test]
fn a_link_reaches_a_record_laid_along_a_road() {
    let mut doc = flat_map(2);
    // (a road 30 m long: `add_spline` takes x, y, heading, length, prev, next)
    add_spline(&mut doc, (0, 0), 1, 0.0, 0.0, 0.0, 30.0, 0, 0);
    // (a pole laid along the road, three metres in)
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
        file: "Sceneryobjects\\pole.sco".into(),
        id: 40,
        spline_index: 0,
        offset: [0.0, 0.0, 3.0],
        interval: 0.0,
        range: 0.0,
        ..Default::default()
    });
    // (a signal head taking its light from the pole)
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(MapObject {
        file: "Sceneryobjects\\head.sco".into(),
        id: 41,
        pos: [1.0, 4.0, 0.0],
        var_parent: Some(40),
        ..Default::default()
    });
    let pole = Sel::Attached((0, 0), 40);
    let head = Sel::Object((0, 0), 41);
    // (both ends are found, so the line has two points to join)
    assert!(record_point(&doc, pole).is_some(), "the row's first copy stands where it is drawn");
    assert!(record_point(&doc, head).is_some());
    // (the head names the pole, and the pole does not, so one line each way)
    let up = record_links(&doc, head);
    assert_eq!(up.len(), 1);
    assert_eq!(up[0].0, pole, "from the head to the pole");
    assert!(up[0].1, "the pole is what the head takes from");
    let down = record_links(&doc, pole);
    assert_eq!(down.len(), 1);
    assert_eq!(down[0].0, head);
    assert!(!down[0].1, "the head is what takes from the pole");
    // (a record id is found whichever of the three kinds it is)
    assert_eq!(record_by_id(&doc, 40), Some(pole));
    assert_eq!(record_by_id(&doc, 41), Some(head));
    // (a row with no copy on the map - its road is gone - has no place, so no line)
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments[0].spline_index = 9;
    assert!(record_point(&doc, pole).is_none());
}

#[test]
fn two_path_ends_join_and_a_gap_gets_a_piece() {
    let spline = |ed: &Editor, id: i64| ed.doc.as_ref().unwrap().find_spline(id).unwrap().1.clone();
    let open = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 1, a.0, a.1, a.2, a.3, 0, 0);
        add_spline(&mut doc, (0, 0), 2, b.0, b.1, b.2, b.3, 0, 0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed
    };
    // ends a hand's width apart: joined, and no extra piece
    let mut ed = open((20.0, 20.0, 0.0, 20.0), (20.0, 40.4, 0.0, 20.0));
    ed.connect_path_points((((0, 0), 1), Handle::End), (((0, 0), 2), Handle::Start));
    assert_eq!(spline(&ed, 1).next_id, 2, "the end runs on into the other path");
    assert_eq!(spline(&ed, 2).prev_id, 1);
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).count(), 2);
    ed.undo();
    assert_eq!(spline(&ed, 1).next_id, 0, "undo takes the join away");
    // twenty metres of gap: a piece is laid between them
    let mut ed = open((20.0, 20.0, 0.0, 20.0), (20.0, 60.0, 0.0, 20.0));
    ed.connect_path_points((((0, 0), 1), Handle::End), (((0, 0), 2), Handle::Start));
    let n = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).count();
    assert!(n >= 3, "the gap is a piece");
    let mut id = spline(&ed, 1).next_id;
    let mut steps = 0;
    while id != 2 && id != 0 && steps < 6 {
        id = spline(&ed, id).next_id;
        steps += 1;
    }
    assert_eq!(id, 2, "the new piece runs on into the other path");
    assert!(steps >= 1);
    // the other path arrives at this one's end, facing the other way: it is turned round
    let mut ed = open((20.0, 20.0, 0.0, 20.0), (20.0, 60.0, 180.0, 20.0));
    ed.connect_path_points((((0, 0), 1), Handle::End), (((0, 0), 2), Handle::End));
    assert_eq!(spline(&ed, 1).next_id, 2);
    assert_eq!(spline(&ed, 2).prev_id, 1);
    let b = spline(&ed, 2);
    assert!((b.pos[1] - 40.0).abs() < 0.5, "it now starts where the first ends, at y {:.1}", b.pos[1]);
}

/// A click gives what the camera is looking at.
///
/// Splines used to be ranked by their place on the ground alone: a bridge's deck and the
/// road under it, a fence and the railing beside it, a line and the road under that share a
/// place, so whichever came first in the map's order was picked and the other could not be
/// chosen at all. On a map of 72,000 splines that was most of a city's bridges and railings.
///
/// The ray now takes the surface it meets first. Checked by looking straight down at every
/// fiftieth spline of a real map's two hundred tiles: nothing comes back at all for none of
/// them, and nothing comes back that lies under the spline aimed at.
#[test]
fn a_click_takes_the_surface_the_ray_meets_first() {
    // (the map's grid is global: this holds it while it reads a map, as the other tests do)
    let _map = crate::doc::one_map();
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2 installation: skipped");
        return;
    };
    // (the map the plan measured is kept beside the sources, in `world`, when the
    // installation has none of that name)
    let mut cfg = omsi.join("maps").join("NT_merged_v2").join("global.cfg");
    if !cfg.is_file() {
        cfg = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("world").join("NT_merged_v2").join("global.cfg");
    }
    if !cfg.is_file() {
        eprintln!("no NT_merged_v2: skipped");
        return;
    }
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    // every record of every attachment must answer to a selection of its own and have a first
    // copy to stand at (the record is the object, not the spline it hangs on)
    // every record that places a copy must be an object of its own, with a place and a
    // selection (a record whose row hangs on another tile, or whose road is gone, places
    // nothing here: its copies are the neighbouring record's, or it is invisible)
    let (mut records, mut placed) = (0, 0);
    let mut lost: Vec<String> = Vec::new();
    for (k, t) in &doc.tiles {
        for a in &t.tile.spline_attachments {
            records += 1;
            if selection::attachment_copies(&doc, *k, a.id).is_empty() {
                continue;
            }
            placed += 1;
            match selection::attachment_view(&doc, *k, a.id) {
                Some((..)) if selection::origin_of(&doc, Sel::Attached(*k, a.id)).is_some() => {}
                _ => lost.push(format!("{} on {k:?}", a.id)),
            }
        }
    }
    eprintln!("{placed} of {records} records stand in the map and can be picked");
    assert!(records > 1000, "the map has {records} records");
    assert!(placed * 100 > records * 90, "most records stand in the map: {placed} of {records}");
    assert!(lost.is_empty(), "{} of {placed} cannot be picked: {:?}", lost.len(), lost);
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    // (an AI path shows only as lines, and is picked only while those are shown: here they all are)
    ed.show_lanes = true;
    let doc = ed.doc.as_ref().unwrap();

    let (mut seen, mut nothing, mut behind) = (0, 0, 0);
    let mut report: Vec<String> = Vec::new();
    for (k, t) in &doc.tiles {
        let org = tile_origin(*k);
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            // (a sample: each pick walks every tile's splines, so all 72,000 would take it too long)
            let sample = seen % 50 == 0;
            seen += 1;
            if !sample {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(s, org);
            let mid = c.point_at(s.length * 0.5);
            let from = DVec3::new(mid.x, mid.y, mid.z + 60.0);
            // (straight down: the nearest surface is the highest one there)
            let got = ed.pick(&mut assets, from, -DVec3::Z, Some(DVec3::new(mid.x, mid.y, mid.z)));
            match got {
                None => {
                    nothing += 1;
                    if report.len() < 5 {
                        report.push(format!("{k:?} {} z{:.2} len {:.1}: nothing at all", s.file, mid.z, s.length));
                    }
                }
                Some(Sel::Spline(a, b)) => {
                    let win = doc.spline(a, b).unwrap();
                    let wc = omsi_geometry::SplineCurve::from_map(win, tile_origin(a));
                    let wm = assets.spline(&win.file);
                    let hw = wm.as_ref().map(|m| m.half_width as f64).unwrap_or(3.0).max(1.5);
                    // (the same walk pick does: the piece of it the ray comes nearest, over
                    // the height it is drawn to - a wall stands up from its line)
                    let top = wm.as_ref().map(|m| m.top() as f64).unwrap_or(0.0).max(0.0);
                    let steps = if top <= 0.3 { 1 } else { ((top / (2.0 * hw)).ceil() as usize + 1).min(6) };
                    let n = (win.length / 1.0).ceil().max(2.0) as usize;
                    let mut along = f64::MAX;
                    let mut z = mid.z;
                    let mut prev = wc.point_at(0.0);
                    for i in 1..=n {
                        let next = wc.point_at(win.length * i as f64 / n as f64);
                        for si in 0..steps {
                            let lift = if steps == 1 { 0.0 } else { top * (si as f64 / (steps - 1) as f64) };
                            let up = if lift == 0.0 { DVec3::ZERO } else { DVec3::new(0.0, 0.0, lift) };
                            if let Some((lat, cross)) = ray_near_piece(from, -DVec3::Z, prev + up, next + up) {
                                if lat <= hw && cross > 0.0 && cross < along {
                                    along = cross;
                                    z = (prev.z + next.z) * 0.5 + lift;
                                }
                            }
                        }
                        prev = next;
                    }
                    // (the ray goes straight down, so nearer means higher)
                    if along > 60.0 + 0.5 {
                        behind += 1;
                        if report.len() < 5 {
                            report.push(format!("{:?} {} z{:.2} -> {} z{:.2} ({:.1} m further)", k, s.file, mid.z, win.file, z, along - 60.0));
                        }
                    }
                }
                // (an object may be the nearest thing there too: it must not be one behind)
                Some(Sel::Object(a, b)) => {
                    let Some(ob) = doc.object(a, b) else { continue };
                    let Some(model) = assets.object(&ob.file) else { continue };
                    let world = doc.object_world(a, ob, model.abs_height);
                    let m = crate::render::object_matrix(world - from, ob.rot);
                    let c = m.transform_point3(model.centre());
                    let t = if model.parts.is_empty() {
                        c.as_dvec3().dot(-DVec3::Z)
                    } else {
                        model.parts.iter().filter_map(|p| omsi_geometry::ray_mesh(glam::Vec3::ZERO, -glam::Vec3::Z, &p.mesh, &m)).map(|t| t as f64).reduce(f64::min).unwrap_or(f64::MAX)
                    };
                    if t > 60.0 + 0.5 {
                        behind += 1;
                        if report.len() < 5 {
                            report.push(format!("{:?} {} z{:.2} -> object {} {:.1} m further", k, s.file, mid.z, ob.file, t - 60.0));
                        }
                    }
                }
                // (a record's copy may stand on the road itself - a parking bay, an arrow -
                // and be met first: it lies at the place aimed at, so nothing is wrong)
                Some(Sel::Attached(..)) => {}
            }
        }
    }
    for r in &report {
        eprintln!("picked under the one aimed at: {r}");
    }
    assert_eq!(nothing, 0, "every spline aimed at is picked");
    assert_eq!(behind, 0, "nothing under the spline aimed at is picked");
}


/// A road over another road is the one a click gives: two splines in the same place on the
/// ground are told apart by the height the camera meets first, not by the map's order.
#[test]
fn a_click_takes_the_road_the_camera_meets_first_not_the_one_under_it() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    add_spline(&mut doc, (0, 0), 2, 100.0, 100.0, 0.0, 60.0, 0, 0);
    // (the second is a flyover eight metres up, straight over the first)
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[1].pos[2] = 8.0;
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (where the flyover's deck actually is: its heading decides which way it runs)
    let (x, y, z) = {
        let d = ed.doc.as_ref().unwrap();
        let s = &d.tiles[&(0, 0)].tile.splines[1];
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin((0, 0)));
        let p = c.point_at(s.length * 0.5);
        (p.x, p.y, p.z)
    };
    // from above the flyover's deck
    let got = ed.pick(&mut assets, DVec3::new(x, y, z + 50.0), -DVec3::Z, Some(DVec3::new(x, y, 0.0)));
    assert_eq!(got, Some(Sel::Spline((0, 0), 2)), "the flyover, not the road under it");
    // and from under it, looking up at it
    let got = ed.pick(&mut assets, DVec3::new(x, y, z - 2.0), DVec3::Z, None);
    assert_eq!(got, Some(Sel::Spline((0, 0), 2)), "the flyover from below");
}

/// The look past what the ray cannot meet takes an object at its height on the ground: on
/// a map whose ground stands hundreds of metres high, an object stood on it is picked.
#[test]
fn an_object_on_high_ground_is_picked() {
    use glam::Vec3;
    let mut doc = flat_map(1);
    doc.tiles.insert((0, 0), crate::doc::TileDoc::new_flat(700.0));
    add_object(&mut doc, (0, 0), 9, 150.0, 150.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects[0].file = "Sceneryobjects\\wall.sco".into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let wall = omsi_geometry::MeshData {
        positions: vec![Vec3::new(0.0, -4.0, 0.0), Vec3::new(0.0, 4.0, 0.0), Vec3::new(0.0, 4.0, 4.0), Vec3::new(0.0, -4.0, 4.0)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let wall = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: wall, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-0.1, -4.0, 0.0),
        hi: Vec3::new(0.1, 4.0, 4.0),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\wall.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(wall)));
    // (from the west, level, two metres above the ground the wall stands on)
    let got = ed.pick(&mut assets, DVec3::new(100.0, 150.0, 702.0), DVec3::X, None);
    assert_eq!(got, Some(Sel::Object((0, 0), 9)), "the wall on the ground 700 m up");
}

/// A long straight road is picked far past the tile it starts in: the tiles a ray is
/// looked for on reach as far as what stands on them does.
#[test]
fn a_long_spline_is_picked_far_past_its_own_tile() {
    let mut doc = flat_map(3);
    // (east from (100, 150), 700 m: it ends in the third tile)
    add_spline(&mut doc, (0, 0), 1, 100.0, 150.0, 90.0, 700.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    // (straight down onto it 550 m from where it starts, two tiles on)
    let got = ed.pick(&mut assets, DVec3::new(650.0, 150.0, 50.0), -DVec3::Z, None);
    assert_eq!(got, Some(Sel::Spline((0, 0), 1)));
}

/// A spline drawn in front of an object is the one a click gives, even though the two
/// meet the ground within a metre and a half of each other. The object keeps the click
/// when it is the thing in front, as a lamp standing on the road is.
#[test]
fn a_spline_in_front_of_an_object_is_picked_and_an_object_on_the_road_keeps_its_click() {
    use glam::Vec3;
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].pos[2] = 2.0;
    // (a wall a metre behind the spline's line, so one ray meets the spline first and the
    // wall just after, at almost the same place on the ground)
    add_object(&mut doc, (0, 0), 9, 101.2, 130.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects[0].file = "Sceneryobjects\\wall.sco".into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    let quad = |z0: f32, z1: f32| omsi_geometry::MeshData {
        positions: vec![Vec3::new(0.0, -4.0, z0), Vec3::new(0.0, 4.0, z0), Vec3::new(0.0, 4.0, z1), Vec3::new(0.0, -4.0, z1)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let wall = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: quad(0.0, 4.0), materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-0.1, -4.0, 0.0),
        hi: Vec3::new(0.1, 4.0, 4.0),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\wall.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(wall)));
    // (from the west, a little above the spline, through it and on into the wall)
    let from = DVec3::new(80.0, 130.0, 4.0);
    let at = DVec3::new(100.0, 130.0, 2.0);
    let got = ed.pick(&mut assets, from, (at - from).normalize(), None);
    assert_eq!(got, Some(Sel::Spline((0, 0), 1)), "the spline in front, not the wall behind it");
    // (a lamp standing on the road: the ray meets the lamp and then the road under it)
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    add_object(&mut doc, (0, 0), 9, 100.0, 130.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects[0].file = "Sceneryobjects\\lamp.sco".into();
    ed.open(doc);
    let deck = omsi_geometry::MeshData {
        positions: vec![Vec3::new(-0.4, -0.4, 2.0), Vec3::new(0.4, -0.4, 2.0), Vec3::new(0.4, 0.4, 2.0), Vec3::new(-0.4, 0.4, 2.0)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let lamp = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: deck, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-0.4, -0.4, 0.0),
        hi: Vec3::new(0.4, 0.4, 2.0),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\lamp.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(lamp)));
    let got = ed.pick(&mut assets, DVec3::new(100.0, 130.0, 20.0), -DVec3::Z, Some(DVec3::new(100.0, 130.0, 0.0)));
    assert_eq!(got, Some(Sel::Object((0, 0), 9)), "the lamp on the road, not the road under it");
    // (the same aim, with the object a hand's breadth under the spline: the spline is what
    // the ray meets first, and it is the one picked, not the object below it)
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].pos[2] = 0.15;
    add_object(&mut doc, (0, 0), 9, 100.0, 130.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects[0].file = "Sceneryobjects\\slab.sco".into();
    ed.open(doc);
    let slab = omsi_geometry::MeshData {
        positions: vec![Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0), Vec3::new(-2.0, 2.0, 0.0)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let under = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: slab, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-2.0, -2.0, 0.0),
        hi: Vec3::new(2.0, 2.0, 0.0),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\slab.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(under)));
    let got = ed.pick(&mut assets, DVec3::new(100.0, 130.0, 20.0), -DVec3::Z, Some(DVec3::new(100.0, 130.0, 0.0)));
    assert_eq!(got, Some(Sel::Spline((0, 0), 1)), "the spline 15 cm over the object, not the object under it");
    // (a second click takes the object under it, and the click after that the spline again)
    let lib = crate::library::Library::default();
    ed.hover_ray(&mut assets, &lib, DVec3::new(100.0, 130.0, 20.0), -DVec3::Z);
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.selected, Some(Sel::Spline((0, 0), 1)));
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.selected, Some(Sel::Object((0, 0), 9)), "the click after the spline takes the object under it");
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.selected, Some(Sel::Spline((0, 0), 1)), "the click after that takes the spline again");
}

/// A click on an object standing along a road picks that road: the lamps, rails and bays a
/// map lays along a spline (`[spline_att]`) are drawn with no selection of their own, so a
/// click on one used to give nothing at all and its row could only be reached by finding the
/// road under it. They belong to the road they stand on, and are picked, tinted and edited
/// as it ("Objects along the road" in the properties).
///
/// Each `[splineAttachement]` record is a thing of its own, so a click on one of its copies
/// picks that record (not the road it stands on).
#[test]
fn a_click_on_an_object_along_a_road_picks_that_object() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    // (a row of them every ten metres, a metre above the road, so its copies are the first
    // thing the ray meets - as a lamp or a sign standing on the road would be)
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
        file: "Sceneryobjects\\lamp.sco".into(),
        id: 5,
        spline_index: 0,
        offset: [0.0, 1.0, 0.0],
        interval: 10.0,
        range: 40.0,
        ..Default::default()
    });
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (a model of its own: the record's file is not on this machine, and the pick needs its
    // size; one metre up, its place is nearer the ray than the road under it)
    assets.objects.insert("sceneryobjects\\lamp.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(crate::assets::ObjectModel::default())));
    // where the row's objects stand, as the renderer puts them there
    let spots = {
        let d = ed.doc.as_ref().unwrap();
        let t = &d.tiles[&(0, 0)].tile;
        let row = &t.spline_attachments[0];
        crate::place::row_objects(row, &t.splines, tile_origin((0, 0)), &crate::place::row_index(d))
    };
    assert!(spots.len() > 1, "the row has objects to click on: {}", spots.len());
    for ro in spots.iter().take(3) {
        let p = ro.pose.pos;
        let got = ed.pick(&mut assets, DVec3::new(p.x, p.y, p.z + 30.0), -DVec3::Z, Some(DVec3::new(p.x, p.y, 0.0)));
        assert_eq!(got, Some(Sel::Attached((0, 0), 5)), "clicking the row's object picks that record, at {:?}", p);
    }
    // (and the road under it is still there to be clicked, a little to the side)
    let p = spots[1].pose.pos;
    let got = ed.pick(&mut assets, DVec3::new(p.x + 2.0, p.y, 30.0), -DVec3::Z, Some(DVec3::new(p.x + 2.0, p.y, 0.0)));
    assert_eq!(got, Some(Sel::Spline((0, 0), 1)));
}

/// A tree is drawn as two crossed cards of a texture, not as a mesh: aimed at its crown, no
/// triangle is there to be met, and the road under it was picked instead. The box the model
/// was measured with is the crown's own size, so it answers for the tree - and only for a
/// tree: a building's box holds its courtyard, and taking it for the building took clicks
/// from whatever really stood under the cursor.
#[test]
fn a_tree_drawn_as_crossed_cards_is_picked_by_its_crown() {
    use glam::Vec3;
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
        file: "Sceneryobjects\\tree.sco".into(),
        id: 5,
        spline_index: 0,
        offset: [0.0, 0.0, 20.0],
        interval: 10.0,
        range: 20.0,
        ..Default::default()
    });
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (a trunk of one small mesh and a crown of two crossed cards, as a tree is)
    let trunk = omsi_geometry::MeshData {
        positions: vec![Vec3::new(-0.2, -0.2, 0.0), Vec3::new(0.2, -0.2, 0.0), Vec3::new(0.2, 0.2, 0.0), Vec3::new(-0.2, 0.2, 0.0)],
        normals: Vec::new(),
        uvs: vec![],
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let model = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: trunk, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-2.5, -2.5, 0.0),
        hi: Vec3::new(2.5, 2.5, 10.0),
        tree: Some((vec![], "tree.tga".into(), 10.0, 1.0)),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\tree.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let spots = {
        let d = ed.doc.as_ref().unwrap();
        let t = &d.tiles[&(0, 0)].tile;
        crate::place::row_objects(&t.spline_attachments[0], &t.splines, tile_origin((0, 0)), &crate::place::row_index(d))
    };
    let p = spots[0].pose.pos;
    // (aimed at the middle of the crown, where only the cards are drawn)
    let crown = p + DVec3::new(0.0, 0.0, 6.0);
    let from = crown + DVec3::new(18.0, -18.0, 18.0);
    let got = ed.pick(&mut assets, from, (crown - from).normalize(), Some(DVec3::new(p.x, p.y, 0.0)));
    assert_eq!(got, Some(Sel::Attached((0, 0), 5)));
}

/// A footpath is not joined into a road, but with the option on it is still drawn to a free
/// end near the cursor. A road's end is only the place (the road keeps its link); another
/// footpath's end is linked, so the two run on as one.
#[test]
fn a_footpath_is_drawn_to_a_free_end_without_joining_the_road() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 40.0, 0, 0);
    add_spline(&mut doc, (0, 0), 2, 200.0, 100.0, 0.0, 40.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[1].file = "Splines\\foot.sli".into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some("Splines\\foot.sli".into());
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    let foot = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -0.2, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 0.2, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 0.2,
    };
    assert!(!foot.joinable());
    assert!(road.joinable());
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    assets.splines.insert("splines\\foot.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(foot)));
    let lib = crate::library::Library::default();
    // (beside the road's far end: the footpath is drawn to it, and the road stays free)
    ed.road_start = Some((Anchor { pos: DVec3::new(80.0, 140.0, 0.0), ..Default::default() }, false));
    ed.hover_point(&mut assets, &lib, DVec3::new(103.0, 138.0, 0.0));
    let snap = ed.road_snap.expect("the road's end was not a place to draw to");
    assert!(snap.spline.is_none(), "a footpath does not take a road's link");
    assert!((snap.pos.truncate() - DVec2::new(100.0, 140.0)).length() < 0.05, "{:?}", snap.pos);
    ed.left_press(&mut assets, &lib, false);
    let d = ed.doc.as_ref().unwrap();
    assert_eq!(d.spline((0, 0), 1).unwrap().next_id, 0, "the road's end stays free");
    let made = d.tiles[&(0, 0)].tile.splines.iter().find(|s| s.id != 1 && s.id != 2).expect("the footpath was not built");
    let end = omsi_geometry::SplineCurve::from_map(made, tile_origin((0, 0))).end_point();
    assert!((end.truncate() - DVec2::new(100.0, 140.0)).length() < 0.05, "{end:?}");
    // (another footpath's end is linked, so the two run on as one)
    ed.road_start = Some((Anchor { pos: DVec3::new(180.0, 140.0, 0.0), ..Default::default() }, false));
    ed.hover_point(&mut assets, &lib, DVec3::new(202.0, 138.0, 0.0));
    let snap = ed.road_snap.expect("the other footpath's end was not found");
    assert_eq!(snap.spline, Some(((0, 0), 2, true)));
    ed.left_press(&mut assets, &lib, false);
    let d = ed.doc.as_ref().unwrap();
    let linked = d.spline((0, 0), 2).unwrap().next_id;
    assert_ne!(linked, 0, "the two footpaths were not linked");
    assert_eq!(d.find_spline(linked).unwrap().1.next_id, 2);
}

/// A kerb without AI paths whose line lies beside it is caught where it is drawn, the middle
/// of its profile (#55): another kerb of its type goes on from its line and is linked, a fence
/// is drawn to the kerb itself, keeping its way.
#[test]
fn a_kerbs_end_is_caught_where_it_is_drawn() {
    let mut doc = flat_map(1);
    // (a kerb running north from (100, 100) to (100, 140), drawn 3 to 3.4 m east of its line)
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 40.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = "Splines\\kerb.sli".into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let model = |x0: f32, x1: f32| crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: x0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: x1, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: x0.abs().max(x1.abs()),
    };
    assert!(!model(3.0, 3.4).joinable());
    assets.splines.insert("splines\\kerb.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model(3.0, 3.4))));
    assets.splines.insert("splines\\fence.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model(-0.05, 0.05))));
    let lib = crate::library::Library::default();
    let seen = DVec2::new(103.2, 140.0);
    // (the same kerb, started near what is drawn: from the line's end, linked)
    ed.road_type = Some("Splines\\kerb.sli".into());
    ed.hover_point(&mut assets, &lib, DVec3::new(104.5, 141.0, 0.0));
    let snap = ed.road_snap.expect("the kerb's end was not caught where it is drawn");
    assert!((snap.pos.truncate() - DVec2::new(100.0, 140.0)).length() < 1e-6, "{:?}", snap.pos);
    assert_eq!(snap.spline, Some(((0, 0), 1, true)));
    // (a fence drawn to it from the north: its line ends on the kerb's middle, arriving
    // along the kerb's way)
    ed.road_type = Some("Splines\\fence.sli".into());
    ed.road_start = Some((Anchor { pos: DVec3::new(103.2, 180.0, 0.0), ..Default::default() }, false));
    ed.hover_point(&mut assets, &lib, DVec3::new(105.5, 140.5, 0.0));
    let snap = ed.road_snap.expect("the kerb's end was not caught");
    assert!((snap.pos.truncate() - seen).length() < 1e-6, "{:?}", snap.pos);
    assert!(snap.spline.is_none(), "beside the kerb's line it is not linked");
    ed.left_press(&mut assets, &lib, false);
    let d = ed.doc.as_ref().unwrap();
    assert_eq!(d.spline((0, 0), 1).unwrap().next_id, 0, "the kerb stays as it was");
    let made = d.tiles[&(0, 0)].tile.splines.iter().filter(|s| s.id != 1).collect::<Vec<_>>();
    let last = made.iter().find(|s| s.next_id == 0).expect("the fence was not built");
    let c = omsi_geometry::SplineCurve::from_map(last, tile_origin((0, 0)));
    assert!((c.end_point().truncate() - seen).length() < 0.01, "{:?}", c.end_point());
    let off = (roads::norm_deg(c.heading_at(last.length)) - 180.0).abs();
    assert!(off < 0.5, "it arrives along the kerb's way: {}", c.heading_at(last.length));
}

/// A building is what it draws, not the box it was measured with: its box holds its
/// courtyard, and the gap between two wings, and it is met before the faces inside it - so
/// taking it for the building made a building take the click from the lamp that really
/// stands under the cursor ("every building gives the wrong thing").
#[test]
fn a_building_is_what_it_draws_not_the_box_it_was_measured_with() {
    use glam::Vec3;
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 200.0, 0, 0);
    // (the lamp at (102, 100), inside the building's box, which reaches from x 70 to 110
    // and y 80 to 120)
    add_object(&mut doc, (0, 0), 9, 102.0, 100.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(omsi_map::MapObject { file: "Sceneryobjects\\house.sco".into(), id: 10, pos: [90.0, 100.0, 0.0], ..Default::default() });
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (a lamp: a thin post of two triangles)
    let post = omsi_geometry::MeshData {
        positions: vec![Vec3::new(-0.1, -0.1, 0.0), Vec3::new(0.1, -0.1, 0.0), Vec3::new(0.1, 0.1, 4.0), Vec3::new(-0.1, 0.1, 4.0)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let lamp = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: post, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-0.1, -0.1, 0.0),
        hi: Vec3::new(0.1, 0.1, 4.0),
        ..Default::default()
    };
    // (a building: one roof at the top of a 40 m box, the rest of the box empty air)
    let wall = omsi_geometry::MeshData {
        positions: vec![Vec3::new(-20.0, -20.0, 12.0), Vec3::new(20.0, -20.0, 12.0), Vec3::new(20.0, 20.0, 12.0), Vec3::new(-20.0, 20.0, 12.0)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let house = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: wall, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-20.0, -20.0, 0.0),
        hi: Vec3::new(20.0, 20.0, 12.0),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\x.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(lamp)));
    assets.objects.insert("sceneryobjects\\house.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(house)));
    // (looking along the box, from in front of it: the lamp is the only thing drawn there.
    // The building's box starts five metres nearer, and it used to take the click.)
    let got = ed.pick(&mut assets, DVec3::new(102.0, 85.0, 2.0), DVec3::Y, Some(DVec3::new(102.0, 100.0, 0.0)));
    assert_eq!(got, Some(Sel::Object((0, 0), 9)), "the building took the click from what is drawn in front of it");
}

/// The face of an object under the cursor is found where the object draws it, at its own
/// height: a spline's end laid there is on the deck, not on the ground beneath it - and the
/// object's box (which reaches from the ground up) is no face.
#[test]
fn a_spline_end_is_laid_on_the_face_under_the_cursor() {
    use glam::Vec3;
    let mut doc = flat_map(1);
    // (a road running north from (100, 100) to (100, 160))
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    // (a platform's deck: a flat face 5 m up, its box reaching down to the ground)
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(omsi_map::MapObject { file: "Sceneryobjects\\deck.sco".into(), id: 10, pos: [100.0, 170.0, 0.0], ..Default::default() });
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    ed.select(Some(Sel::Spline((0, 0), 1)));
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let deck = omsi_geometry::MeshData {
        positions: vec![Vec3::new(-10.0, -10.0, 5.0), Vec3::new(10.0, -10.0, 5.0), Vec3::new(10.0, 10.0, 5.0), Vec3::new(-10.0, 10.0, 5.0)],
        normals: Vec::new(),
        uvs: Vec::new(),
        ranges: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let model = crate::assets::ObjectModel {
        parts: vec![crate::assets::Part { mesh: deck, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
        lo: Vec3::new(-10.0, -10.0, 0.0),
        hi: Vec3::new(10.0, 10.0, 5.0),
        ..Default::default()
    };
    assets.objects.insert("sceneryobjects\\deck.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let lib = crate::library::Library::default();
    ed.snap_surface = true;
    // (aimed down at the deck, from 60 m over it)
    let from = DVec3::new(100.0, 170.0, 60.0);
    ed.hover_ray(&mut assets, &lib, from, -DVec3::Z);
    let face = ed.surface.expect("the deck was not found under the cursor");
    assert!((face.z - 5.0).abs() < 1e-6, "{face:?}");
    // (its end dragged there: it goes onto the deck, 5 m up, not onto the ground)
    ed.drag = Drag::Reshape((0, 0), 1, Handle::End);
    ed.tick(&mut assets, 0.016, true);
    ed.tick(&mut assets, 0.0, false);
    let doc = ed.doc.as_ref().unwrap();
    // (the road is cut into pieces, each 50 m at most: the last one ends on the deck)
    let mut last = doc.spline((0, 0), 1).unwrap().clone();
    while last.next_id != 0 {
        last = doc.spline((0, 0), last.next_id).unwrap().clone();
    }
    let c = omsi_geometry::SplineCurve::from_map(&last, tile_origin((0, 0)));
    assert!((c.end_point().z - 5.0).abs() < 0.01, "{:?}", c.end_point());
    assert!((c.end_point().truncate() - DVec2::new(100.0, 170.0)).length() < 0.05, "{:?}", c.end_point());
    // (with snapping off it goes back to the ground's height)
    ed.snap_surface = false;
    ed.hover_ray(&mut assets, &lib, from, -DVec3::Z);
    assert!(ed.surface.is_none());
}

/// A road's own edge is where a spline's end laid beside it goes: the side of its drawn
/// ribbon, at the road's height there - not the ground beside it. A spline road is as good
/// as an object's mesh for this.
#[test]
fn a_spline_end_is_laid_on_the_edge_of_the_road_beside_it() {
    let mut doc = flat_map(1);
    // (a road running north from (100, 100) to (100, 160))
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    ed.snap_surface = true;
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (a road 8 m wide: its own edges 4 m either side of its line)
    let model = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let lib = crate::library::Library::default();
    // (aimed at the asphalt a little outside its right edge)
    let from = DVec3::new(104.4, 130.0, 40.0);
    ed.hover_ray(&mut assets, &lib, from, -DVec3::Z);
    let edge = ed.surface.expect("the road's edge was not found under the cursor");
    assert!((edge - DVec3::new(104.0, 130.0, 0.0)).length() < 0.05, "{edge:?}");
    // (aimed 5.5 m out - further than the edge is taken hold of - nothing is snapped to)
    ed.hover_ray(&mut assets, &lib, DVec3::new(105.9, 130.0, 40.0), -DVec3::Z);
    assert!(ed.surface.is_none());
    // (over the middle of it: the road's own surface, at the road's height there, not an edge)
    ed.hover_ray(&mut assets, &lib, DVec3::new(101.0, 130.0, 40.0), -DVec3::Z);
    let middle = ed.surface.expect("the road's surface was not found under the cursor");
    assert!((middle - DVec3::new(101.0, 130.0, 0.0)).length() < 0.05, "{middle:?}");
    // (its own edge is not a snap: taking hold of an end must not throw it sideways)
    ed.select(Some(Sel::Spline((0, 0), 1)));
    ed.drag = Drag::Reshape((0, 0), 1, Handle::End);
    ed.hover_ray(&mut assets, &lib, from, -DVec3::Z);
    assert!(ed.surface.is_none(), "the end was thrown onto its own edge");
    ed.drag = Drag::None;
    // (its end dragged there: it goes onto the edge, not onto the ground beside it)
    ed.hover_ray(&mut assets, &lib, from, -DVec3::Z);
    ed.select(Some(Sel::Spline((0, 0), 1)));
    ed.drag = Drag::Reshape((0, 0), 1, Handle::End);
    ed.tick(&mut assets, 0.016, true);
    ed.tick(&mut assets, 0.0, false);
    let doc = ed.doc.as_ref().unwrap();
    let mut last = doc.spline((0, 0), 1).unwrap().clone();
    while last.next_id != 0 {
        last = doc.spline((0, 0), last.next_id).unwrap().clone();
    }
    let c = omsi_geometry::SplineCurve::from_map(&last, tile_origin((0, 0)));
    assert!((c.end_point().truncate() - DVec2::new(104.0, 130.0)).length() < 0.05, "{:?}", c.end_point());
}

/// A record standing on its own road is its own thing, clicked from any side: the road was
/// met where the ray first came within a lane's width of it - several metres before the
/// road itself when the eye is high - so a parking bay, a low shrub or a bench along a road
/// was always behind the road and could not be clicked at all.
#[test]
fn a_record_lying_on_its_road_is_picked_from_a_slant() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
        file: "Sceneryobjects\\bay.sco".into(),
        id: 5,
        spline_index: 0,
        // (a parking bay: a flat picture laid on the road itself)
        offset: [0.0, 0.02, 10.0],
        interval: 10.0,
        range: 40.0,
        ..Default::default()
    });
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let model = crate::assets::ObjectModel { lo: glam::Vec3::new(-1.0, -2.4, 0.0), hi: glam::Vec3::new(1.0, 2.4, 0.1), ..Default::default() };
    assets.objects.insert("sceneryobjects\\bay.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let spots = {
        let d = ed.doc.as_ref().unwrap();
        let t = &d.tiles[&(0, 0)].tile;
        crate::place::row_objects(&t.spline_attachments[0], &t.splines, tile_origin((0, 0)), &crate::place::row_index(d))
    };
    let p = spots[0].pose.pos;
    // (the eye 25 m up and 25 m to the side, as a person looks at a bay across the road)
    let from = p + DVec3::new(25.0, -25.0, 25.0);
    let got = ed.pick(&mut assets, from, (p - from).normalize(), Some(DVec3::new(p.x, p.y, 0.0)));
    assert_eq!(got, Some(Sel::Attached((0, 0), 5)));
}

/// A click names the object the ray meets first. Checked on a real city map: aiming at the
/// middle of a building from above and to the side, what the pick names has to be what a
/// walk over every object of every tile says is met first - not a nearer one in a tile the
/// aim's ground point does not fall on, and not a farther one.
#[test]
fn a_click_names_the_object_whose_faces_it_meets() {
    let _map = crate::doc::one_map();
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2 installation: skipped");
        return;
    };
    let cfg = omsi.join("maps").join("Berlin-Spandau").join("global.cfg");
    if !cfg.is_file() {
        eprintln!("no Berlin-Spandau: skipped");
        return;
    }
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    // (the objects big enough to be buildings, and the tiles they stand on)
    let spots: Vec<(TileKey, i64)> = {
        let d = ed.doc.as_ref().unwrap();
        let mut v: Vec<(TileKey, i64)> = d.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().map(move |o| (*k, o.id))).collect();
        v.sort();
        v
    };
    let mut aims = 0;
    let mut tested = 0;
    let mut invented: Vec<String> = Vec::new();
    for (k, id) in spots.iter().step_by(9) {
        let ob = match ed.doc.as_ref().unwrap().object(*k, *id) {
            Some(o) => o.clone(),
            None => continue,
        };
        let Some(model) = assets.object_wait(&ob.file, 2000) else { continue };
        if (model.hi - model.lo).truncate().length() < 8.0 || model.parts.is_empty() {
            continue;
        }
        aims += 1;
        // (from above and to the side, at the middle of what it draws)
        let world = ed.doc.as_ref().unwrap().object_world(*k, &ob, model.abs_height);
        let rel = crate::render::object_matrix(DVec3::ZERO, ob.rot);
        let centre = world.as_vec3() + rel.transform_point3(model.centre());
        let from = centre.as_dvec3() + DVec3::new(30.0, -30.0, 22.0);
        let dir = (centre.as_dvec3() - from).normalize();
        let g = ed.doc.as_ref().unwrap().ground(centre.truncate().as_dvec2());
        let got = ed.pick(&mut assets, from, dir, Some(DVec3::new(centre.x as f64, centre.y as f64, g)));
        let Some(Sel::Object(gk, gid)) = got else { continue };
        // what the ray really meets first, over every object's own faces - a tree by the
        // cards it is drawn as and the shape of its picture, as the pick meets it
        let mut truth = f64::MAX;
        let mut named = f64::INFINITY;
        let aim = dir.as_vec3();
        let dist = |assets: &mut Assets, mat: &glam::Mat4, m: &crate::assets::ObjectModel| -> Option<f64> {
            if let Some((dirs, tex, h, r)) = m.tree.clone() {
                let mask = assets.tree_mask(&dirs, &tex);
                let cards = ray_tree(glam::Vec3::ZERO, aim, mat, h, r, mask.as_deref());
                let meshes = m.parts.iter().filter_map(|p| omsi_geometry::ray_mesh(glam::Vec3::ZERO, aim, &p.mesh, mat)).reduce(f32::min).map(|t| t as f64);
                return match (cards, meshes) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
            (!m.parts.is_empty()).then(|| ray_model(glam::Vec3::ZERO, aim, mat, m)).flatten()
        };
        for (tk, t) in ed.doc.as_ref().unwrap().tiles.iter() {
            for o in &t.tile.objects {
                let Some(m) = assets.object(&o.file) else { continue };
                let w = ed.doc.as_ref().unwrap().object_world(*tk, o, m.abs_height);
                let mat = crate::render::object_matrix(w - from, o.rot);
                let Some(d) = dist(&mut assets, &mat, &m) else { continue };
                if d < truth {
                    truth = d;
                }
                if *tk == gk && o.id == gid {
                    named = d;
                }
            }
        }
        // (the ones hanging on others are a list of their own: an aim that ends on one is
        // not what this checks)
        if named.is_finite() && named > truth + 0.01 && invented.len() < 6 {
            invented.push(format!("{} {gk:?}#{gid}: met at {named:.2} m, but {truth:.2} m is the first face on the ray", ob.file));
        }
        if named.is_finite() {
            tested += 1;
        }
    }
    for i in &invented {
        eprintln!("{i}");
    }
    assert!(tested > 10, "aims answered by an object of the map: {tested} of {aims}");
    assert!(invented.is_empty(), "an object answered from where nothing of it is drawn");
}

/// DIAGNOSIS (temporary): one click, in full.
///
/// `OPENMAPPER_POINT` is the eye (`x,y,z`), `OPENMAPPER_AIM` the place aimed at; both in
/// the map's own coordinates, as the status bar shows them. Prints what the pick answers,
/// and everything the ray comes near on the way - each with how far along, how far to the
/// side, and whether it is inside its own width - so a click that answers wrongly says why.
#[test]
#[ignore = "one click on a whole map: run by hand with OPENMAPPER_POINT and OPENMAPPER_AIM"]
fn diag_one_click() {
    let _map = crate::doc::one_map();
    let map = std::env::var("OPENMAPPER_SWEEP_MAP").unwrap_or_else(|_| "London".into());
    let parse = |v: &str| -> Option<DVec3> {
        let n: Vec<f64> = v.split(',').filter_map(|q| q.trim().parse().ok()).collect();
        (n.len() == 3).then(|| DVec3::new(n[0], n[1], n[2]))
    };
    let Some(eye) = std::env::var("OPENMAPPER_POINT").ok().and_then(|v| parse(&v)) else {
        eprintln!("OPENMAPPER_POINT=x,y,z and OPENMAPPER_AIM=x,y,z: skipped");
        return;
    };
    let Some(aim) = std::env::var("OPENMAPPER_AIM").ok().and_then(|v| parse(&v)) else {
        eprintln!("OPENMAPPER_AIM=x,y,z: skipped");
        return;
    };
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2: skipped");
        return;
    };
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let cfg = omsi.join("maps").join(&map).join("global.cfg");
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);

    let dir = (aim - eye).normalize();
    let gh = ed.ground_hit(eye, dir);
    eprintln!("EYE {eye:?} AIM {aim:?}");
    eprintln!("GROUND HIT {gh:?} at {:?} m along", gh.map(|q| (q - eye).length()));
    eprintln!("PICK {:?}", ed.pick(&mut assets, eye, dir, gh));

    let doc = ed.doc.as_ref().unwrap();
    let radius = 30.0;
    eprintln!("--- roads whose line passes within {radius} m of the aim");
    let mut near: Vec<(f64, TileKey, i64, String, f64, f64, f64, f64)> = Vec::new();
    for (k, t) in doc.tiles.iter() {
        let org = tile_origin(*k);
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            let c = omsi_geometry::SplineCurve::from_map(s, org);
            let n = (s.length / 2.0).ceil().max(2.0) as usize;
            let mut closest = f64::MAX;
            let mut at = 0.0;
            let mut prev = c.point_at(0.0);
            for i in 1..=n {
                let next = c.point_at(s.length * i as f64 / n as f64);
                let q = prev + (next - prev) * 0.5;
                let d = (q.truncate() - aim.truncate()).length();
                if d < closest {
                    closest = d;
                    at = (i as f64 - 0.5) / n as f64 * s.length;
                }
                prev = next;
            }
            if closest > radius {
                continue;
            }
            let hw = assets.spline_wait(&s.file, 3000).map(|m| (m.half_width as f64).max(1.5)).unwrap_or(3.0);
            let top = assets.spline(&s.file).map(|m| m.top() as f64).unwrap_or(0.0);
            // (how this road is met by the aim, as the pick meets it)
            let standing = top > 0.05;
            let mut best: Option<(f64, f64)> = None;
            let mut prev = c.point_at(0.0);
            for i in 1..=n {
                let next = c.point_at(s.length * i as f64 / n as f64);
                let met = if standing { ray_wall_piece(eye, dir, prev, next, top) } else { ray_near_piece(eye, dir, prev, next) };
                if let Some((lat, cross)) = met {
                    if best.map(|b| lat < b.0).unwrap_or(true) {
                        best = Some((lat, cross));
                    }
                }
                prev = next;
            }
            let (lat, cross) = best.unwrap_or((f64::MAX, f64::MAX));
            near.push((cross, *k, s.id, s.file.clone(), hw, top, lat, closest));
            let _ = at;
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (cross, k, id, file, hw, top, lat, closest) in near.iter() {
        if *lat > *hw {
            continue;
        }
        let real = assets.spline(file).map(|m| m.half_width as f64).unwrap_or(-1.0);
        eprintln!("ROAD {file} {k:?}#{id}: {cross:.2} m along, {lat:.3} m to the side (picked as {hw:.2} m wide, drawn {real:.2} m, top {top:.2}); its line is {closest:.1} m from the aim");
    }

    eprintln!("--- objects whose box the ray meets");
    let ov = glam::Vec3::ZERO;
    let dv = dir.as_vec3();
    let mut hits: Vec<(f64, TileKey, i64, String, f64)> = Vec::new();
    for (k, t) in doc.tiles.iter() {
        for ob in &t.tile.objects {
            let Some(model) = assets.object_wait(&ob.file, 3000) else { continue };
            let world = doc.object_world(*k, ob, model.abs_height);
            let m = object_matrix(world - eye, ob.rot);
            let Some(t0) = ray_object_box(ov, dv, &m, model.lo, model.hi) else { continue };
            if (t0 as f64) > (gh.map(|q| (q - eye).length()).unwrap_or(f64::MAX)) + 2.0 {
                continue;
            }
            let hit = if let Some((dirs, tex, h, r)) = model.tree.clone() {
                let mask = assets.tree_mask(&dirs, &tex);
                ray_tree(ov, dv, &m, h, r, mask.as_deref())
            } else {
                ray_model(ov, dv, &m, &model)
            };
            hits.push((t0 as f64, *k, ob.id, ob.file.clone(), hit.unwrap_or(f64::MAX)));
            if let Some(h) = hit {
                let _ = h;
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (t0, k, id, file, drawn) in hits.iter().take(10) {
        eprintln!("OBJECT {file} {k:?}#{id}: box met at {t0:.2} m, drawn face at {drawn:.2} m");
    }
}

/// DIAGNOSIS (temporary): the road under a tree.
///
/// A tree is drawn as two crossed cards; its box is a square as wide as its crown, reaching
/// the ground, so it stood in front of the pavement, the kerb, the road and the lamps round
/// and under every trunk - on a map lined with trees, "most of it cannot be selected under
/// a tree". Every road running under a crown is aimed at from four sides: what answers must
/// be the road.
#[test]
#[ignore = "sweeps a whole map: run by hand with OPENMAPPER_SWEEP_MAP"]
fn diag_under_trees() {
    let _map = crate::doc::one_map();
    let map = std::env::var("OPENMAPPER_SWEEP_MAP").unwrap_or_else(|_| "London".into());
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2: skipped");
        return;
    };
    let cfg = omsi.join("maps").join(&map).join("global.cfg");
    if !cfg.is_file() {
        eprintln!("no {map}: skipped");
        return;
    }
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let off_of = |el: f64, az: f64| {
        let (e, a) = (el.to_radians(), az.to_radians());
        DVec3::new(e.cos() * a.cos(), e.cos() * a.sin(), e.sin())
    };

    // (a tree is drawn as two crossed cards; its box is a square as wide as its crown
    // reaching the ground, so it stood in front of everything round and under it. Aimed
    // at from four sides, the road under a tree must answer as the road.)
    let trees: Vec<(TileKey, i64, f64, f64)> = {
        let d = ed.doc.as_ref().unwrap();
        let mut v: Vec<(TileKey, i64, f64, f64)> = Vec::new();
        for (k, t) in &d.tiles {
            for ob in &t.tile.objects {
                let Some(m) = assets.object_wait(&ob.file, 3000) else { continue };
                let Some((_, _, h, r)) = &m.tree else { continue };
                let w = (h * r * 0.5) as f64;
                let p = d.object_world(*k, ob, m.abs_height);
                v.push((*k, ob.id, w, p.z));
            }
        }
        v.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        v
    };
    ed.hide = [false, false, false];
    let (mut diag_sampled, mut diag_near) = (0usize, 0usize);
    let (mut u_seen, mut u_road, mut u_tree, mut u_other, mut u_none) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut u_bad: Vec<String> = Vec::new();
    for (ti, (k, id, w, _)) in trees.iter().enumerate() {
        if ti % 37 != 0 {
            continue;
        }
        diag_sampled += 1;
        let Some(ob) = ed.doc.as_ref().unwrap().object(*k, *id).cloned() else { continue };
        let Some(model) = assets.object(&ob.file) else { continue };
        let origin = ed.doc.as_ref().unwrap().object_world(*k, &ob, model.abs_height);
        // (the roads through its footprint, in this tile and the eight round it)
        let mut near: Vec<(TileKey, i64)> = Vec::new();
        let (tx, ty) = (k.0, k.1);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let tk = (tx + dx, ty + dy);
                let Some(t) = ed.doc.as_ref().unwrap().tiles.get(&tk) else { continue };
                for s in t.tile.splines.iter().filter(|s| !s.deleted) {
                    let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(tk));
                    let n = (s.length / 2.0).ceil().max(2.0) as usize;
                    let hit = (0..=n).any(|i| (c.point_at(s.length * i as f64 / n as f64).truncate() - origin.truncate()).length() < *w + 1.5);
                    if hit {
                        near.push((tk, s.id));
                    }
                }
            }
        }
        diag_near += near.len();
        if diag_sampled <= 5 {
            eprintln!("TREE-AT {:?}#{id} w {w:.2} at {:?}: {} roads near", k, origin.truncate(), near.len());
        }
        for (sk, sid) in near {
            let Some(s) = ed.doc.as_ref().unwrap().spline(sk, sid).cloned() else { continue };
            let Some(sm) = assets.spline_wait(&s.file, 3000) else { continue };
            if sm.is_ai_path() || s.length < 1.0 {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(&s, tile_origin(sk));
            // (the piece of it that runs under the crown)
            let n = (s.length / 1.0).ceil().max(2.0) as usize;
            let mut under: Vec<DVec3> = Vec::new();
            for i in 0..=n {
                let q = c.point_at(s.length * i as f64 / n as f64);
                if (q.truncate() - origin.truncate()).length() < *w * 0.9 {
                    under.push(q);
                }
            }
            if under.is_empty() {
                continue;
            }
            u_seen += 1;
            let mut mine = false;
            let mut by_tree = false;
            let mut other = false;
            for q in under.iter().step_by((under.len() / 3).max(1)) {
                for (el, az) in [(40.0, 30.0), (40.0, 210.0), (20.0, 120.0), (20.0, 300.0)] {
                    let from = *q + off_of(el, az) * 3.0;
                    let dir = (*q - from).normalize();
                    let gh = ed.ground_hit(from, dir);
                    match ed.pick(&mut assets, from, dir, gh) {
                        Some(Sel::Spline(a, b)) if a == sk && b == sid => mine = true,
                        Some(Sel::Object(a, b)) => {
                            let is_tree = ed.doc.as_ref().unwrap().object(a, b).and_then(|o| assets.object_wait(&o.file, 3000)).map(|m| m.tree.is_some()).unwrap_or(false);
                            if is_tree {
                                by_tree = true
                            } else {
                                other = true
                            }
                        }
                        Some(_) => other = true,
                        None => {}
                    }
                }
            }
            if mine {
                u_road += 1;
            } else if by_tree {
                u_tree += 1;
                if u_bad.len() < 10 {
                    u_bad.push(format!("{} {sk:?}#{sid} at {:?} under a {:?}#{id} crown", s.file, under[0].truncate(), k));
                }
            } else if other {
                u_other += 1;
            } else {
                u_none += 1;
            }
        }
    }
    for b in &u_bad {
        eprintln!("UNDER-TREE {b}: the tree itself was picked");
    }
    // (and the tree itself must still answer when its leaves are what the aim meets)
    let (mut c_seen, mut c_ok) = (0usize, 0usize);
    let mut c_bad: Vec<String> = Vec::new();
    for (ti, (k, id, w, _)) in trees.iter().enumerate() {
        if ti % 41 != 0 {
            continue;
        }
        let Some(ob) = ed.doc.as_ref().unwrap().object(*k, *id).cloned() else { continue };
        let Some(model) = assets.object_wait(&ob.file, 3000) else { continue };
        let Some((_, _, h, r)) = model.tree.clone() else { continue };
        let _ = (h, r);
        let base = ed.doc.as_ref().unwrap().object_world(*k, &ob, model.abs_height);
        let Some((_, _, hh, _)) = model.tree.clone() else { continue };
        // (the middle of the crown, straight on and from the side)
        let aim = base + DVec3::new(0.0, 0.0, hh as f64 * 0.6);
        c_seen += 1;
        let mut hit = false;
        for (el, az) in [(5.0, 0.0), (5.0, 90.0), (25.0, 45.0)] {
            let from = aim + off_of(el, az) * (2.0 + *w);
            let dir = (aim - from).normalize();
            let gh = ed.ground_hit(from, dir);
            if matches!(ed.pick(&mut assets, from, dir, gh), Some(Sel::Object(a, b)) if a == *k && b == *id) {
                hit = true;
            }
        }
        if hit {
            c_ok += 1;
        } else if c_bad.len() < 6 {
            // (what answered instead, and whether the picture is solid where the aim met it)
            let from = aim + off_of(5.0, 0.0) * (2.0 + *w);
            let dir = (aim - from).normalize();
            let gh = ed.ground_hit(from, dir);
            let what = match ed.pick(&mut assets, from, dir, gh) {
                Some(Sel::Object(a, b)) => format!("object {:?}", ed.doc.as_ref().unwrap().object(a, b).map(|o| o.file.clone())),
                Some(s) => format!("{s:?}"),
                None => "nothing".into(),
            };
            let solid = assets.tree_mask(&model.tree.clone().unwrap().0, &model.tree.clone().unwrap().1).map(|m| m.solid(0.5, 0.4));
            c_bad.push(format!("{:?}#{id} crown {} m: {what}, picture solid at its middle {solid:?}", k, hh));
        }
    }
    for b in &c_bad {
        eprintln!("CROWN-MISS {b}: the tree itself was not picked at its leaves");
    }
    eprintln!("CROWNS {map}: {c_ok} of {c_seen} trees picked when aimed at their leaves");
    eprintln!("TREES {map}: {} with a [tree] block of their own; {diag_sampled} sampled, {diag_near} roads near a sampled trunk", trees.len());
    {
        let mut seen: std::collections::HashMap<String, (usize, bool, [f32; 3], [f32; 3])> = std::collections::HashMap::new();
        let d = ed.doc.as_ref().unwrap();
        for (k, t) in d.tiles.iter() {
            for ob in &t.tile.objects {
                let f = ob.file.clone();
                let low = f.to_lowercase();
                if !(low.contains("tree") || low.contains("shrub") || low.contains("bush") || low.contains("plant")) {
                    continue;
                }
                if seen.contains_key(&f) || seen.len() > 12 {
                    continue;
                }
                let Some(m) = assets.object_wait(&f, 3000) else { continue };
                let tris: usize = m.parts.iter().map(|p| p.mesh.indices.len() / 3).sum();
                seen.insert(f.clone(), (tris, m.tree.is_some(), m.lo.to_array(), m.hi.to_array()));
                let _ = k;
            }
        }
        for (f, (tris, tree, lo, hi)) in seen {
            eprintln!("TREE-AS {f}: {tris} triangles, [tree] {tree}, lo {lo:?} hi {hi:?}");
        }
    }
    eprintln!("UNDER TREES {map}: of {u_seen} roads running under a crown, {u_road} selectable through it, {u_tree} taken by the tree, {u_other} another thing, {u_none} nothing");
}

/// DIAGNOSIS (temporary): sweeping a whole map from several angles.
///
/// "All of it is selectable" is only true of a view: a marking seen edge-on is a line, a
/// wall seen from straight above is its own plane. So every object and every road is aimed
/// at from six camera angles (high, eye level, low, from both sides), and what is reported is
/// per angle, together with the things that answer nothing from any of them.
#[test]
#[ignore = "sweeps a whole map: run by hand with OPENMAPPER_SWEEP_MAP"]
fn diag_map_sweep() {
    let _map = crate::doc::one_map();
    let map = std::env::var("OPENMAPPER_SWEEP_MAP").unwrap_or_else(|_| "London".into());
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2: skipped");
        return;
    };
    let cfg = omsi.join("maps").join(&map).join("global.cfg");
    if !cfg.is_file() {
        eprintln!("no {map}: skipped");
        return;
    }
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);

    // (elevation above the ground, azimuth: where the camera stands relative to the aim)
    let angles: [(f64, f64, &str); 6] = [
        (85.0, 0.0, "from above"),
        (55.0, 30.0, "high"),
        (35.0, 90.0, "eye level, from +y"),
        (35.0, 200.0, "eye level, from -x/-y"),
        (18.0, 45.0, "low, from +x/+y"),
        (18.0, 300.0, "low, from -x/+y"),
    ];
    let off_of = |el: f64, az: f64| {
        let (e, a) = (el.to_radians(), az.to_radians());
        DVec3::new(e.cos() * a.cos(), e.cos() * a.sin(), e.sin())
    };

    // ---------------- objects
    let objs: Vec<(TileKey, i64)> = {
        let d = ed.doc.as_ref().unwrap();
        let mut v: Vec<(TileKey, i64)> = d.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().map(move |o| (*k, o.id))).collect();
        v.sort();
        v
    };
    let mut o_angle = vec![(0usize, 0usize); angles.len()];
    let (mut o_total, mut o_any) = (0usize, 0usize);
    let mut o_dead: Vec<String> = Vec::new();
    for (k, id) in objs.iter().step_by(52) {
        let ob = match ed.doc.as_ref().unwrap().object(*k, *id) {
            Some(o) => o.clone(),
            None => continue,
        };
        let Some(model) = assets.object_wait(&ob.file, 3000) else { continue };
        let world = ed.doc.as_ref().unwrap().object_world(*k, &ob, model.abs_height);
        let mat = crate::render::object_matrix(world - world, ob.rot);
        let mid = world + mat.transform_point3(model.centre()).as_dvec3();
        let Some(face) = model
            .parts
            .iter()
            .flat_map(|p| {
                let pos = &p.mesh.positions;
                p.mesh
                    .indices
                    .chunks_exact(3)
                    .filter(|t| t.iter().all(|i| (*i as usize) < pos.len()))
                    .map(|t| (pos[t[0] as usize] + pos[t[1] as usize] + pos[t[2] as usize]) / 3.0)
                    .collect::<Vec<_>>()
            })
            .map(|f| world + mat.transform_point3(f).as_dvec3())
            .max_by(|a, b| (*a - mid).length_squared().total_cmp(&(*b - mid).length_squared()))
        else {
            continue;
        };
        o_total += 1;
        let g = ed.doc.as_ref().unwrap().ground(face.truncate());
        let mut any = false;
        for (ai, (el, az, _)) in angles.iter().enumerate() {
            let from = face + off_of(*el, *az) * 2.5;
            let dir = (face - from).normalize();
            let aim = dir.as_vec3();
            let named = ray_model(glam::Vec3::ZERO, aim, &crate::render::object_matrix(world - from, ob.rot), &model);
            let got = ed.pick(&mut assets, from, dir, Some(DVec3::new(face.x, face.y, g)));
            let mut near = |sel: Sel| -> Option<f64> {
                let d = ed.doc.as_ref().unwrap();
                match sel {
                    Sel::Object(gk, gid) => {
                        let o = d.object(gk, gid)?;
                        let m = assets.object(&o.file)?;
                        let w = d.object_world(gk, o, m.abs_height);
                        ray_model(glam::Vec3::ZERO, aim, &crate::render::object_matrix(w - from, o.rot), &m)
                    }
                    Sel::Attached(gk, gid) => {
                        let a = d.tiles.get(&gk)?.tile.spline_attachments.iter().find(|a| a.id == gid)?;
                        let m = assets.object(&a.file)?;
                        let ro = crate::selection::attachment_copies(d, gk, gid).into_iter().min_by_key(|r| r.index)?;
                        ray_model(glam::Vec3::ZERO, aim, &ro.pose.matrix_from(from), &m)
                    }
                    _ => None,
                }
            };
            let good = match got {
                Some(Sel::Object(gk, gid)) if gk == *k && gid == *id => true,
                Some(other) => match (near(other), named) {
                    (Some(a), Some(b)) => a <= b + 0.05,
                    _ => false,
                },
                None => false,
            };
            o_angle[ai].0 += 1;
            if good {
                o_angle[ai].1 += 1;
                any = true;
            }
        }
        if any {
            o_any += 1;
        } else if o_dead.len() < 12 {
            o_dead.push(format!("{} {:?}#{}", ob.file, k, id));
        }
    }
    for a in &o_dead {
        eprintln!("OBJ-DEAD {a} (nothing from any angle)");
    }
    for (i, (seen, ok)) in o_angle.iter().enumerate() {
        eprintln!("OBJECTS {map} [{} {} deg]: {ok} of {seen} picked as themselves", angles[i].2, angles[i].0 as usize);
    }
    eprintln!("OBJECTS {map}: {o_any} of {o_total} selectable from at least one angle, {} never", o_total - o_any);

    // ---------------- roads, with the objects put away
    ed.hide = [true, true, false];
    let spl: Vec<(TileKey, i64, f64, String)> = {
        let d = ed.doc.as_ref().unwrap();
        let mut v: Vec<(TileKey, i64, f64, String)> = d.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| (*k, s.id, s.length, s.file.clone()))).collect();
        v.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        v
    };
    let mut s_angle = vec![(0usize, 0usize); angles.len()];
    // (from above: a road over it, a road under it, an object, nothing)
    let mut s_over = (0usize, 0usize, 0usize, 0usize);
    let (mut s_total, mut s_any, mut s_buried) = (0usize, 0usize, 0usize);
    let mut s_dead: Vec<String> = Vec::new();
    let mut thin = (0usize, 0usize);
    for (k, id, len, file) in spl.iter().step_by(54) {
        if *len < 1.0 {
            continue;
        }
        let Some(s) = ed.doc.as_ref().unwrap().spline(*k, *id).cloned() else { continue };
        let Some(m) = assets.spline(file) else { continue };
        if m.is_ai_path() {
            continue;
        }
        let c = omsi_geometry::SplineCurve::from_map(&s, tile_origin(*k));
        let p = c.point_at(len * 0.5);
        s_total += 1;
        let is_thin = m.half_width < 0.5;
        if is_thin {
            thin.0 += 1;
        }
        // (a road whose surface is under the ground where it stands cannot be clicked, and
        // rightly so: a wall buried in a hillside)
        let g = ed.doc.as_ref().unwrap().ground(p.truncate());
        if g > p.z + 2.0 {
            s_buried += 1;
        }
        let walk = |c: &omsi_geometry::SplineCurve, len: f64, from: DVec3, dir: DVec3| -> Option<f64> {
            let n = (len / 1.0).ceil().max(2.0) as usize;
            let mut best: Option<f64> = None;
            let mut prev = c.point_at(0.0);
            for i in 1..=n {
                let next = c.point_at(len * i as f64 / n as f64);
                if let Some((_, cross)) = ray_near_piece(from, dir, prev, next) {
                    if cross > 0.0 && best.map(|b| cross < b).unwrap_or(true) {
                        best = Some(cross);
                    }
                }
                prev = next;
            }
            best
        };
        let mut any = false;
        // (a user clicks somewhere along the road, not only at its middle: a fence sharing
        // its place with a hedge for part of its length is still clickable elsewhere)
        for frac in [0.5f64, 0.25, 0.75] {
            let p = c.point_at(len * frac);
            for (ai, (el, az, _)) in angles.iter().enumerate() {
                let from = p + off_of(*el, *az) * 4.0;
                let dir = (p - from).normalize();
                // (the ground as the app finds it: marching the height map along the ray,
                // which is what a hover does - a point put under the aim would hide the
                // ground's own part in the answer)
                let gh = ed.ground_hit(from, dir);
                let got = ed.pick(&mut assets, from, dir, gh);
                let good = match got {
                    Some(Sel::Spline(sk, sid)) if sk == *k && sid == *id => true,
                    // (another road at the same place - the second line of a double line,
                    // the joint between two pieces - is as good)
                    Some(Sel::Spline(sk, sid)) => match (ed.doc.as_ref().unwrap().spline(sk, sid).cloned(), walk(&c, *len, from, dir)) {
                        (Some(o), Some(b)) => walk(&omsi_geometry::SplineCurve::from_map(&o, tile_origin(sk)), o.length, from, dir).map(|a| a <= b + 0.05).unwrap_or(false),
                        _ => false,
                    },
                    _ => false,
                };
                // (from straight above, a road under a bridge or a roof is not what is
                // seen: what answers is the surface in front of it)
                if frac == 0.5 && ai == 0 && !good {
                    match got {
                        Some(Sel::Spline(sk, sid)) => {
                            let z = ed.doc.as_ref().unwrap().spline(sk, sid).map(|o| omsi_geometry::SplineCurve::from_map(o, tile_origin(sk)).point_at(o.length * 0.5).z).unwrap_or(p.z);
                            if z > p.z + 0.3 {
                                s_over.0 += 1;
                            } else {
                                s_over.1 += 1;
                            }
                        }
                        Some(_) => s_over.2 += 1,
                        None => s_over.3 += 1,
                    }
                }
                // (the table is of the middle of the road: the places a person aims at first)
                if frac == 0.5 {
                    s_angle[ai].0 += 1;
                    if good {
                        s_angle[ai].1 += 1;
                    }
                }
                if good {
                    any = true;
                }
            }
        }
        if any {
            s_any += 1;
            if is_thin {
                thin.1 += 1;
            }
        } else if s_dead.len() < 12 {
            // (what it does answer, from the high angle)
            let from = p + off_of(55.0, 30.0) * 4.0;
            let dir = (p - from).normalize();
            let what = match ed.pick(&mut assets, from, dir, Some(DVec3::new(p.x, p.y, g))) {
                Some(Sel::Spline(sk, sid)) => {
                    let f = ed.doc.as_ref().unwrap().spline(sk, sid).map(|s| (s.file.clone(), s.pos)).unwrap_or_default();
                    let hw = assets.spline(&f.0).map(|m| m.half_width).unwrap_or(-1.0);
                    format!("road {} at {:?} half width {hw}", f.0, f.1)
                }
                Some(Sel::Object(gk, gid)) => format!("object {:?}", ed.doc.as_ref().unwrap().object(gk, gid).map(|o| o.file.clone())),
                Some(Sel::Attached(..)) => "a record".into(),
                None => "nothing".into(),
            };
            let gd = ed.ground_hit(from, dir).map(|q| (q - from).length()).unwrap_or(f64::MAX);
            let cross = {
                let n = (len / 1.0).ceil().max(2.0) as usize;
                let mut best = f64::MAX;
                let mut prev = c.point_at(0.0);
                for i in 1..=n {
                    let next = c.point_at(len * i as f64 / n as f64);
                    if let Some((lat, x)) = ray_near_piece(from, dir, prev, next) {
                        if lat <= 1.5 && x > 0.0 && x < best {
                            best = x;
                        }
                    }
                    prev = next;
                }
                best
            };
            s_dead.push(format!("{file} {k:?}#{id} at {p:?} len {len:.1} hw {} (height {:.2}, ground under it {g:.2}, ray {:.2} to it, ground hit at {gd:.2}) -> {what}", m.half_width, p.z, cross));
        }
    }
    for a in &s_dead {
        eprintln!("ROAD-DEAD {a} (nothing from any angle)");
    }
    for (i, (seen, ok)) in s_angle.iter().enumerate() {
        eprintln!("ROADS {map} [{} {} deg]: {ok} of {seen} picked as themselves", angles[i].2, angles[i].0 as usize);
    }
    eprintln!("ROADS {map}: {s_any} of {s_total} selectable from at least one angle, {} never ({s_buried} of all are under the ground where they stand)", s_total - s_any);
    eprintln!("THIN ROADS {map}: {} of {} selectable", thin.1, thin.0);


    // (a wall is drawn upward from its line: a person clicks the middle of the face they
    // see, two metres up, not the line at its foot)
    let (mut tall, mut tall_ok) = (0usize, 0usize);
    let mut tall_bad: Vec<String> = Vec::new();
    for (k, id, len, file) in spl.iter().step_by(54) {
        if *len < 1.0 {
            continue;
        }
        let Some(m) = assets.spline(file) else { continue };
        if m.is_ai_path() || m.top() < 0.5 {
            continue;
        }
        let Some(s) = ed.doc.as_ref().unwrap().spline(*k, *id).cloned() else { continue };
        let c = omsi_geometry::SplineCurve::from_map(&s, tile_origin(*k));
        tall += 1;
        let mut any = false;
        for frac in [0.5f64, 0.2, 0.8] {
            let p = c.point_at(len * frac);
            for (el, az) in [(35.0, 90.0), (35.0, 200.0), (18.0, 45.0), (18.0, 300.0), (55.0, 30.0), (-15.0, 90.0), (-15.0, 200.0), (-25.0, 45.0)] {
                // (the middle of the face: half its height up)
                let aim_at = p + DVec3::new(0.0, 0.0, m.top() as f64 * 0.5);
                let from = aim_at + off_of(el, az) * 4.0;
                let dir = (aim_at - from).normalize();
                let g = ed.doc.as_ref().unwrap().ground(p.truncate());
                let good = matches!(ed.pick(&mut assets, from, dir, Some(DVec3::new(p.x, p.y, g))), Some(Sel::Spline(sk, sid)) if sk == *k && sid == *id);
                if good {
                    any = true;
                }
            }
        }
        if any {
            tall_ok += 1;
        } else if tall_bad.len() < 10 {
            tall_bad.push(format!("{file} top {}", m.top()));
        }
    }
    for b in &tall_bad {
        eprintln!("TALL-DEAD {b} (the face itself, from any angle)");
    }
    eprintln!("TALL ROADS {map} (drawn 0.5 m up or more): {tall_ok} of {tall} selectable by their face");
    eprintln!("ROADS {map} from above, the {} not answered by themselves: {} under a road overhead, {} another road lower down, {} an object, {} nothing", s_over.0 + s_over.1 + s_over.2 + s_over.3, s_over.0, s_over.1, s_over.2, s_over.3);
}

/// A record's copies are picked as the record itself, never as the road they stand on.
///
/// Aimed at the middle of a copy of every fortieth record of a real map (12,000 rows of
/// lamps, signs, trees and parking bays), with the models loaded as the view loads them:
/// what came back was the road the record hangs on, for 27 of 52 copies before the road was
/// met at its own surface, and for none of them after.
#[test]
fn every_copy_of_a_record_on_a_real_map_is_picked_as_that_record() {
    let _map = crate::doc::one_map();
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2 installation: skipped");
        return;
    };
    // (the map the plan measured is kept beside the sources, in `world`, when the
    // installation has none of that name)
    let mut cfg = omsi.join("maps").join("NT_merged_v2").join("global.cfg");
    if !cfg.is_file() {
        cfg = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("world").join("NT_merged_v2").join("global.cfg");
    }
    if !cfg.is_file() {
        eprintln!("no NT_merged_v2: skipped");
        return;
    }
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    ed.show_lanes = true;
    // (a sample spread over the map: every fortieth record that places copies, and the road
    // each of them hangs on)
    let sample: Vec<(TileKey, i64, String, i64)> = {
        let doc = ed.doc.as_ref().unwrap();
        let mut v: Vec<(TileKey, i64, String, i64)> = doc
            .tiles
            .iter()
            .flat_map(|(k, t)| {
                let splines = &t.tile.splines;
                t.tile.spline_attachments.iter().filter_map(move |a| {
                    // (the record, its file, and its own road's IDCode)
                    let road = splines.get(a.spline_index.max(0) as usize)?.id;
                    Some((*k, a.id, a.file.clone(), road))
                })
            })
            .filter(|(k, id, _, _)| !crate::selection::attachment_copies(doc, *k, *id).is_empty())
            .collect();
        v.sort();
        v.into_iter().step_by(40).collect()
    };
    let (mut copies, mut own_road, mut nothing) = (0, 0, 0);
    let mut elsewhere = 0;
    let mut report: Vec<String> = Vec::new();
    for (k, id, file, road) in &sample {
        // (the view loads what it draws; the pick can only know a model it has)
        if assets.object_wait(file, 2000).is_none() {
            continue;
        }
        let spots = {
            let doc = ed.doc.as_ref().unwrap();
            crate::selection::attachment_copies(doc, *k, *id)
        };
        for ro in spots.iter().take(2) {
            let p = ro.pose.pos;
            let g = ed.doc.as_ref().unwrap().ground(p.truncate());
            copies += 1;
            // (where a person would click: the middle of a face the object draws, from 25 m
            // up and 25 m to the side - not its foot on the road, and not the middle of the
            // box it was measured with, which for a lamp post or an L-shaped shed is air)
            // (built from the record's own place, as the pick builds it: a world coordinate
            // is 11,000 km out and f32 there is a metre coarse)
            let centre = {
                let model = assets.object(file).unwrap();
                let c = model.centre();
                let face = model
                    .parts
                    .iter()
                    .flat_map(|p| {
                        let pos = &p.mesh.positions;
                        p.mesh.indices.chunks_exact(3).filter(|t| t.iter().all(|i| (*i as usize) < pos.len())).map(|t| (pos[t[0] as usize] + pos[t[1] as usize] + pos[t[2] as usize]) / 3.0)
                    })
                    .min_by(|a, b| (*a - c).length_squared().total_cmp(&(*b - c).length_squared()));
                let aim = face.unwrap_or(c);
                ro.pose.pos + ro.pose.matrix_from(ro.pose.pos).transform_point3(aim).as_dvec3()
            };
            let from = centre + DVec3::new(25.0, -25.0, 25.0);
            let got = ed.pick(&mut assets, from, (centre - from).normalize(), Some(DVec3::new(p.x, p.y, g as f64)));
            match got {
                // (the record's own road: exactly what a click on the record must never give)
                Some(Sel::Spline(sk, sid)) if sk == *k && sid == *road => {
                    own_road += 1;
                    if report.len() < 6 {
                        report.push(format!("{file} {k:?}#{id} on road {road}: its own road was picked"));
                    }
                }
                None => {
                    nothing += 1;
                    if report.len() < 6 {
                        report.push(format!("{file} {k:?}#{id}: nothing was picked"));
                    }
                }
                // (a bus stop beside a road, a lamp under a tree of the same place: another
                // map's content, merged into this one - what stands in front is in front)
                Some(other) if other != Sel::Attached(*k, *id) => elsewhere += 1,
                _ => {}
            }
        }
    }
    for r in &report {
        eprintln!("{r}");
    }
    eprintln!("{copies} copies: {own_road} gave the road they stand on, {nothing} nothing, {elsewhere} something in front");
    assert!(copies > 30, "the sample has copies to aim at: {copies}");
    assert_eq!((own_road, nothing), (0, 0), "a copy of a record is never the road it stands on, nor nothing");
}

/// The box a model is measured with answers for a ray that lies in its drawn faces.
#[test]
fn a_ray_meets_the_box_of_an_object_it_aims_at() {
    let lo = glam::Vec3::new(-0.07, -0.07, 0.0);
    let hi = glam::Vec3::new(0.07, 0.07, 3.5);
    for rot in [0.0f32, 90.0, 137.0] {
        let m = glam::Mat4::from_translation(glam::Vec3::new(30.0, -40.0, 3.0)) * glam::Mat4::from_rotation_z(rot.to_radians());
        let centre = m.transform_point3((lo + hi) * 0.5);
        let from = centre + glam::Vec3::new(25.0, -25.0, 25.0);
        let dir = (centre - from).normalize();
        let t = ray_object_box(glam::Vec3::ZERO, dir, &(glam::Mat4::from_translation(-from) * m), lo, hi);
        assert!(t.is_some(), "rot {rot}");
        // (the middle of the mast is where the ray was aimed, so it is at `from`'s distance)
        assert!((t.unwrap() - (centre - from).length()).abs() < 1.0, "rot {rot}: {t:?}");
    }
}

/// An object put onto a road becomes a `[splineAttachement]` record that keeps its IDCode,
/// and taken off again it is the object it was, where it stood (to the millimetre).
#[test]
fn an_object_put_on_a_road_and_taken_off_is_where_it_was() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 200.0, 0, 0);
    add_object(&mut doc, (0, 0), 2, 102.0, 120.0);
    let mut ed = Editor::default();
    ed.open(doc);
    let lib = crate::library::Library::default();
    ed.attach_object_onto(&lib, (0, 0), 2, None).unwrap();
    {
        let d = ed.doc.as_ref().unwrap();
        assert!(d.object((0, 0), 2).is_none(), "it is no longer a free object");
        let a = d.attachment((0, 0), 2).expect("it is a record now");
        assert_eq!(a.id, 2, "its IDCode stays");
        assert!((a.offset[0] - 2.0).abs() < 1e-6, "2 m right of the road: {:?}", a.offset);
        assert!((a.offset[2] - 20.0).abs() < 1e-3, "20 m along it: {:?}", a.offset);
        assert_eq!(a.interval, 0.0, "one object");
    }
    assert_eq!(ed.selected, Some(Sel::Attached((0, 0), 2)));
    ed.detach_attachment((0, 0), 2).unwrap();
    let d = ed.doc.as_ref().unwrap();
    assert!(d.attachment((0, 0), 2).is_none());
    let o = d.object((0, 0), 2).expect("a free object again");
    // (within a millimetre of where it stood)
    assert!((o.pos[0] - 102.0).abs() < 1e-3 && (o.pos[1] - 120.0).abs() < 1e-3, "{:?}", o.pos);
    assert!(o.rot[0].abs() < 1e-6, "{:?}", o.rot);
    assert_eq!(ed.selected, Some(Sel::Object((0, 0), 2)));
}

/// Undoing "put on a road" brings back the start point the object was: taking the free
/// object away took it, with the global settings not kept for the undo.
#[test]
fn undoing_put_on_a_road_brings_its_start_point_back() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 200.0, 0, 0);
    add_object(&mut doc, (0, 0), 2, 102.0, 120.0);
    doc.global.entry_points.push(omsi_map::EntryPoint { object_id: 2, name: "Depot".into(), ..Default::default() });
    let mut ed = Editor::default();
    ed.open(doc);
    let lib = crate::library::Library::default();
    ed.attach_object_onto(&lib, (0, 0), 2, None).unwrap();
    ed.undo();
    let d = ed.doc.as_ref().unwrap();
    assert!(d.object((0, 0), 2).is_some());
    assert!(d.global.entry_points.iter().any(|e| e.object_id == 2), "the start point is back");
}

/// The button waits for a click, and the object goes on that spline even when another is nearer.
#[test]
fn an_object_stands_on_the_spline_that_was_clicked() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 200.0, 0, 0);
    add_spline(&mut doc, (0, 0), 3, 140.0, 100.0, 0.0, 200.0, 0, 0);
    add_object(&mut doc, (0, 0), 2, 102.0, 120.0);
    let mut ed = Editor::default();
    ed.open(doc);
    let lib = crate::library::Library::default();
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    ed.sample = Some(Sample::Attach);
    ed.attach_to = vec![((0, 0), 2)];
    ed.hover_ray(&mut assets, &lib, DVec3::new(140.0, 130.0, 30.0), -DVec3::Z);
    ed.left_press(&mut assets, &lib, false);
    let d = ed.doc.as_ref().unwrap();
    let a = d.attachment((0, 0), 2).expect("on the clicked spline");
    let idx = d.tiles[&(0, 0)].tile.splines.iter().position(|s| s.id == 3).unwrap();
    assert_eq!(a.spline_index, idx as i32);
    assert!(a.offset[0] < -30.0, "it is the far spline, not the one 2 m away: {:?}", a.offset);
    assert!(ed.sample.is_none());
}

/// Several selected objects go onto the spline that was chosen, each where it already stood, in one step.
#[test]
fn several_objects_stand_on_the_spline_that_was_clicked() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 200.0, 0, 0);
    add_spline(&mut doc, (0, 0), 3, 140.0, 100.0, 0.0, 200.0, 0, 0);
    add_object(&mut doc, (0, 0), 2, 102.0, 120.0);
    add_object(&mut doc, (0, 0), 4, 108.0, 150.0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_selection(vec![Sel::Object((0, 0), 2), Sel::Object((0, 0), 4)]);
    let free = ed.free_selected();
    assert_eq!(free, vec![((0, 0), 2), ((0, 0), 4)]);
    let lib = crate::library::Library::default();
    ed.attach_objects_onto(&lib, &free, Some(((0, 0), 3))).unwrap();
    {
        let d = ed.doc.as_ref().unwrap();
        let far = d.tiles[&(0, 0)].tile.splines.iter().position(|s| s.id == 3).unwrap() as i32;
        for id in [2, 4] {
            assert!(d.object((0, 0), id).is_none(), "{id} is no longer free");
            let a = d.attachment((0, 0), id).expect("on the clicked spline");
            assert_eq!(a.spline_index, far);
            assert_eq!(a.id, id);
        }
        let a2 = d.attachment((0, 0), 2).unwrap();
        let a4 = d.attachment((0, 0), 4).unwrap();
        assert!(a2.offset[0] < -30.0 && a4.offset[0] < -30.0, "both on the far spline: {:?} {:?}", a2.offset, a4.offset);
        assert!((a2.offset[2] - 20.0).abs() < 1e-3, "the first stays 20 m along: {:?}", a2.offset);
        assert!((a4.offset[2] - 50.0).abs() < 1e-3, "the second stays 50 m along: {:?}", a4.offset);
    }
    assert!(ed.is_selected(Sel::Attached((0, 0), 2)) && ed.is_selected(Sel::Attached((0, 0), 4)));
    ed.undo();
    let d = ed.doc.as_ref().unwrap();
    assert!(d.object((0, 0), 2).is_some() && d.object((0, 0), 4).is_some());
    assert!(d.attachment((0, 0), 2).is_none() && d.attachment((0, 0), 4).is_none());
}

/// The dropper reads the spline under the cursor into the road list, and a miss keeps waiting.
#[test]
fn the_dropper_reads_the_spline_under_the_cursor() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 60.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    let lib = crate::library::Library::default();
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    ed.sample = Some(Sample::Spline);
    ed.hover_ray(&mut assets, &lib, DVec3::new(100.0, 130.0, 30.0), -DVec3::Z);
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.road_type.as_deref(), Some("Splines\\road.sli"));
    let (rel, browser) = ed.reveal.clone().unwrap();
    assert!(rel.eq_ignore_ascii_case("Splines\\road.sli") && !browser);
    assert!(ed.sample.is_none());
    ed.sample = Some(Sample::Object);
    ed.hover_ray(&mut assets, &lib, DVec3::new(10.0, 10.0, 30.0), -DVec3::Z);
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.sample, Some(Sample::Object));
    assert!(ed.object_type.is_none());
}

/// Clicking round a polygon: a click on the first corner (or Enter) hands the corners on, Esc takes one back.
#[test]
fn a_polygon_is_clicked_out_and_closed_on_its_first_corner() {
    let mut ed = Editor::default();
    ed.open(flat_map(1));
    ed.set_tool(Tool::Objects);
    let lib = crate::library::Library::default();
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    ed.poly_draw = true;
    let mut click = |ed: &mut Editor, x: f64, y: f64| {
        ed.hover_ray(&mut assets, &lib, DVec3::new(x, y, 50.0), -DVec3::Z);
        ed.left_press(&mut assets, &lib, false);
    };
    click(&mut ed, 100.0, 100.0);
    click(&mut ed, 160.0, 100.0);
    click(&mut ed, 160.0, 160.0);
    assert_eq!(ed.poly_pts.len(), 3);
    assert!(ed.poly_request.is_none());
    ed.right_click();
    assert_eq!(ed.poly_pts.len(), 2, "Esc takes the last corner back");
    click(&mut ed, 160.0, 160.0);
    click(&mut ed, 100.0, 100.0);
    let pts = ed.poly_request.take().expect("the first corner closes it");
    assert_eq!(pts.len(), 3);
    assert!(ed.poly_draw && ed.poly_pts.is_empty(), "it stays on for the next polygon");
    ed.right_click();
    assert!(!ed.poly_draw, "Esc with no corners ends it");
    // (two corners are too few for Enter)
    ed.poly_draw = true;
    click(&mut ed, 10.0, 10.0);
    click(&mut ed, 50.0, 10.0);
    ed.confirm_road(&mut assets, &lib);
    assert!(ed.poly_request.is_none() && ed.poly_draw);
}

#[test]
fn the_surface_mark_is_smaller_and_only_in_the_roads_tool() {
    assert!(surface_ring(Tool::Select).is_none());
    assert!(surface_ring(Tool::Objects).is_none());
    assert!(surface_ring(Tool::Terrain).is_none());
    let (c, ka, kb) = surface_ring(Tool::Roads).unwrap();
    assert!((c[3] - 0.45).abs() < 1e-6);
    assert!((ka - 0.625).abs() < 1e-6 && (kb - 0.3).abs() < 1e-6);
}

#[test]
fn a_ramp_makes_one_even_slope_as_wide_as_the_brush() {
    let mut ed = Editor::default();
    ed.open(flat_map(1));
    ed.brush_radius = 20.0;
    let grade = ed.ramp(DVec3::new(50.0, 150.0, 0.0), DVec3::new(250.0, 150.0, 20.0));
    assert!((grade - 10.0).abs() < 1e-9);
    let d = ed.doc.as_ref().unwrap();
    assert!((d.ground(DVec2::new(150.0, 150.0)) - 10.0).abs() < 0.3);
    assert!((d.ground(DVec2::new(200.0, 155.0)) - 15.0).abs() < 0.3);
    // past its edge and its ends the ground is as it was
    assert!(d.ground(DVec2::new(150.0, 180.0)).abs() < 1e-6);
    assert!(d.ground(DVec2::new(10.0, 150.0)).abs() < 1e-6);
    ed.undo();
    assert!(ed.doc.as_ref().unwrap().ground(DVec2::new(150.0, 150.0)).abs() < 1e-6);
}

#[test]
fn a_layer_painted_finer_keeps_its_paint_and_undoes() {
    let mut doc = flat_map(2);
    let g = |p: f32| omsi_map::GroundTex { texture: "x.bmp".into(), detail_texture: String::new(), params: [p, 16.0, 4.0] };
    doc.global.ground_textures = vec![g(0.0), g(8.0)];
    doc.sync_mask_slots();
    let mut m = vec![0u8; 256 * 256];
    m[..256 * 128].iter_mut().for_each(|a| *a = 255);
    doc.tiles.get_mut(&(0, 0)).unwrap().masks[1] = Some(m.clone());
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_paint_detail(1, 10.0);
    let d = ed.doc.as_ref().unwrap();
    let big = d.tiles[&(0, 0)].masks[1].as_ref().unwrap();
    assert_eq!(big.len(), 1024 * 1024);
    assert_eq!((big[0], big[1024 * 1023]), (255, 0));
    assert!(d.tiles[&(1, 0)].masks[1].is_none());
    ed.undo();
    let d = ed.doc.as_ref().unwrap();
    assert_eq!(d.global.ground_textures[1].params[0], 8.0);
    assert_eq!(d.tiles[&(0, 0)].masks[1].as_ref(), Some(&m));
}

#[test]
fn a_signal_head_put_by_a_crossing_takes_its_light_from_it() {
    let Some(root) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else { return };
    let roots = crate::install::Roots { omsi: root, content: std::env::temp_dir().join(format!("om-head-{}", std::process::id())) };
    let mut lib = Library::default();
    lib.start_scan(&roots);
    while lib.scanning {
        lib.poll();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects[0].file = "Sceneryobjects\\Kreuz_MC\\Kreuz_See_Elsflether.sco".into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.object_type = Some("Sceneryobjects\\Verkehrszeichen_MC\\Ampel_Kfz_1.sco".into());
    ed.ghost_pos = Some((DVec3::new(112.0, 100.0, 0.0), 0.0));
    let _ = ed.place_object(&lib, false);
    let d = ed.doc.as_ref().unwrap();
    let head = d.tiles[&(0, 0)].tile.objects.iter().find(|o| o.file.contains("Ampel")).unwrap();
    assert_eq!((head.var_parent, head.extra.clone()), (Some(1), vec!["0".to_string()]));
    // (far from any crossing: linked to nothing)
    ed.ghost_pos = Some((DVec3::new(250.0, 250.0, 0.0), 0.0));
    let _ = ed.place_object(&lib, false);
    assert!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("Ampel")).any(|o| o.var_parent.is_none()));
}

/// A signal head laid along a road is still a signal head: it can take its light from a
/// crossing, and the crossing lists it among what takes a state from it.
#[test]
fn a_signal_head_on_a_road_takes_its_light_from_a_crossing() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 7, 100.0, 100.0, 0.0, 40.0, 0, 0);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
        file: "Sceneryobjects\\Verkehrszeichen_MC\\Ampel_Kfz_1.sco".into(),
        id: 2,
        spline_index: 0,
        ..Default::default()
    });
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_var_parent((0, 0), 2, Some(1));
    ed.set_light_index((0, 0), 2, 2);
    let (_, children) = ed.links_of(1, None);
    assert!(children.contains(&((0, 0), 2)), "{children:?}");
    {
        let d = ed.doc.as_ref().unwrap();
        let a = d.attachment((0, 0), 2).unwrap();
        assert_eq!(a.var_parent, Some(1));
        assert_eq!(a.strings, vec!["2".to_string()]);
        assert_eq!(crate::selection::var_parent_of(d, 2), Some(1));
        assert_eq!(crate::selection::file_by_id(d, 2).as_deref(), Some("Sceneryobjects\\Verkehrszeichen_MC\\Ampel_Kfz_1.sco"));
    }
    ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.spline_attachments.push(omsi_map::SplineAttachment {
        file: "Sceneryobjects\\Verkehrszeichen_MC\\Ampel_Kfz_1.sco".into(),
        id: 3,
        spline_index: 0,
        var_parent: Some(1),
        strings: vec!["0".into()],
        ..Default::default()
    });
    ed.set_light_indexes(&[((0, 0), 2), ((0, 0), 3)], 5);
    let d = ed.doc.as_ref().unwrap();
    assert_eq!(d.attachment((0, 0), 2).unwrap().strings, vec!["5".to_string()]);
    assert_eq!(d.attachment((0, 0), 3).unwrap().strings, vec!["5".to_string()]);
}

/// Several objects take their state from one object at once, in one step; a link that
/// would close a ring, and the parent itself, are left out; unlinking them is one step too.
#[test]
fn a_whole_selection_takes_its_state_from_one_object() {
    let mut doc = flat_map(1);
    for (id, x) in [(1, 100.0), (2, 110.0), (3, 120.0), (4, 130.0)] {
        add_object(&mut doc, (0, 0), id, x, 100.0);
    }
    let mut ed = Editor::default();
    ed.open(doc);
    let sels = [((0, 0), 2), ((0, 0), 3), ((0, 0), 4)];
    ed.set_selection(sels.iter().map(|(k, id)| Sel::Object(*k, *id)).collect());
    ed.link_many_to(&sels, 1);
    {
        let d = ed.doc.as_ref().unwrap();
        for (_, id) in sels {
            assert_eq!(crate::selection::var_parent_of(d, id), Some(1), "object {id}");
        }
        assert_eq!(crate::selection::var_parent_of(d, 1), None, "the parent takes its state from nothing");
    }
    // (the whole lot is one step)
    ed.undo();
    {
        let d = ed.doc.as_ref().unwrap();
        for (_, id) in sels {
            assert_eq!(crate::selection::var_parent_of(d, id), None, "object {id} undone");
        }
    }
    // (the parent among the picked ones is not linked to itself)
    ed.link_many_to(&[((0, 0), 1), ((0, 0), 2)], 1);
    {
        let d = ed.doc.as_ref().unwrap();
        assert_eq!(crate::selection::var_parent_of(d, 1), None);
        assert_eq!(crate::selection::var_parent_of(d, 2), Some(1));
    }
    // (3 takes its state from 1: 1 taking it from 3 would close a ring, and is left out)
    ed.link_many_to(&[((0, 0), 3)], 1);
    ed.link_many_to(&[((0, 0), 1)], 3);
    {
        let d = ed.doc.as_ref().unwrap();
        assert_eq!(crate::selection::var_parent_of(d, 3), Some(1));
        assert_eq!(crate::selection::var_parent_of(d, 1), None, "no ring");
    }
    // (and forgetting it, for several at once)
    ed.unlink_many(&[((0, 0), 2), ((0, 0), 3)]);
    {
        let d = ed.doc.as_ref().unwrap();
        assert_eq!(crate::selection::var_parent_of(d, 2), None);
        assert_eq!(crate::selection::var_parent_of(d, 3), None);
    }
    ed.undo();
    assert_eq!(ed.doc.as_ref().and_then(|d| crate::selection::var_parent_of(d, 3)), Some(1), "one step back");
}

#[test]
fn omsis_n_puts_the_chosen_object_at_the_cursor_and_takes_it() {
    let lib = Library::default();
    let mut ed = Editor::default();
    ed.open(flat_map(1));
    ed.object_type = Some("Sceneryobjects\\Test\\Test.sco".into());
    ed.cursor = Some(DVec3::new(120.0, 130.0, 0.0));
    ed.new_object(&lib);
    let d = ed.doc.as_ref().unwrap();
    let o = d.tiles[&(0, 0)].tile.objects.iter().find(|o| o.file.ends_with("Test.sco")).expect("put down");
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (120.0, 130.0));
    let (id, n) = (o.id, d.tiles[&(0, 0)].tile.objects.len());
    // (as in OMSI 2's editor: the new object is taken and can be moved at once)
    assert_eq!(ed.selected, Some(Sel::Object((0, 0), id)));
    assert_eq!(ed.xform, Xform::Move);
    // (nothing chosen in the catalogue: nothing put down)
    ed.object_type = None;
    ed.new_object(&lib);
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len(), n);
}

#[test]
fn nothing_is_joined_with_the_option_off_or_ctrl_held() {
    let mut ed = Editor::default();
    let mut assets = Assets::new(std::path::PathBuf::new(), std::path::PathBuf::new());
    // (a road type not read yet counts as a road)
    assert!(ed.joins(&mut assets));
    ed.ctrl_held = true;
    assert!(!ed.joins(&mut assets));
    ed.ctrl_held = false;
    ed.snap_roads = false;
    assert!(!ed.joins(&mut assets));
}

#[test]
fn a_group_is_selected_and_moved_as_one() {
    let dir = std::env::temp_dir().join(format!("om-groups-{}", std::process::id()));
    let mut doc = flat_map(1);
    doc.dir = dir.join("maps").join("G");
    for (id, x) in [(1, 100.0), (2, 110.0), (3, 200.0)] {
        add_object(&mut doc, (0, 0), id, x, 100.0);
    }
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::path::PathBuf::new(), std::path::PathBuf::new());
    let lib = Library::default();
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 2)]);
    ed.group_selection();
    assert_eq!(ed.groups().len(), 1);
    assert_eq!(crate::mapgroups::load(&ed.doc.as_ref().unwrap().dir), ed.groups(), "kept beside the map");
    // a click on one: both, and a drag moves both
    ed.select(None);
    ed.hover = Some(Sel::Object((0, 0), 2));
    ed.cursor = Some(DVec3::new(110.0, 100.0, 0.0));
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.selection().len(), 2);
    assert_eq!(ed.selected_group(), Some(0));
    ed.cursor = Some(DVec3::new(110.0, 120.0, 0.0));
    ed.tick(&mut assets, 0.0, true);
    ed.tick(&mut assets, 0.0, false);
    let d = ed.doc.as_ref().unwrap();
    assert!((d.object((0, 0), 1).unwrap().pos[1] - 120.0).abs() < 0.6 && (d.object((0, 0), 3).unwrap().pos[1] - 100.0).abs() < 1e-9);
    // Ctrl + click: one alone; a right click on one selects its group and asks for the menu
    ed.select(None);
    ed.ctrl_held = true;
    ed.left_press(&mut assets, &lib, false);
    ed.tick(&mut assets, 0.0, false);
    assert_eq!(ed.selection(), [Sel::Object((0, 0), 2)]);
    ed.ctrl_held = false;
    ed.select(None);
    assert!(ed.right_click());
    assert_eq!(ed.selection().len(), 2);
    ed.ungroup_selection();
    assert!(ed.groups().is_empty() && crate::mapgroups::load(&ed.doc.as_ref().unwrap().dir).is_empty());
    // (grouping and ungrouping are undone like any edit, the file following)
    ed.undo();
    assert_eq!(ed.groups().len(), 1);
    assert_eq!(crate::mapgroups::load(&ed.doc.as_ref().unwrap().dir).len(), 1);
    ed.redo();
    assert!(ed.groups().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_ruler_takes_two_clicks_wherever_they_land() {
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::path::PathBuf::new(), std::path::PathBuf::new());
    let lib = Library::default();
    ed.toggle_ruler();
    // (the first on an object: it is measured from, not selected)
    ed.hover = Some(Sel::Object((0, 0), 1));
    ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
    ed.left_press(&mut assets, &lib, false);
    ed.hover = None;
    ed.cursor = Some(DVec3::new(130.0, 140.0, 0.0));
    ed.left_press(&mut assets, &lib, false);
    let (a, b) = ed.ruler_line().unwrap();
    assert!(((b - a).truncate().length() - 50.0).abs() < 1e-9);
    assert_eq!(ed.selected, None);
    // the angle step is what R turns a selection by and what snapping comes to
    assert_eq!(snap_deg(37.0, 10.0), 40.0);
    assert_eq!(snap_deg(37.0, 45.0), 45.0);
}

#[test]
fn the_knife_cuts_a_road_wherever_it_is_clicked_until_turned_off() {
    let mut doc = flat_map(1);
    crate::selection::tests::add_spline(&mut doc, (0, 0), 1, 50.0, 100.0, 90.0, 100.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::path::PathBuf::new(), std::path::PathBuf::new());
    let lib = Library::default();
    ed.toggle_cutting();
    ed.cursor_in_view = true;
    // beside the road: cut at the point of it nearest the cursor
    ed.cursor = Some(DVec3::new(80.3, 103.0, 0.0));
    let c = ed.cut_preview().unwrap();
    assert!((c.at - 30.3).abs() < 0.2 && c.fits, "{c:?}");
    // whole metres along it with grid snapping on
    ed.snap_grid = true;
    ed.grid_step = 1.0;
    assert_eq!(ed.cut_preview().unwrap().at, 30.0);
    ed.left_press(&mut assets, &lib, false);
    ed.cursor = Some(DVec3::new(120.0, 99.0, 0.0));
    ed.left_press(&mut assets, &lib, false);
    let lengths: Vec<f64> = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().map(|s| s.length).collect();
    assert_eq!(lengths, vec![30.0, 40.0, 30.0]);
    // a right click puts the knife away; a click then cuts nothing
    ed.right_click();
    assert!(!ed.cutting && ed.cut_preview().is_none());
    ed.history.undo(ed.doc.as_mut().unwrap());
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.len(), 2);
}

#[test]
fn game_logic_selects_and_moves_a_stop_already_there() {
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    let o = &mut doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects[0];
    o.flag = 7;
    o.extra = vec!["Market".into(), "0".into(), "0".into(), "10".into()];
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Logic);
    ed.set_logic(LogicMode::Stops);
    ed.object_type = Some("stop.sco".into());
    let mut assets = Assets::new(std::path::PathBuf::new(), std::path::PathBuf::new());
    let lib = Library::default();
    ed.hover = Some(Sel::Object((0, 0), 1));
    ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.selected, Some(Sel::Object((0, 0), 1)));
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len(), 1, "nothing new put");
    // (dragged: it moves)
    ed.cursor = Some(DVec3::new(110.0, 100.0, 0.0));
    ed.tick(&mut assets, 0.0, true);
    ed.tick(&mut assets, 0.0, false);
    assert!((ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().pos[0] - 110.0).abs() < 0.6);
}

#[test]
fn ground_layers_change_places_with_their_paint_and_undo() {
    let mut doc = flat_map(2);
    let g = |t: &str| omsi_map::GroundTex { texture: t.into(), detail_texture: String::new(), params: [8.0, 16.0, 4.0] };
    doc.global.ground_textures = vec![g("base.bmp"), g("sand.bmp"), g("rock.bmp")];
    doc.sync_mask_slots();
    let sand = vec![7u8; 256 * 256];
    doc.tiles.get_mut(&(0, 0)).unwrap().masks[1] = Some(sand.clone());
    let mut ed = Editor::default();
    ed.open(doc);
    ed.paint_layer = 1;
    // sand after rock: drawn over it, its paint along; the base stays first
    ed.move_ground_layer(1, true);
    let d = ed.doc.as_ref().unwrap();
    assert_eq!(d.global.ground_textures.iter().map(|g| g.texture.as_str()).collect::<Vec<_>>(), ["base.bmp", "rock.bmp", "sand.bmp"]);
    assert_eq!((d.tiles[&(0, 0)].masks[1].as_ref(), d.tiles[&(0, 0)].masks[2].as_ref()), (None, Some(&sand)));
    assert!(d.tiles[&(1, 0)].dirty);
    assert_eq!(ed.paint_layer, 2);
    ed.move_ground_layer(2, true);
    ed.move_ground_layer(1, false);
    assert_eq!(ed.doc.as_ref().unwrap().global.ground_textures[0].texture, "base.bmp");
    ed.set_ground_texture(2, true, "Texture\\noise_low.bmp");
    assert_eq!(ed.doc.as_ref().unwrap().global.ground_textures[2].detail_texture, "Texture\\noise_low.bmp");
    ed.undo();
    ed.undo();
    let d = ed.doc.as_ref().unwrap();
    assert_eq!(d.global.ground_textures[1].texture, "sand.bmp");
    assert_eq!(d.tiles[&(0, 0)].masks[1].as_ref(), Some(&sand));
}

#[test]
fn an_object_leans_as_the_ground_slopes_under_it() {
    // the ground climbs 10 % to the east and 5 % to the north
    let ground = |p: DVec2| p.x * 0.10 + p.y * 0.05;
    for heading in [0.0, 37.0, 90.0, 200.0, 315.0] {
        let rot = lean_rotation(heading, &ground, DVec2::new(100.0, 100.0));
        assert_eq!(rot[0], heading);
        let m = object_matrix(DVec3::ZERO, rot);
        for v in [glam::Vec3::Y, glam::Vec3::X] {
            let w = m.transform_vector3(v).as_dvec3();
            let flat = w.truncate().normalize();
            let want = flat.x * 0.10 + flat.y * 0.05;
            let got = w.z / w.truncate().length();
            assert!((got - want).abs() < 0.01, "heading {heading}: {got} {want}");
        }
    }
    // flat ground: upright
    assert_eq!(lean_rotation(45.0, &|_| 3.0, DVec2::ZERO), [45.0, 0.0, 0.0]);
}

fn editor() -> Editor {
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    add_object(&mut doc, (0, 0), 2, 110.0, 100.0);
    add_spline(&mut doc, (0, 0), 3, 50.0, 50.0, 0.0, 30.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed
}

/// A road alone has the turning handle, about its start, and turns there by the R key too.
/// Moving and scaling keep to its grips.
#[test]
fn a_road_alone_turns_about_its_start() {
    let mut ed = editor();
    ed.set_tool(Tool::Select);
    ed.snap_angle = false;
    ed.select(Some(Sel::Spline((0, 0), 3)));
    ed.xform = Xform::Move;
    assert!(ed.gizmo().is_none());
    ed.xform = Xform::Scale;
    assert!(ed.gizmo().is_none());
    ed.xform = Xform::Rotate;
    let g = ed.gizmo().expect("a turning handle");
    assert!((g.pivot.truncate() - DVec2::new(50.0, 50.0)).length() < 1e-9, "{:?}", g.pivot);
    assert_eq!(g.allowed, [false, false, true]);
    ed.rotate(90.0);
    let s = ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap();
    assert!((s.pos[0] - 50.0).abs() < 1e-9 && (s.pos[1] - 50.0).abs() < 1e-9, "{:?}", s.pos);
    assert!((s.heading - 90.0).abs() < 1e-9, "{}", s.heading);
}

/// N outside the roads tool carries a short piece on from the selected spline's end, on
/// the same radius, and selects it. The roads tool keeps the key, and an end that already
/// continues is left as it is.
#[test]
fn n_carries_a_spline_on_from_the_selected_one() {
    let mut ed = editor();
    ed.set_tool(Tool::Select);
    ed.auto_terrain = false;
    ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.splines.iter_mut().find(|s| s.id == 3).unwrap().radius = 40.0;
    ed.select(Some(Sel::Object((0, 0), 1)));
    assert!(!ed.continue_spline(), "an object keeps N for a new object");
    ed.select(Some(Sel::Spline((0, 0), 3)));
    assert!(ed.continue_spline());
    let nid = {
        let doc = ed.doc.as_ref().unwrap();
        let old = doc.spline((0, 0), 3).unwrap();
        let nid = old.next_id;
        let neu = doc.spline((0, 0), nid).unwrap();
        let end = omsi_geometry::SplineCurve::from_map(old, tile_origin((0, 0))).end_point();
        assert_eq!(neu.prev_id, 3);
        assert_eq!(neu.next_id, 0);
        assert!((neu.length - 15.0).abs() < 1e-9);
        assert!((neu.radius - 40.0).abs() < 1e-9);
        assert!((neu.pos[0] - end.x).abs() < 1e-6 && (neu.pos[1] - end.y).abs() < 1e-6, "{:?}", neu.pos);
        nid
    };
    assert_eq!(ed.selected, Some(Sel::Spline((0, 0), nid)));
    let n = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.len();
    ed.select(Some(Sel::Spline((0, 0), 3)));
    assert!(ed.continue_spline(), "the key is still taken");
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.len(), n, "an end that already continues gains nothing");
    ed.undo();
    assert_eq!(ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap().next_id, 0);
    assert!(ed.doc.as_ref().unwrap().spline((0, 0), nid).is_none());
    ed.set_tool(Tool::Roads);
    ed.select(Some(Sel::Spline((0, 0), 3)));
    assert!(!ed.continue_spline());
}

/// R takes hold of the selection and turns it as the pointer goes round its middle, as
/// Blender's R does: no fixed step, no clicking for every degree. A click keeps the turn, a
/// typed number says the turn exactly, and Esc puts it back.
#[test]
fn a_turn_taken_hold_of_follows_the_pointer() {
    let mut ed = editor();
    ed.set_tool(Tool::Select);
    ed.snap_angle = false;
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 2)]);
    let heading = |ed: &Editor| ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().rot[0];
    let was = heading(&ed);
    // (the view the handles are drawn in: the turn follows the pointer round the pivot)
    let cam = crate::camera::Camera::default();
    ed.set_gizmo_view(&cam, 800.0, 600.0, 400.0, 300.0);
    assert!(ed.rot_begin((400.0, 300.0)));
    // (a quarter of a turn round the pivot: from beside it to below it - clockwise, which is
    // a positive heading. The sweep is measured from where the pointer was when R was
    // pressed, so the first move sets that line)
    let Some((px, py)) = ed.rot.as_ref().unwrap().pivot_px else { panic!("the pivot is on the screen") };
    ed.rot_follow((px + 100.0, py), false);
    let base = heading(&ed);
    ed.rot_follow((px, py + 100.0), false);
    let turned = heading(&ed) - base;
    assert!((turned - 90.0).abs() < 1.0, "a quarter turn round the pivot: {turned}");
    // (a click keeps it, as Blender's does, and one undo puts it back)
    assert!(ed.rot_confirm());
    assert!(ed.rot.is_none());
    assert!((heading(&ed) - base - 90.0).abs() < 1.0);
    ed.undo();
    assert!((heading(&ed) - was).abs() < 1e-4, "one step back: {}", heading(&ed));
}

/// A turn typed in is exactly what was typed, and Esc puts the selection back where it
/// stood - with nothing left in the history to undo.
#[test]
fn a_turn_typed_in_is_what_it_says() {
    let mut ed = editor();
    ed.set_tool(Tool::Select);
    ed.snap_angle = false;
    ed.angle_step = 15.0;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    let heading = |ed: &Editor| ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().rot[0];
    let was = heading(&ed);
    assert!(ed.rot_begin((10.0, 10.0)));
    // (no view at hand: the pointer's sideways movement turns it, half a degree a point)
    ed.rot_follow((110.0, 10.0), false);
    assert!((heading(&ed) - was - 50.0).abs() < 1e-4, "the pointer turned it: {}", heading(&ed) - was);
    // (angle snapping on: it comes to a whole step, as R's step does)
    ed.snap_angle = true;
    ed.angle_step = 15.0;
    ed.rot_follow((108.0, 10.0), false);
    let snapped = heading(&ed) - was;
    assert!((snapped / 15.0 - (snapped / 15.0).round()).abs() < 1e-6, "on a whole step: {snapped}");
    // (typed: exactly 7.5 degrees, not a step)
    ed.rot_type('7');
    ed.rot_type('.');
    ed.rot_type('5');
    assert!((heading(&ed) - was - 7.5).abs() < 1e-4, "typed exactly: {}", heading(&ed) - was);
    assert!(ed.rot_confirm());
    // (Esc: back where it stood)
    assert!(ed.rot_begin((10.0, 10.0)));
    ed.rot_follow((200.0, 10.0), false);
    assert!((heading(&ed) - was).abs() > 1.0, "it had turned");
    assert!(ed.rot_cancel());
    assert!((heading(&ed) - was - 7.5).abs() < 1e-4, "back to the kept turn: {}", heading(&ed) - was);
}

/// R on an object turns its heading (Z). X turns the pitch, Y the bank, and Z (or no key)
/// is the heading again. The object stays where it stands when the axis is X or Y.
#[test]
fn r_on_an_object_turns_the_axis_pressed() {
    let mut ed = editor();
    ed.set_tool(Tool::Select);
    ed.snap_angle = false;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    let (h, p, b, x, y) = (o.rot[0], o.rot[1], o.rot[2], o.pos[0], o.pos[1]);
    assert!(ed.rot_begin((10.0, 10.0)));
    ed.rot_follow((30.0, 10.0), false);
    let z = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((z.rot[0] - h - 10.0).abs() < 1e-4, "no axis is the heading: {}", z.rot[0] - h);
    assert!((z.rot[1] - p).abs() < 1e-6 && (z.rot[2] - b).abs() < 1e-6);
    ed.rot_axis(0);
    ed.rot_follow((30.0, 10.0), false);
    let xed = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((xed.rot[1] - p - 10.0).abs() < 1e-4, "X is the pitch: {}", xed.rot[1] - p);
    assert!((xed.rot[0] - h).abs() < 1e-4 && (xed.rot[2] - b).abs() < 1e-6);
    assert!((xed.pos[0] - x).abs() < 1e-6 && (xed.pos[1] - y).abs() < 1e-6, "it does not move");
    ed.rot_axis(1);
    ed.rot_follow((30.0, 10.0), false);
    let yed = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((yed.rot[2] - b - 10.0).abs() < 1e-4, "Y is the bank: {}", yed.rot[2] - b);
    assert!((yed.rot[0] - h).abs() < 1e-4 && (yed.rot[1] - p).abs() < 1e-6);
    ed.rot_axis(2);
    ed.rot_follow((30.0, 10.0), false);
    let again = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((again.rot[0] - h - 10.0).abs() < 1e-4, "Z is the heading again");
    assert!((again.rot[1] - p).abs() < 1e-6 && (again.rot[2] - b).abs() < 1e-6);
    assert!(ed.rot_confirm());
}

/// A radius well under 3 m is kept as typed: a thin wall's pillar has one of 0.3 m.
#[test]
fn a_small_radius_stays_as_typed() {
    let mut ed = editor();
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    ed.shape_request = Some(((0, 0), 3, 1.0, 0.3));
    ed.tick(&mut assets, 0.0, false);
    assert!((ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap().radius - 0.3).abs() < 1e-9);
}

/// A road made longer by numbers: the pieces linked on after it move with the new end
/// and keep their own length.
#[test]
fn a_length_typed_carries_the_next_road() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 50.0, 50.0, 0.0, 30.0, 0, 2);
    add_spline(&mut doc, (0, 0), 2, 50.0, 80.0, 0.0, 60.0, 1, 3);
    add_spline(&mut doc, (0, 0), 3, 50.0, 140.0, 0.0, 20.0, 2, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    ed.shape_request = Some(((0, 0), 1, 40.0, 0.0));
    ed.tick(&mut assets, 0.016, false);
    let doc = ed.doc.as_ref().unwrap();
    assert_eq!(doc.spline((0, 0), 1).unwrap().length, 40.0);
    let c = omsi_geometry::SplineCurve::from_map(doc.spline((0, 0), 2).unwrap(), DVec2::ZERO);
    assert_eq!(doc.spline((0, 0), 2).unwrap().length, 60.0, "the next piece keeps its length");
    assert!((c.point_at(0.0).truncate() - DVec2::new(50.0, 90.0)).length() < 1e-6, "{:?}", c.point_at(0.0));
    assert!((c.end_point().truncate() - DVec2::new(50.0, 150.0)).length() < 1e-3, "{:?}", c.end_point());
    let d = omsi_geometry::SplineCurve::from_map(doc.spline((0, 0), 3).unwrap(), DVec2::ZERO);
    assert_eq!(doc.spline((0, 0), 3).unwrap().length, 20.0);
    assert!((d.point_at(0.0).truncate() - DVec2::new(50.0, 150.0)).length() < 1e-3, "{:?}", d.point_at(0.0));
    // and back with one undo
    ed.undo();
    assert_eq!(ed.doc.as_ref().unwrap().spline((0, 0), 1).unwrap().length, 30.0);
    assert!((omsi_geometry::SplineCurve::from_map(ed.doc.as_ref().unwrap().spline((0, 0), 2).unwrap(), DVec2::ZERO).point_at(0.0).truncate() - DVec2::new(50.0, 80.0)).length() < 1e-6);
}

/// Turning the end's heading swings the pieces after it; their length stays.
#[test]
fn turning_an_end_swings_the_pieces_after_it() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 40.0, 0, 2);
    add_spline(&mut doc, (0, 0), 2, 100.0, 140.0, 0.0, 40.0, 1, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    ed.heading_request = Some(((0, 0), 1, true, 20.0));
    ed.tick(&mut assets, 0.016, false);
    let doc = ed.doc.as_ref().unwrap();
    let n = doc.spline((0, 0), 2).unwrap();
    assert!((n.length - 40.0).abs() < 1e-6, "the next piece keeps its length");
    assert!(roads::signed_deg(n.heading - 20.0).abs() < 1.0, "it turns with the end: {}", n.heading);
    let c = omsi_geometry::SplineCurve::from_map(n, DVec2::ZERO);
    assert!((c.point_at(0.0).truncate() - DVec2::new(100.0, 140.0)).length() < 0.5, "it stays on the joint: {:?}", c.point_at(0.0));
    assert!((c.end_point().truncate() - DVec2::new(100.0, 180.0)).length() > 5.0, "it swung instead of being rebuilt to its old end: {:?}", c.end_point());
}

/// R on one spline turns the pieces after it about its start, and mitres the joint with
/// the piece before it the way OMSI does (a left turn of 90°: end 1, start -1).
#[test]
fn rotating_a_spline_swings_what_follows_and_mitres_the_joint() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 0.0, 0.0, 0.0, 10.0, 0, 2);
    add_spline(&mut doc, (0, 0), 2, 0.0, 10.0, 0.0, 10.0, 1, 3);
    add_spline(&mut doc, (0, 0), 3, 0.0, 20.0, 0.0, 10.0, 2, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_selection(vec![Sel::Spline((0, 0), 2)]);
    ed.rotate(-90.0);
    let doc = ed.doc.as_ref().unwrap();
    let turned = doc.spline((0, 0), 2).unwrap();
    assert!((turned.heading - 270.0).abs() < 1e-6, "it turned about its start: {}", turned.heading);
    assert!((turned.length - 10.0).abs() < 1e-9);
    let c = omsi_geometry::SplineCurve::from_map(turned, DVec2::ZERO);
    assert!((c.point_at(0.0).truncate() - DVec2::new(0.0, 10.0)).length() < 1e-6, "the start stays on the piece before it");
    assert!((c.end_point().truncate() - DVec2::new(-10.0, 10.0)).length() < 1e-3, "{:?}", c.end_point());
    let after = doc.spline((0, 0), 3).unwrap();
    assert!((after.length - 10.0).abs() < 1e-9, "what follows keeps its length");
    assert!((after.heading - 270.0).abs() < 1e-6, "{}", after.heading);
    let ac = omsi_geometry::SplineCurve::from_map(after, DVec2::ZERO);
    assert!((ac.point_at(0.0).truncate() - c.end_point().truncate()).length() < 1e-3, "it stays joined: {:?}", ac.point_at(0.0));
    assert!(doc.spline((0, 0), 2).unwrap().next_id == 3 && doc.spline((0, 0), 3).unwrap().prev_id == 2, "the link is kept");
    let prev = doc.spline((0, 0), 1).unwrap();
    assert!((prev.skew_end - 1.0).abs() < 1e-6 && (turned.skew_start + 1.0).abs() < 1e-6, "a left corner mitres 1 and -1: {} {}", prev.skew_end, turned.skew_start);
    assert!((prev.heading).abs() < 1e-9, "the piece before it is not turned");
}

#[test]
fn a_grab_follows_the_pointer() {
    let mut ed = editor();
    ed.snap_grid = false;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    // (the pointer over the object it takes hold of)
    ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_follow(DVec3::new(103.0, 104.0, 0.0), (13.0, 14.0));
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 103.0).abs() < 1e-6 && (o.pos[1] - 104.0).abs() < 1e-6, "{:?}", o.pos);
    // (let go: it stands, and one undo puts it back)
    assert!(ed.grab_confirm());
    assert!(ed.grab.is_none());
    ed.undo();
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 100.0).abs() < 1e-6 && (o.pos[1] - 100.0).abs() < 1e-6, "{:?}", o.pos);
}

/// Ctrl while grabbing lays path 0 of the road on the nearest path end; F9 lays path 1
/// there instead, which shifts the road by the distance between the two paths.
#[test]
fn ctrl_while_grabbing_snaps_a_path_and_f9_takes_the_next() {
    use omsi_scenery::PathDef;

    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 40.0, 0, 0);
    add_spline(&mut doc, (0, 0), 2, 98.5, 100.0, 0.0, 40.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.snap_grid = false;
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let road = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            paths: vec![
                PathDef { kind: 0, start: [-1.5, 0.0, 0.0], ..Default::default() },
                PathDef { kind: 0, start: [1.5, 0.0, 0.0], ..Default::default() },
            ],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 2.0,
    };
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
    ed.set_selection(vec![Sel::Spline((0, 0), 2)]);
    ed.cursor = Some(DVec3::new(98.5, 100.0, 0.0));
    assert!(ed.grab_begin((0.0, 0.0)));
    // (brought up beside the first road's end, on the side of its left path)
    ed.ctrl_held = true;
    ed.grab_follow_with(Some(&mut assets), DVec3::new(96.5, 140.0, 0.0), (1.0, 1.0));
    let end = |ed: &Editor, x: f64| {
        let s = ed.doc.as_ref().unwrap().spline((0, 0), 2).unwrap();
        omsi_geometry::SplineCurve::from_map(s, DVec2::ZERO).offset_point(0.0, x, 0.0)
    };
    let p0 = end(&ed, -1.5);
    assert!((p0.truncate() - DVec2::new(98.5, 140.0)).length() < 1e-3, "path 0 meets the other road's path: {p0:?}");
    let x0 = ed.doc.as_ref().unwrap().spline((0, 0), 2).unwrap().pos[0];
    ed.grab_next_path();
    ed.grab_follow_with(Some(&mut assets), DVec3::new(96.5, 140.0, 0.0), (1.0, 1.0));
    let p1 = end(&ed, 1.5);
    assert!((p1.truncate() - DVec2::new(98.5, 140.0)).length() < 1e-3, "path 1 meets it: {p1:?}");
    let x1 = ed.doc.as_ref().unwrap().spline((0, 0), 2).unwrap().pos[0];
    assert!((x0 - x1 - 3.0).abs() < 1e-3, "the road shifts by the 3 m between its paths: {x0} -> {x1}");
    ed.grab_cancel();
    // (Ctrl up: the same pointer movement only follows the pointer)
    ed.ctrl_held = false;
    ed.cursor = Some(DVec3::new(98.5, 100.0, 0.0));
    assert!(ed.grab_begin((0.0, 0.0)));
    ed.grab_follow_with(Some(&mut assets), DVec3::new(96.5, 140.0, 0.0), (1.0, 1.0));
    let s = ed.doc.as_ref().unwrap().spline((0, 0), 2).unwrap();
    assert!((s.pos[0] - 96.5).abs() < 1e-3 && (s.pos[1] - 140.0).abs() < 1e-3, "no ctrl: {:?}", s.pos);
}

/// In OMSI 2's and Blender's key sets a press on something and a drag of it picks it and
/// nothing more: the move there is G, as it is in those editors (a hand used to them does
/// not expect a click to carry a whole selection off). The map's own key set drags it as
/// it always did, and G moves it in every set.
#[test]
fn a_press_drags_only_where_the_key_set_says_so() {
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let lib = Library::default();
    for press_drags in [true, false] {
        let mut ed = editor();
        ed.snap_grid = false;
        ed.press_drags = press_drags;
        ed.set_selection(vec![Sel::Object((0, 0), 1)]);
        // (the pointer over the object, pressed, then dragged 5 m east)
        ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
        ed.hover = Some(Sel::Object((0, 0), 1));
        ed.left_press(&mut assets, &lib, false);
        ed.cursor = Some(DVec3::new(105.0, 100.0, 0.0));
        ed.tick(&mut assets, 1.0 / 60.0, true);
        ed.left_release(&mut assets, &lib, true);
        let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
        let moved = (o.pos[0] - 100.0).abs() > 1e-6;
        assert_eq!(moved, press_drags, "press_drags {press_drags}: the object is at {:?}", o.pos);
        // (G moves it either way)
        ed.press_drags = false;
        let (x, y) = (o.pos[0], o.pos[1]);
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        assert!(ed.grab_begin((10.0, 10.0)), "the grab did not take hold");
        ed.grab_follow(DVec3::new(x, y + 7.0, 0.0), (10.0, 40.0));
        assert!(ed.grab_confirm());
        let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
        assert!((o.pos[1] - 107.0).abs() < 1e-6, "{:?}", o.pos);
    }
}

/// A whole chain taken hold of moves as one: every piece comes along, its links looked up
/// once for the move, and one undo puts every one of them back.
#[test]
fn a_grab_of_a_whole_chain_moves_every_piece() {
    let mut doc = flat_map(2);
    let mut id = 1;
    let mut y = 20.0;
    for i in 0..20 {
        let next = if i == 19 { 0 } else { id + 1 };
        let prev = if i == 0 { 0 } else { id - 1 };
        add_spline(&mut doc, (0, 0), id, 20.0, y, 0.0, 10.0, prev, next);
        id += 1;
        y += 10.0;
    }
    let mut ed = Editor::default();
    ed.open(doc);
    ed.snap_grid = false;
    ed.set_selection((1..=20).map(|i| Sel::Spline((0, 0), i)).collect());
    ed.cursor = Some(DVec3::new(20.0, 20.0, 0.0));
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_follow(DVec3::new(23.0, 24.0, 0.0), (13.0, 14.0));
    assert!(ed.grab_confirm());
    let doc = ed.doc.as_ref().unwrap();
    for i in 1..=20 {
        let s = doc.spline((0, 0), i).unwrap();
        assert!((s.pos[0] - 23.0).abs() < 1e-6, "piece {i} east: {:?}", s.pos);
        assert!((s.pos[1] - (24.0 + (i - 1) as f64 * 10.0)).abs() < 1e-6, "piece {i} north: {:?}", s.pos);
    }
    ed.undo();
    let doc = ed.doc.as_ref().unwrap();
    for i in 1..=20 {
        let s = doc.spline((0, 0), i).unwrap();
        assert!((s.pos[0] - 20.0).abs() < 1e-6 && (s.pos[1] - (20.0 + (i - 1) as f64 * 10.0)).abs() < 1e-6, "piece {i} back: {:?}", s.pos);
    }
}

/// X, Y and Z lock the grab to that axis: the pointer's other ways are not taken.
#[test]
fn a_grab_locks_to_one_axis() {
    let mut ed = editor();
    ed.snap_grid = false;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_axis(1);
    ed.grab_follow(DVec3::new(105.0, 106.0, 0.0), (15.0, 16.0));
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 100.0).abs() < 1e-6, "x stays: {:?}", o.pos);
    assert!((o.pos[1] - 106.0).abs() < 1e-6, "y follows: {:?}", o.pos);
    // (the same axis again lets it go free)
    ed.grab_axis(1);
    ed.grab_follow(DVec3::new(105.0, 106.0, 0.0), (15.0, 16.0));
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 105.0).abs() < 1e-6, "{:?}", o.pos);
}

/// Z lifts it: the pointer up the screen, and a distance typed.
#[test]
fn a_grab_lifts_with_z() {
    let mut ed = editor();
    ed.snap_grid = false;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_axis(2);
    // (20 points up the screen, a metre a point)
    ed.grab_follow(DVec3::new(140.0, 140.0, 0.0), (30.0, -10.0));
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[2] - 20.0).abs() < 1e-6, "lifted: {:?}", o.pos);
    assert!((o.pos[0] - 100.0).abs() < 1e-6 && (o.pos[1] - 100.0).abs() < 1e-6, "and not moved: {:?}", o.pos);
    // a distance typed says how far, not the pointer
    ed.grab_type('2');
    ed.grab_type('.');
    ed.grab_type('5');
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[2] - 2.5).abs() < 1e-6, "typed: {:?}", o.pos);
}

/// Taking hold of something and locking an axis moves nothing: the grid's rounding is not
/// let loose until the pointer (or a number typed) says how far.
#[test]
fn a_grab_that_is_not_moved_stands_still() {
    let mut ed = editor();
    ed.snap_grid = true;
    ed.grid_step = 1.0;
    ed.doc.as_mut().unwrap().object_mut((0, 0), 1).unwrap().pos = [100.4, 100.4, 0.0];
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    ed.cursor = Some(DVec3::new(100.4, 100.4, 0.0));
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_axis(1);
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 100.4).abs() < 1e-9 && (o.pos[1] - 100.4).abs() < 1e-9, "not moved: {:?}", o.pos);
    // (a distance typed does move it, to the grid's whole metres along the axis)
    ed.grab_type('2');
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 100.0).abs() < 1e-6, "the grid's x: {:?}", o.pos);
    assert!((o.pos[1] - 102.0).abs() < 1e-6, "two along y: {:?}", o.pos);
}

/// Calling a grab off puts everything back where it was, with nothing left to undo.
#[test]
fn a_grab_called_off_leaves_no_trace() {
    let mut ed = editor();
    ed.snap_grid = false;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    ed.cursor = Some(DVec3::new(100.0, 100.0, 0.0));
    let before = ed.history.undo_label().map(|s| s.to_string());
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_follow(DVec3::new(130.0, 140.0, 0.0), (40.0, 50.0));
    assert!(ed.grab_cancel());
    let o = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap();
    assert!((o.pos[0] - 100.0).abs() < 1e-6 && (o.pos[1] - 100.0).abs() < 1e-6, "{:?}", o.pos);
    assert_eq!(ed.history.undo_label().map(|s| s.to_string()), before, "nothing to undo");
    assert_eq!(ed.selection(), vec![Sel::Object((0, 0), 1)]);
}

/// A road is grabbed as a thing, its height as well.
#[test]
fn a_grab_moves_a_road_and_its_height() {
    let mut ed = editor();
    ed.snap_grid = false;
    ed.set_selection(vec![Sel::Spline((0, 0), 3)]);
    ed.cursor = Some(DVec3::new(50.0, 50.0, 0.0));
    assert!(ed.grab_begin((10.0, 10.0)));
    ed.grab_axis(2);
    ed.grab_type('3');
    ed.grab_axis(0);
    ed.grab_follow(DVec3::new(56.0, 50.0, 0.0), (16.0, 10.0));
    let sp = ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap();
    assert!((sp.pos[0] - 56.0).abs() < 1e-6, "{:?}", sp.pos);
    assert!((sp.pos[2] - 3.0).abs() < 1e-6, "{:?}", sp.pos);
    assert!(ed.grab_confirm());
}

#[test]
fn objects_turn_at_random_or_alike() {
    let mut ed = editor();
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 2)]);
    ed.doc.as_mut().unwrap().object_mut((0, 0), 1).unwrap().rot[0] = 33.0;
    ed.turn_objects(false);
    assert_eq!(ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap().rot[0], 33.0);
    ed.turn_objects(true);
    let (a, b) = (ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().rot[0], ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap().rot[0]);
    assert!(a != b && (0.0..360.0).contains(&a) && (0.0..360.0).contains(&b));
}

#[test]
fn rolls_are_smooth_and_bounded() {
    let mut last = rolls(DVec2::ZERO);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for i in 1..2000 {
        let v = rolls(DVec2::new(i as f64 * 0.5, i as f64 * 0.21));
        assert!((-1.0..=1.0).contains(&v));
        assert!((v - last).abs() < 0.2, "a step of half a metre stays small");
        (lo, hi, last) = (lo.min(v), hi.max(v), v);
    }
    assert!(hi - lo > 0.6, "it does roll: {lo}..{hi}");
}

/// A slope under a 20 × 10 m house is level with its foot, inside its outline and not
/// far off it.
#[test]
fn the_ground_is_levelled_under_an_outline() {
    let mut doc = flat_map(1);
    let t = doc.tiles.get_mut(&(0, 0)).unwrap();
    let s = TERRAIN_SAMPLES;
    let cell = tile_size() / (s - 1) as f64;
    for j in 0..s {
        for i in 0..s {
            t.terrain.heights[j * s + i] = (i as f64 * cell * 0.1) as f32;
        }
    }
    let mut hist = History::default();
    let centre = DVec2::new(150.0, 150.0);
    level_ground(&mut doc, &mut hist, centre, 0.0, (Vec3::new(-10.0, -5.0, 0.0), Vec3::new(10.0, 5.0, 8.0)), 15.0);
    for p in [DVec2::new(141.0, 146.0), DVec2::new(159.0, 154.0), centre] {
        assert!((doc.ground(p) as f64 - 15.0).abs() < 0.3, "{p}: {}", doc.ground(p));
    }
    // well outside, the slope as it was
    assert!((doc.ground(DVec2::new(180.0, 150.0)) as f64 - 18.0).abs() < 0.1);
}

#[test]
fn an_object_hangs_on_another() {
    let mut ed = editor();
    ed.attach_object((0, 0), 1, 2, "Sceneryobjects\\sign.sco");
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    let a = t.attach_objects.last().unwrap();
    assert_eq!((a.parent_id, a.attach_index), (Some(1), 2));
    assert_eq!(ed.selected, Some(Sel::Object((0, 0), a.id)));
    ed.undo();
    assert!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.attach_objects.is_empty());
}

#[test]
fn path_rules_are_set_in_one_step() {
    let mut ed = editor();
    let r = omsi_map::MapRule { path_index: 1, kind: "speedlimit".into(), value: 30.0, extra: 0.0, kill: false };
    ed.set_rules(Sel::Spline((0, 0), 3), vec![r.clone()]);
    ed.set_rules(Sel::Spline((0, 0), 3), vec![omsi_map::MapRule { value: 40.0, ..r }]);
    assert_eq!(ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap().rules[0].value, 40.0);
    ed.undo();
    assert!(ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap().rules.is_empty());
}

#[test]
fn all_alike_are_selected() {
    let mut ed = editor();
    assert_eq!(ed.select_alike(Sel::Object((0, 0), 2)), 2);
    assert_eq!(ed.selected, Some(Sel::Object((0, 0), 2)));
    assert_eq!(ed.select_alike(Sel::Spline((0, 0), 3)), 1);
}

#[test]
fn objects_align_to_the_road_beside_them() {
    let mut ed = editor();
    // (the road from (50, 50) runs north; turn it east)
    ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].heading = 90.0;
    ed.set_selection(vec![Sel::Object((0, 0), 1)]);
    ed.doc.as_mut().unwrap().object_mut((0, 0), 1).unwrap().pos = [70.0, 60.0, 0.0];
    assert_eq!(ed.align_to_roads(), 1);
    assert!((ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().rot[0] - 90.0).abs() < 1e-6);
}

#[test]
fn copies_in_a_row_stand_a_step_apart() {
    let mut ed = editor();
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.array(&Library::default(), 3, DVec2::new(10.0, 0.0), 90.0, 1, DVec2::ZERO);
    let doc = ed.doc.as_ref().unwrap();
    let xs: Vec<(f64, f64)> = doc.tiles[&(0, 0)].tile.objects.iter().skip(2).map(|o| (o.pos[0], o.rot[0])).collect();
    assert_eq!(xs, vec![(110.0, 90.0), (120.0, 180.0), (130.0, 270.0)]);
    assert_eq!(ed.selection().len(), 4);
    ed.undo();
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len(), 2);
}

#[test]
fn a_wire_is_laid_on_a_track_piece_for_piece() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 10, 50.0, 50.0, 0.0, 30.0, 0, 11);
    add_spline(&mut doc, (0, 0), 11, 50.0, 80.0, 0.0, 30.0, 10, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_selection(vec![Sel::Spline((0, 0), 10), Sel::Spline((0, 0), 11)]);
    assert_eq!(ed.wire_along("Splines\\wire.sli"), 2);
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    let w: Vec<&MapSpline> = t.splines.iter().filter(|s| s.file.ends_with("wire.sli")).collect();
    assert_eq!(w.len(), 2);
    assert_eq!((w[0].next_id, w[1].prev_id), (w[1].id, w[0].id));
    assert_eq!((w[0].pos, w[0].length), ([50.0, 50.0, 0.0], 30.0));
    // (the track itself as it was)
    assert_eq!(t.splines.iter().find(|s| s.id == 10).unwrap().next_id, 11);
}

#[test]
fn copies_in_rows_make_a_grid() {
    let mut ed = editor();
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.array(&Library::default(), 2, DVec2::new(10.0, 0.0), 0.0, 3, DVec2::new(0.0, 20.0));
    let doc = ed.doc.as_ref().unwrap();
    let mut at: Vec<(i64, i64)> = doc.tiles[&(0, 0)].tile.objects.iter().skip(2).map(|o| (o.pos[0] as i64, o.pos[1] as i64)).collect();
    at.sort();
    assert_eq!(at, vec![(100, 120), (100, 140), (110, 100), (110, 120), (110, 140), (120, 100), (120, 120), (120, 140)]);
}

#[test]
fn a_ring_of_tiles_is_one_step() {
    let mut ed = editor();
    assert_eq!(ed.grow_map(), 8);
    assert_eq!(ed.doc.as_ref().unwrap().tiles.len(), 9);
    assert_eq!(ed.grow_map(), 16);
    ed.undo();
    assert_eq!(ed.doc.as_ref().unwrap().tiles.len(), 9);
}

#[test]
fn replacing_a_type_everywhere_is_one_step() {
    let mut ed = editor();
    let from = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().file.clone();
    let n = ed.replace_everywhere(&from.to_uppercase(), "Sceneryobjects\\x\\new.sco", false);
    assert_eq!(n, 2);
    assert_eq!(ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap().file, "Sceneryobjects\\x\\new.sco");
    ed.undo();
    assert_eq!(ed.doc.as_ref().unwrap().object((0, 0), 2).unwrap().file, from);
}

#[test]
fn shift_click_adds_and_takes_away() {
    let mut ed = editor();
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.toggle_selected(Sel::Spline((0, 0), 3));
    assert_eq!(ed.selection().len(), 2);
    assert_eq!(ed.selected, Some(Sel::Spline((0, 0), 3)), "the one added shows in the properties");
    ed.toggle_selected(Sel::Spline((0, 0), 3));
    assert_eq!(ed.selection(), vec![Sel::Object((0, 0), 1)]);
    // nothing selected: what `also` held does not count
    ed.toggle_selected(Sel::Object((0, 0), 2));
    ed.selected = None;
    assert!(ed.selection().is_empty());
    ed.toggle_selected(Sel::Object((0, 0), 1));
    assert_eq!(ed.selection(), vec![Sel::Object((0, 0), 1)]);
}

#[test]
fn a_selection_turns_deletes_and_comes_back_in_single_steps() {
    let mut ed = editor();
    ed.select_all();
    assert_eq!(ed.selection().len(), 3);
    ed.rotate(90.0);
    let doc = ed.doc.as_ref().unwrap();
    assert!((doc.spline((0, 0), 3).unwrap().heading - 90.0).abs() < 1e-9);
    assert!((doc.object((0, 0), 1).unwrap().rot[0] - 90.0).abs() < 1e-9);
    ed.delete_selected();
    let doc = ed.doc.as_ref().unwrap();
    assert!(doc.tiles[&(0, 0)].tile.objects.is_empty() && doc.tiles[&(0, 0)].tile.splines.is_empty());
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len(), 2);
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    let doc = ed.doc.as_ref().unwrap();
    assert_eq!(doc.spline((0, 0), 3).unwrap().heading, 0.0);
}

#[test]
fn copy_paste_and_duplicate_make_new_things_round_the_cursor() {
    let mut ed = editor();
    let lib = Library::default();
    ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Object((0, 0), 2)]);
    assert_eq!(ed.copy(&lib), 2);
    ed.cursor = Some(DVec3::new(200.0, 200.0, 0.0));
    ed.paste(&lib);
    let pasted = ed.selection();
    assert_eq!(pasted.len(), 2);
    let doc = ed.doc.as_ref().unwrap();
    let xs: Vec<f64> = pasted.iter().map(|s| match *s { Sel::Object(k, id) => doc.object(k, id).unwrap().pos[0], _ => 0.0 }).collect();
    assert_eq!(xs, vec![195.0, 205.0], "kept 10 m apart round the cursor");
    ed.duplicate(&lib);
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len(), 6);
    // one undo takes the duplicate away again
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len(), 4);
}

/// A junction at (150, 150) holding, 10 m north of it, the start of a road running on north.
fn junction_editor() -> Editor {
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 150.0, 150.0);
    add_spline(&mut doc, (0, 0), 3, 150.0, 160.0, 0.0, 40.0, 0, 0);
    let mut ed = Editor::default();
    ed.known_helpers.insert("sceneryobjects\\x.sco".into(), (false, vec![[0.0, 10.0, 0.0, 0.0]]));
    ed.open(doc);
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed
}

fn start_of(ed: &Editor, id: i64) -> (DVec2, f64) {
    let (k, s) = ed.doc.as_ref().unwrap().find_spline(id).unwrap();
    let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
    (c.point_at(0.0).truncate(), roads::norm_deg(c.heading_at(0.0)))
}

#[test]
fn a_moved_junction_carries_its_roads_ends_along() {
    let mut ed = junction_editor();
    ed.follow_ground = false;
    ed.move_selection_by(DVec2::new(5.0, 0.0));
    let (p, h) = start_of(&ed, 3);
    assert!((p - DVec2::new(155.0, 160.0)).length() < 1e-6, "{p:?}");
    assert!(h < 1e-6 || h > 360.0 - 1e-6, "leaves the junction northwards: {h}");
    // the far end stays
    let s = ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap().clone();
    let mut cur = s;
    while cur.next_id != 0 {
        cur = ed.doc.as_ref().unwrap().find_spline(cur.next_id).unwrap().1.clone();
    }
    let c = omsi_geometry::SplineCurve::from_map(&cur, DVec2::ZERO);
    assert!((c.end_point().truncate() - DVec2::new(150.0, 200.0)).length() < 1e-6);
    // and one undo puts it all back
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert!((start_of(&ed, 3).0 - DVec2::new(150.0, 160.0)).length() < 1e-9);
}

#[test]
fn a_turned_junction_turns_its_roads_ends() {
    let mut ed = junction_editor();
    ed.follow_ground = false;
    ed.rotate(90.0);
    let (p, h) = start_of(&ed, 3);
    assert!((p - DVec2::new(160.0, 150.0)).length() < 1e-6, "{p:?}");
    assert!((h - 90.0).abs() < 1e-6, "{h}");
}

#[test]
fn raising_a_road_brings_the_neighbour_joined_outside_with_it() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 50.0, 0.0, 50.0, 0, 2);
    add_spline(&mut doc, (0, 0), 2, 100.0, 100.0, 0.0, 50.0, 1, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.select(Some(Sel::Spline((0, 0), 2)));
    ed.raise_selection(1.5);
    let doc = ed.doc.as_ref().unwrap();
    let c1 = omsi_geometry::SplineCurve::from_map(doc.spline((0, 0), 1).unwrap(), DVec2::ZERO);
    assert!((c1.end_point().z - 1.5).abs() < 1e-9 && c1.point_at(0.0).z.abs() < 1e-9);
}

#[test]
fn deleting_an_arm_queues_its_junction_to_be_made_again() {
    let mut doc = flat_map(1);
    let file = "Sceneryobjects\\openMapper\\T\\junction_1.sco";
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(omsi_map::MapObject { file: file.into(), id: 1, pos: [150.0, 150.0, 0.0], ..Default::default() });
    add_spline(&mut doc, (0, 0), 3, 150.0, 160.0, 0.0, 40.0, 0, 0);
    let mut ed = Editor::default();
    ed.known_helpers.insert(file.to_lowercase(), (true, vec![[0.0, 10.0, 0.0, 0.0]]));
    ed.open(doc);
    assert!(is_own_junction(file) && !is_own_junction("Sceneryobjects\\Kreuz_MC\\x.sco"));
    assert_eq!(ed.junctions_at_ends(&[Sel::Spline((0, 0), 3)]), vec![1]);
    // (the junction deleted with it is not made again)
    assert!(ed.junctions_at_ends(&[Sel::Spline((0, 0), 3), Sel::Object((0, 0), 1)]).is_empty());
    ed.select(Some(Sel::Spline((0, 0), 3)));
    ed.delete_selected();
    assert_eq!(ed.pending_rebuild, vec![1]);
    assert!(ed.history.is_open(), "the step stays open for the plate");
}

#[test]
fn snapping_rounds_to_the_grid_and_to_whole_steps() {
    let mut ed = Editor::default();
    assert_eq!(ed.snap_point(DVec2::new(1.26, 3.74)), DVec2::new(1.26, 3.74));
    ed.snap_grid = true;
    ed.grid_step = 0.5;
    assert_eq!(ed.snap_point(DVec2::new(1.26, 3.74)), DVec2::new(1.5, 3.5));
    assert_eq!(ed.snap_heading(52.0), 52.0);
    ed.snap_angle = true;
    assert_eq!(ed.snap_heading(52.0), 45.0);
    assert_eq!(ed.snap_heading(358.0), 0.0);
}

#[test]
fn numbers_in_the_properties_move_an_object_over_into_the_next_tile() {
    let mut doc = flat_map(2);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.put_object((0, 0), 1, DVec2::new(350.0, 20.0));
    assert_eq!(ed.selected, Some(Sel::Object((1, 0), 1)));
    let o = ed.doc.as_ref().unwrap().object((1, 0), 1).unwrap();
    assert!((o.pos[0] - 50.0).abs() < 1e-9 && (o.pos[1] - 20.0).abs() < 1e-9);
}

#[test]
fn a_point_put_into_an_ai_path_splits_it_and_undoes() {
    let mut ed = editor();
    ed.tool = Tool::Logic;
    ed.logic = LogicMode::Paths;
    ed.path_edit = true;
    // the spline runs north from (50, 50) for 30 m
    ed.split_path_at((0, 0), 3, DVec2::new(51.0, 62.0));
    let doc = ed.doc.as_ref().unwrap();
    let a = doc.spline((0, 0), 3).unwrap();
    assert!((a.length - 12.0).abs() < 0.3, "{}", a.length);
    let b = doc.spline((0, 0), a.next_id).unwrap();
    assert_eq!(b.prev_id, 3);
    assert!((a.length + b.length - 30.0).abs() < 1e-6);
    // too near an end: nothing happens
    ed.split_path_at((0, 0), 3, DVec2::new(50.0, 50.3));
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.len(), 2);
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    let doc = ed.doc.as_ref().unwrap();
    assert_eq!(doc.tiles[&(0, 0)].tile.splines.len(), 1);
    assert!((doc.spline((0, 0), 3).unwrap().length - 30.0).abs() < 1e-9);
}

/// A junction of an earlier session deleted, then the map saved: its files stay while
/// undo can still bring it back.
#[test]
fn junction_files_undo_can_bring_back_are_kept() {
    let content = std::env::temp_dir().join(format!("openmapper-test-jfiles-{}", std::process::id()));
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("J");
    let file = "Sceneryobjects\\openMapper\\J\\junction_5.sco";
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(omsi_map::MapObject { file: file.into(), id: 5, pos: [150.0, 150.0, 0.0], ..Default::default() });
    let dir = content.join("Sceneryobjects").join("openMapper").join("J");
    std::fs::create_dir_all(dir.join("model")).unwrap();
    std::fs::write(dir.join("junction_5.sco"), "x").unwrap();
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.select(Some(Sel::Object((0, 0), 5)));
    ed.delete_selected();
    ed.history.commit();
    assert_eq!(ed.clean_junction_files(), 0);
    assert!(dir.join("junction_5.sco").exists());
    // (nothing can bring it back any more: it goes)
    ed.history.clear();
    assert_eq!(ed.clean_junction_files(), 1);
    let _ = std::fs::remove_dir_all(&content);
}

/// A junction file an earlier version of the map (kept by a save) names stays: going
/// back to that version brings the junction back.
#[test]
fn junction_files_an_earlier_version_names_are_kept() {
    let content = std::env::temp_dir().join(format!("openmapper-test-jbackup-{}", std::process::id()));
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("J");
    let dir = content.join("Sceneryobjects").join("openMapper").join("J");
    std::fs::create_dir_all(dir.join("model")).unwrap();
    std::fs::write(dir.join("junction_5.sco"), "x").unwrap();
    std::fs::create_dir_all(&doc.dir).unwrap();
    std::fs::write(doc.dir.join("tile_0_0.map"), "[object]\n0\nSceneryobjects\\openMapper\\J\\junction_5.sco\n5\n").unwrap();
    // a save that replaced that tile keeps it in a backup
    crate::doc::safe::backup(&doc.dir, &[crate::doc::safe::Op::Write(doc.dir.join("tile_0_0.map"), Vec::new())], &[]).unwrap();
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    assert_eq!(ed.clean_junction_files(), 0);
    assert!(dir.join("junction_5.sco").exists());
    let _ = std::fs::remove_dir_all(&content);
}

/// Undo while drawing on from a road just built: the drawing stops (it went on from an
/// end the undo took away, and the next road would have been linked to a spline that
/// is not there).
#[test]
fn undo_stops_drawing_from_what_it_takes_away() {
    let mut ed = editor();
    ed.set_tool(Tool::Roads);
    ed.history.begin("Build road");
    let d = ed.doc.as_mut().unwrap();
    ed.history.touch_tile(d, (0, 0));
    add_spline(d, (0, 0), 7, 50.0, 100.0, 0.0, 30.0, 0, 0);
    ed.history.commit();
    ed.road_start = Some((Anchor { pos: DVec3::new(50.0, 130.0, 0.0), heading: 0.0, spline: Some(((0, 0), 7, true)), ..Default::default() }, true));
    ed.undo();
    assert!(ed.doc.as_ref().unwrap().spline((0, 0), 7).is_none());
    assert!(ed.road_start.is_none());
    ed.redo();
    assert!(ed.doc.as_ref().unwrap().spline((0, 0), 7).is_some());
}

/// With Auto-Terrain off a new road runs level from where it starts, over a slope too (on,
/// it takes the ground's height along its way).
#[test]
fn a_road_runs_level_over_a_slope_with_auto_terrain_off() {
    let rise = |auto: bool| {
        let mut ed = editor();
        ed.follow_ground = false;
        ed.auto_terrain = auto;
        {
            let t = ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap();
            let n = (t.terrain.heights.len() as f64).sqrt() as usize;
            for (i, h) in t.terrain.heights.iter_mut().enumerate() {
                *h = ((i % n) + (i / n)) as f32 * 0.3;
            }
        }
        let seg = roads::straight(DVec2::new(60.0, 120.0), DVec2::new(60.0, 220.0)).unwrap();
        let start = Anchor { pos: DVec3::new(60.0, 120.0, 4.0), heading: 0.0, ..Default::default() };
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 4.0, 4.0, start, None, 4.0).unwrap();
        ed.history.commit();
        let doc = ed.doc.as_ref().unwrap();
        let zs: Vec<f64> = made.iter().map(|(k, id)| doc.spline(*k, *id).unwrap().pos[2]).collect();
        zs.iter().cloned().fold(f64::MIN, f64::max) - zs.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!(rise(false) < 1e-6, "{}", rise(false));
    assert!(rise(true) > 0.5, "{}", rise(true));
}

/// With Surface on, a new road keeps the face under it for its whole length: the joint in
/// the middle is on the deck, not on the ground. Without it, only the two ends are.
#[test]
fn a_road_on_a_surface_keeps_that_height_along_its_length() {
    use glam::Vec3;
    let deck = |ed: &mut Editor, assets: &mut Assets| {
        ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.objects.push(omsi_map::MapObject {
            file: "Sceneryobjects\\deck.sco".into(),
            id: 10,
            pos: [100.0, 160.0, 0.0],
            ..Default::default()
        });
        let mesh = omsi_geometry::MeshData {
            positions: vec![Vec3::new(-30.0, -60.0, 5.0), Vec3::new(30.0, -60.0, 5.0), Vec3::new(30.0, 60.0, 5.0), Vec3::new(-30.0, 60.0, 5.0)],
            normals: Vec::new(),
            uvs: Vec::new(),
            ranges: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        };
        let model = crate::assets::ObjectModel {
            parts: vec![crate::assets::Part { mesh, materials: Vec::new(), texts: Vec::new(), freetex: Vec::new(), visible: None, faded: None }],
            lo: Vec3::new(-30.0, -60.0, 0.0),
            hi: Vec3::new(30.0, 60.0, 5.0),
            ..Default::default()
        };
        assets.objects.insert("sceneryobjects\\deck.sco".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    };
    let heights = |surface: bool| {
        let mut ed = editor();
        ed.follow_ground = false;
        ed.auto_terrain = true;
        ed.snap_surface = surface;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        deck(&mut ed, &mut assets);
        let seg = roads::straight(DVec2::new(100.0, 110.0), DVec2::new(100.0, 210.0)).unwrap();
        let start = Anchor { pos: DVec3::new(100.0, 110.0, 5.0), heading: 0.0, ..Default::default() };
        let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 5.0, 5.0, start, None, 4.0).unwrap();
        ed.history.commit();
        let doc = ed.doc.as_ref().unwrap();
        let mut zs = Vec::new();
        for (k, id) in made {
            let s = doc.spline(k, id).unwrap();
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
            zs.push(c.point_at(0.0).z);
            zs.push(c.point_at(s.length * 0.5).z);
            zs.push(c.end_point().z);
        }
        zs
    };
    let on = heights(true);
    assert!(on.iter().all(|z| (*z - 5.0).abs() < 0.05), "{on:?}");
    let off = heights(false);
    assert!(off.iter().cloned().fold(f64::MAX, f64::min) < 1.0, "{off:?}");
    // (the same for a road's own ribbon: the new road's middle stays at that road's height)
    let mut ed = editor();
    ed.follow_ground = false;
    ed.snap_surface = true;
    ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.splines.push(MapSpline {
        file: "Splines\\bridge.sli".into(),
        id: 40,
        pos: [200.0, 100.0, 6.0],
        heading: 0.0,
        length: 200.0,
        ..Default::default()
    });
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let model = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                texture: 0,
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() },
                ],
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 4.0,
    };
    assets.splines.insert("splines\\bridge.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let seg = roads::straight(DVec2::new(200.0, 110.0), DVec2::new(200.0, 210.0)).unwrap();
    let start = Anchor { pos: DVec3::new(200.0, 110.0, 6.0), heading: 0.0, ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 6.0, 6.0, start, None, 4.0).unwrap();
    let doc = ed.doc.as_ref().unwrap();
    for (k, id) in made {
        let s = doc.spline(k, id).unwrap();
        let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
        for z in [c.point_at(0.0).z, c.point_at(s.length * 0.5).z, c.end_point().z] {
            assert!((z - 6.0).abs() < 0.05, "{z}");
        }
    }
}

/// A road drawn from an end that is gone meanwhile (deleted while drawing) starts free:
/// it is not linked to a spline that is not there.
#[test]
fn a_road_from_an_end_that_went_is_not_linked_to_it() {
    let mut ed = editor();
    ed.follow_ground = false;
    let seg = roads::straight(DVec2::new(50.0, 130.0), DVec2::new(50.0, 160.0)).unwrap();
    let start = Anchor { pos: DVec3::new(50.0, 130.0, 0.0), heading: 0.0, spline: Some(((0, 0), 99, true)), ..Default::default() };
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, None, 4.0).unwrap();
    ed.history.commit();
    let (k, id) = made[0];
    assert_eq!(ed.doc.as_ref().unwrap().spline(k, id).unwrap().prev_id, 0);
}

/// A new road, drawn where nothing is, keeps its own IDCode and no link, even when the
/// map's counter is still below IDs that are already in use. Deleting it leaves the
/// road that was already there, and that road's own next piece.
#[test]
fn a_new_road_does_not_take_an_existing_splines_id_or_its_link() {
    let mut ed = editor();
    ed.follow_ground = false;
    let doc = ed.doc.as_mut().unwrap();
    doc.global.next_id_code = 1;
    add_spline(doc, (0, 0), 40, 200.0, 10.0, 0.0, 40.0, 0, 41);
    add_spline(doc, (0, 0), 41, 200.0, 50.0, 0.0, 40.0, 40, 0);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let seg = roads::straight(DVec2::new(20.0, 200.0), DVec2::new(20.0, 230.0)).unwrap();
    let start = Anchor { pos: DVec3::new(20.0, 200.0, 0.0), heading: 0.0, ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, None, 4.0).unwrap();
    ed.history.commit();
    let (k, id) = made[0];
    let doc = ed.doc.as_ref().unwrap();
    assert!(id > 41, "{id}");
    let fresh = doc.spline(k, id).unwrap();
    assert_eq!((fresh.prev_id, fresh.next_id), (0, 0));
    assert_eq!(doc.spline((0, 0), 40).unwrap().next_id, 41);
    assert_eq!(doc.spline((0, 0), 41).unwrap().prev_id, 40);
    let ids: Vec<i64> = doc.tiles[&(0, 0)].tile.splines.iter().map(|s| s.id).collect();
    let mut once = ids.clone();
    once.sort();
    once.dedup();
    assert_eq!(ids.len(), once.len(), "{ids:?}");
    ed.doc.as_mut().unwrap().delete_spline(k, id);
    let doc = ed.doc.as_ref().unwrap();
    assert!(doc.spline(k, id).is_none());
    assert!(doc.spline((0, 0), 40).is_some() && doc.spline((0, 0), 41).is_some());
    assert_eq!(doc.spline((0, 0), 40).unwrap().next_id, 41);
}

/// A road started at a free end is that road's next piece, and nothing else's.
#[test]
fn a_road_drawn_from_a_free_end_links_only_that_end() {
    let mut ed = editor();
    ed.follow_ground = false;
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // spline 3 runs north from (50, 50) for 30 m, so its free end is (50, 80)
    let seg = roads::straight(DVec2::new(50.0, 80.0), DVec2::new(50.0, 110.0)).unwrap();
    let start = Anchor { pos: DVec3::new(50.0, 80.0, 0.0), heading: 0.0, spline: Some(((0, 0), 3, true)), ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, None, 4.0).unwrap();
    ed.history.commit();
    let (k, id) = made[0];
    let doc = ed.doc.as_ref().unwrap();
    assert_ne!(id, 3);
    assert_eq!(doc.spline(k, id).unwrap().prev_id, 3);
    assert_eq!(doc.spline(k, id).unwrap().next_id, 0);
    assert_eq!(doc.spline((0, 0), 3).unwrap().next_id, id);
    assert_eq!(doc.spline((0, 0), 3).unwrap().prev_id, 0);
}

/// A road drawn on from a free end counts its chain on from that road's (as the game walks
/// it along the links), so an object put on it near its start is drawn: counted from 0 it
/// lay before its spline and was not drawn, as the game draws it not (#131).
#[test]
fn an_object_put_on_a_road_drawn_on_from_an_end_is_drawn() {
    let mut ed = editor();
    ed.follow_ground = false;
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (on from spline 3's free end at (50, 80), 30 m along its chain)
    let seg = roads::straight(DVec2::new(50.0, 80.0), DVec2::new(50.0, 110.0)).unwrap();
    let start = Anchor { pos: DVec3::new(50.0, 80.0, 0.0), heading: 0.0, spline: Some(((0, 0), 3, true)), ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, None, 4.0).unwrap();
    ed.history.commit();
    // (a post 2 m right of the new road, 5 m along it)
    add_object(ed.doc.as_mut().unwrap(), (0, 0), 50, 52.0, 85.0);
    ed.attach_object_onto(&crate::library::Library::default(), (0, 0), 50, Some(made[0])).unwrap();
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    let a = t.spline_attachments.iter().find(|a| a.id == 50).unwrap();
    let objs = crate::place::row_objects(a, &t.splines, tile_origin((0, 0)), &crate::place::row_index(doc));
    assert_eq!(objs.len(), 1, "drawn: {:?}", a.offset);
    assert!((objs[0].pose.pos.truncate() - DVec2::new(52.0, 85.0)).length() < 1e-3, "where it stood: {:?}", objs[0].pose.pos);
    assert_eq!(doc.spline(made[0].0, made[0].1).unwrap().map_chain_offset, Some(30.0));
}

/// A road drawn into the start of one laid before carries its chain on into it, and a row
/// put along both stands whole: the road met kept counting from 0, every row on it lay
/// before its spline in the game's eyes and was not drawn (#155).
#[test]
fn objects_along_a_road_drawn_into_another_all_stand() {
    let mut ed = editor();
    ed.follow_ground = false;
    ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].map_chain_offset = Some(0.0);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    // (north from (50, 10) into spline 3's start at (50, 50))
    let seg = roads::straight(DVec2::new(50.0, 10.0), DVec2::new(50.0, 50.0)).unwrap();
    let start = Anchor { pos: DVec3::new(50.0, 10.0, 0.0), heading: 0.0, ..Default::default() };
    let end = Anchor { pos: DVec3::new(50.0, 50.0, 0.0), heading: 180.0, spline: Some(((0, 0), 3, false)), ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, Some(end), 4.0).unwrap();
    ed.history.commit();
    let doc = ed.doc.as_ref().unwrap();
    assert_eq!(doc.spline((0, 0), 3).unwrap().prev_id, made.last().unwrap().1);
    assert_eq!(doc.spline((0, 0), 3).unwrap().map_chain_offset, Some(40.0));
    let mut sel: Vec<Sel> = made.iter().map(|m| Sel::Spline(m.0, m.1)).collect();
    sel.push(Sel::Spline((0, 0), 3));
    ed.set_selection(sel);
    ed.object_type = Some("Sceneryobjects\\lamp.sco".into());
    ed.row_params = crate::rows::RowParams { interval: 10.0, offset: 3.0, margin_start: 5.0, margin_end: 5.0, ..Default::default() };
    ed.place_rows();
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    let ix = crate::place::row_index(doc);
    let mut ys: Vec<f64> = t.spline_attachments.iter().flat_map(|a| crate::place::row_objects(a, &t.splines, tile_origin((0, 0)), &ix)).map(|o| o.pose.pos.y).collect();
    ys.sort_by(f64::total_cmp);
    // (every 10 m from 15 to 75)
    assert_eq!(ys.len(), 7, "{ys:?}");
    for (i, y) in ys.iter().enumerate() {
        assert!((y - (15.0 + 10.0 * i as f64)).abs() < 1e-3, "{ys:?}");
    }
}

/// An end that already continues into another piece is left as it is: the new road
/// does not become that next piece.
#[test]
fn a_road_drawn_from_an_end_that_already_continues_stays_unlinked() {
    let mut ed = editor();
    ed.follow_ground = false;
    ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.splines.iter_mut().find(|s| s.id == 3).unwrap().next_id = 9;
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let seg = roads::straight(DVec2::new(50.0, 80.0), DVec2::new(50.0, 110.0)).unwrap();
    let start = Anchor { pos: DVec3::new(50.0, 80.0, 0.0), heading: 0.0, spline: Some(((0, 0), 3, true)), ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, None, 4.0).unwrap();
    ed.history.commit();
    let (k, id) = made[0];
    let doc = ed.doc.as_ref().unwrap();
    assert_eq!(doc.spline(k, id).unwrap().prev_id, 0);
    assert_eq!(doc.spline(k, id).unwrap().next_id, 0);
    assert_eq!(doc.spline((0, 0), 3).unwrap().next_id, 9);
}

/// The pieces of one new road link only to each other, never to a road already on the map.
#[test]
fn a_new_roads_pieces_link_only_each_other() {
    let mut ed = editor();
    ed.follow_ground = false;
    ed.doc.as_mut().unwrap().global.next_id_code = 1;
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let seg = roads::straight(DVec2::new(10.0, 10.0), DVec2::new(10.0, 90.0)).unwrap();
    let start = Anchor { pos: DVec3::new(10.0, 10.0, 0.0), heading: 0.0, ..Default::default() };
    let made = ed.build_road(&mut assets, "Splines\\road.sli", &[seg], 0.0, 0.0, start, None, 4.0).unwrap();
    ed.history.commit();
    assert!(made.len() >= 2, "{made:?}");
    let doc = ed.doc.as_ref().unwrap();
    let ids: Vec<i64> = made.iter().map(|m| m.1).collect();
    assert!(ids.iter().all(|id| *id != 3));
    for (i, (k, id)) in made.iter().enumerate() {
        let s = doc.spline(*k, *id).unwrap();
        let prev = if i == 0 { 0 } else { ids[i - 1] };
        let next = if i + 1 == ids.len() { 0 } else { ids[i + 1] };
        assert_eq!((s.prev_id, s.next_id), (prev, next), "{id}");
    }
    assert_eq!(doc.spline((0, 0), 3).unwrap().next_id, 0);
    assert_eq!(doc.spline((0, 0), 3).unwrap().prev_id, 0);
}

/// The junction options shown in the properties are those of the map open: another
/// map's junction of the same IDCode does not show (and get made again with) them.
#[test]
fn junction_options_are_not_carried_over_to_another_map() {
    let mut ed = editor();
    ed.junction_options.insert(5, crate::junction::Options { lights: true, ..Default::default() });
    ed.open(flat_map(1));
    assert!(ed.junction_options.is_empty());
}

/// The installation's spline, loaded (None without an OMSI 2 here).
fn installed_spline(rel: &str) -> Option<Assets> {
    let omsi = crate::install::find_omsi_root(&Default::default())?;
    let mut a = Assets::new(omsi, std::env::temp_dir().join("openmapper-test-empty-content"));
    for _ in 0..500 {
        if a.spline(rel).is_some() {
            return Some(a);
        }
        if a.spline_failed(rel) {
            return None;
        }
        a.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    None
}

#[test]
fn a_track_drawn_from_a_track_lays_a_switch() {
    let rail = "Splines\\Ruede\\rail_concrete_01.sli";
    let Some(mut assets) = installed_spline(rail) else {
        eprintln!("no OMSI 2 here: skipped");
        return;
    };
    // (the switch's model loaded too: the plan waits for it)
    let sw = crate::switches::object_for(rail, false);
    for _ in 0..500 {
        if assets.object(&sw).is_some() || assets.object_failed(&sw) {
            break;
        }
        assets.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(assets.object(&sw).is_some(), "{sw} is in the installation");
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 50.0, 50.0, 0.0, 150.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = rail.into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(rail.into());
    ed.inherit_type = false;
    let lib = Library::default();
    // start on the track's middle, go off to the north-east (to the right)
    ed.cursor = Some(DVec3::new(50.3, 100.0, 0.0));
    ed.plan_road(&mut assets);
    assert!(ed.road_snap.map(|a| a.mid.is_some()).unwrap_or(false), "the track's middle is a place to start");
    ed.road_click(&mut assets, &lib);
    ed.cursor = Some(DVec3::new(80.0, 180.0, 0.0));
    ed.plan_road(&mut assets);
    assert_eq!(ed.switch_plans.len(), 1);
    ed.road_click(&mut assets, &lib);
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    // a right-hand switch at the toe, facing north
    let o = t.objects.iter().find(|o| o.file.contains("EW190_R")).expect("a switch object");
    assert!(o.rot[0].abs() < 1.0 || (o.rot[0] - 360.0).abs() < 1.0, "{}", o.rot[0]);
    // the main track: up to the toe, then on again from the heels, 27 m on
    let old = doc.spline((0, 0), 3).unwrap();
    assert!((old.length - 50.0).abs() < 0.5, "{}", old.length);
    assert!(t.splines.iter().any(|s| (s.pos[1] - 127.0).abs() < 0.6 && s.pos[0].abs() - 50.0 < 0.1), "the track goes on from the straight heel");
    // the branch leaves the diverging heel, a little right and turned a little right
    let branch = t.splines.iter().find(|s| s.pos[0] > 51.0).expect("the new track");
    assert!((branch.pos[0] - 51.82).abs() < 0.2 && (branch.pos[1] - 126.9).abs() < 0.3, "{:?}", branch.pos);
    assert!((branch.heading - 6.34).abs() < 0.5, "{}", branch.heading);
}

#[test]
fn a_track_drawn_off_a_track_to_the_left_lays_a_left_switch() {
    let rail = "Splines\\Ruede\\rail_concrete_01.sli";
    let Some(mut assets) = installed_spline(rail) else {
        eprintln!("no OMSI 2 here: skipped");
        return;
    };
    for left in [false, true] {
        let sw = crate::switches::object_for(rail, left);
        for _ in 0..500 {
            if assets.object(&sw).is_some() || assets.object_failed(&sw) {
                break;
            }
            assets.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 50.0, 50.0, 0.0, 150.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = rail.into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(rail.into());
    ed.inherit_type = false;
    let lib = Library::default();
    ed.cursor = Some(DVec3::new(50.3, 100.0, 0.0));
    ed.plan_road(&mut assets);
    ed.road_click(&mut assets, &lib);
    // off to the north-west (to the left)
    ed.cursor = Some(DVec3::new(20.0, 180.0, 0.0));
    ed.plan_road(&mut assets);
    eprintln!("plans {} plan {:?}", ed.switch_plans.len(), ed.road_plan.as_ref().map(|p| p.0.len()));
    assert_eq!(ed.switch_plans.len(), 1);
    ed.road_click(&mut assets, &lib);
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    for s in &t.splines {
        eprintln!("spline {} ({:.1},{:.1}) h {:.1} len {:.1} prev {} next {}", s.id, s.pos[0], s.pos[1], s.heading, s.length, s.prev_id, s.next_id);
    }
    let o = t.objects.iter().find(|o| o.file.contains("EW190_L")).expect("a left switch object");
    assert!(o.rot[0].abs() < 1.0 || (o.rot[0] - 360.0).abs() < 1.0, "{}", o.rot[0]);
    let branch = t.splines.iter().find(|s| s.pos[0] < 49.0).expect("the new track");
    assert!((branch.pos[0] - 48.18).abs() < 0.3, "{:?}", branch.pos);
}

#[test]
fn a_roads_lanes_become_paths_of_their_own() {
    let road = "Splines\\Marcel\\str_2spur_8m_borkumer1.sli";
    let Some(mut assets) = installed_spline(road) else { return };
    let omsi = crate::install::find_omsi_root(&Default::default()).unwrap();
    let content = std::env::temp_dir().join(format!("om-detach-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let roots = crate::install::Roots { omsi, content: content.clone() };
    for f in ["Splines\\Marcel\\invis_street.sli", "Splines\\invis_sidewalk.sli"] {
        while assets.spline(f).is_none() && !assets.spline_failed(f) {
            assets.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 80.0, 80.0, 30.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = road.into();
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].radius = -150.0;
    let mut ed = Editor::default();
    ed.open(doc);
    // the lanes as they are, as (where traffic starts, where it ends)
    let ways = |ed: &Editor, assets: &mut Assets| -> Vec<(i64, i64, i64, i64)> {
        let doc = ed.doc.as_ref().unwrap();
        let r = |v: f64| (v * 10.0).round() as i64;
        let mut out = Vec::new();
        for l in crate::lanes::near(doc, assets, DVec2::new(100.0, 100.0), 100.0).0 {
            let (a, b) = (l.pts[0], *l.pts.last().unwrap());
            let fwd = (r(a.x), r(a.y), r(b.x), r(b.y));
            let back = (r(b.x), r(b.y), r(a.x), r(a.y));
            match l.direction {
                0 => out.push(fwd),
                1 => out.push(back),
                _ => {
                    out.push(fwd);
                    out.push(back);
                }
            }
        }
        out.sort();
        out
    };
    let before = ways(&ed, &mut assets);
    assert!(before.len() >= 4, "{before:?}");
    ed.select(Some(Sel::Spline((0, 0), 3)));
    ed.detach_lanes(&mut assets, &roots);
    for _ in 0..200 {
        assets.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let after = ways(&ed, &mut assets);
    assert_eq!(before.len(), after.len(), "{before:?}\n{after:?}");
    for (b, a) in before.iter().zip(&after) {
        // (within a decimetre or two: the lanes' ends are the same)
        assert!((b.0 - a.0).abs() <= 2 && (b.1 - a.1).abs() <= 2 && (b.2 - a.2).abs() <= 2 && (b.3 - a.3).abs() <= 2, "{b:?} vs {a:?}");
    }
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    assert!(t.splines.iter().find(|s| s.id == 3).unwrap().file.contains("no_lanes"));
    assert!(t.splines.len() >= 5);
    assert!(content.join("Splines/openMapper/str_2spur_8m_borkumer1_no_lanes.sli").is_file());
    // one undo gives the road its lanes back
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert_eq!(ways(&ed, &mut assets), before);
    let _ = std::fs::remove_dir_all(content);
}

/// Along a spline brings the ground under the given pieces up to the spline, and no
/// further than the brush. A click does the same for the piece under the cursor and the
/// pieces joined to it. One undo puts the ground back.
#[test]
fn aligning_the_ground_to_a_spline_follows_its_height() {
    let raised = |ed: &mut Editor, id, y, prev, next| {
        ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap().tile.splines.push(MapSpline {
            file: "Splines\\road.sli".into(),
            id,
            prev_id: prev,
            next_id: next,
            pos: [100.0, y, 5.0],
            heading: 0.0,
            length: 40.0,
            is_h: true,
            delta_h: Some(0.0),
            ..Default::default()
        });
    };
    let mut ed = editor();
    ed.brush_radius = 6.0;
    raised(&mut ed, 11, 80.0, 0, 12);
    raised(&mut ed, 12, 120.0, 11, 0);
    let n = ed.align_ground_to(&[((0, 0), 11)]);
    assert_eq!(n, 1);
    let doc = ed.doc.as_ref().unwrap();
    let under = doc.ground(DVec2::new(100.0, 100.0));
    assert!((under - 4.88).abs() < 0.35, "{under}");
    // (the next piece was not asked for, and it sits beyond the brush)
    let next = doc.ground(DVec2::new(100.0, 140.0));
    assert!(next.abs() < 0.35, "{next}");
    let aside = doc.ground(DVec2::new(140.0, 100.0));
    assert!(aside.abs() < 0.05, "{aside}");
    ed.undo();
    assert!(ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 100.0)).abs() < 0.05);
    // (a click on the first piece takes the piece joined on after it too)
    ed.set_tool(Tool::Terrain);
    ed.terrain_mode = TerrainMode::AlongSpline;
    ed.brush_radius = 6.0;
    ed.cursor = Some(DVec3::new(100.0, 90.0, 0.0));
    let lib = crate::library::Library::default();
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    ed.left_press(&mut assets, &lib, false);
    let doc = ed.doc.as_ref().unwrap();
    let a = doc.ground(DVec2::new(100.0, 100.0));
    let b = doc.ground(DVec2::new(100.0, 140.0));
    assert!((a - 4.88).abs() < 0.35, "{a}");
    assert!((b - 4.88).abs() < 0.35, "{b}");
    assert!(doc.ground(DVec2::new(100.0, 20.0)).abs() < 0.05);
}

/// A rail lane shows among the AI's lanes, as a street's does; a path being drawn near a
/// road's lane end stays a rail one.
#[test]
fn rail_lanes_are_drawn_and_a_rail_path_stays_one() {
    let rail = crate::assets::SplineModel {
        def: omsi_scenery::Spline { only_editor: true, paths: vec![omsi_scenery::PathDef { kind: 2, width: 1.435, direction: 2, ..Default::default() }], ..Default::default() },
        materials: Vec::new(),
        half_width: 0.0,
    };
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(rail)));
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 1, 100.0, 100.0, 0.0, 30.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut cam = crate::camera::Camera::default();
    cam.target = DVec3::new(100.0, 115.0, 0.0);
    ed.show_lanes = false;
    let without = ed.extras(&cam, &mut assets).overlay.len();
    ed.show_lanes = true;
    assert!(ed.extras(&cam, &mut assets).overlay.len() > without);
    ed.path_type = Some("Splines\\road.sli".into());
    ed.follow_lane_kind(&mut assets, DVec2::new(100.0, 100.0));
    assert_eq!(ed.path_type.as_deref(), Some("Splines\\road.sli"));
}

/// The terrain brush stops under a road unless told not to, and then raises the ground
/// right up to and past it.
#[test]
fn the_brush_raises_the_ground_at_a_road_only_when_that_is_turned_off() {
    let raised = |keep: bool| {
        let mut doc = flat_map(1);
        add_spline(&mut doc, (0, 0), 1, 100.0, 80.0, 0.0, 40.0, 0, 0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed.keep_ground_under_roads = keep;
        ed.terrain_mode = TerrainMode::Raise;
        ed.brush_radius = 12.0;
        ed.brush_strength = 1.0;
        let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
        let road = crate::assets::SplineModel {
            def: omsi_scenery::Spline {
                profiles: vec![omsi_scenery::SplineProfile {
                    texture: 0,
                    points: vec![omsi_scenery::SplineProfilePoint { x: -4.0, z: 0.0, ..Default::default() }, omsi_scenery::SplineProfilePoint { x: 4.0, z: 0.0, ..Default::default() }],
                }],
                ..Default::default()
            },
            materials: Vec::new(),
            half_width: 4.0,
        };
        assets.splines.insert("splines\\road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(road)));
        for _ in 0..10 {
            ed.brush_terrain(&mut assets, DVec2::new(100.0, 100.0), 0.1);
        }
        ed.doc.as_ref().unwrap().ground(DVec2::new(100.0, 100.0))
    };
    assert!(raised(true) < 0.01, "{}", raised(true));
    assert!(raised(false) > 1.0, "{}", raised(false));
}

#[test]
fn the_water_brush_digs_a_bed_and_lays_water_on_the_tile() {
    let mut assets = Assets::new(std::path::PathBuf::new(), std::env::temp_dir().join("openmapper-test-empty-content"));
    let mut ed = editor();
    ed.set_tool(Tool::Terrain);
    ed.terrain_mode = TerrainMode::Water;
    ed.brush_radius = 12.0;
    ed.water_depth = 2.0;
    ed.water_level = Some(-0.3);
    ed.history.begin("water");
    for _ in 0..40 {
        ed.brush_terrain(&mut assets, DVec2::new(100.0, 100.0), 0.05);
    }
    ed.history.commit();
    let doc = ed.doc.as_ref().unwrap();
    assert!(doc.ground(DVec2::new(100.0, 100.0)) < -2.0, "{}", doc.ground(DVec2::new(100.0, 100.0)));
    // (beyond the brush the ground is as it was)
    assert!(doc.ground(DVec2::new(130.0, 100.0)).abs() < 1e-3);
    assert_eq!(doc.tiles[&(0, 0)].water, Some([-0.3; 4]));
}

#[test]
fn a_lake_clicked_round_is_dug_with_sloping_banks_and_a_river_along_its_line() {
    let mut ed = editor();
    ed.set_tool(Tool::Terrain);
    ed.terrain_mode = TerrainMode::Water;
    ed.water_depth = 2.0;
    ed.water_bank = 10.0;
    ed.water_shape = WaterShape::Lake;
    ed.water_pts = vec![DVec3::new(60.0, 60.0, 0.0), DVec3::new(140.0, 60.0, 0.0), DVec3::new(140.0, 140.0, 0.0), DVec3::new(60.0, 140.0, 0.0)];
    assert!(ed.make_water());
    let doc = ed.doc.as_ref().unwrap();
    // the middle is the bed under the level (0 - 0.3), the shore is at the level, far out is as it was
    assert!((doc.ground(DVec2::new(100.0, 100.0)) - -2.3).abs() < 0.2, "{}", doc.ground(DVec2::new(100.0, 100.0)));
    assert!(doc.ground(DVec2::new(200.0, 100.0)).abs() < 1e-3);
    assert_eq!(doc.tiles[&(0, 0)].water, Some([-0.3; 4]));
    // a river: dug along its line, not beside it
    ed.water_shape = WaterShape::River;
    ed.river_width = 12.0;
    ed.water_pts = vec![DVec3::new(20.0, 220.0, 0.0), DVec3::new(280.0, 220.0, 0.0)];
    assert!(ed.make_water());
    let doc = ed.doc.as_ref().unwrap();
    assert!(doc.ground(DVec2::new(150.0, 220.0)) < -1.5);
    assert!(doc.ground(DVec2::new(150.0, 260.0)).abs() < 1e-3);
    // one undo takes the river away
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert!(ed.doc.as_ref().unwrap().ground(DVec2::new(150.0, 220.0)).abs() < 1e-3);
}

#[test]
fn an_ai_path_is_bent_and_moved_not_lost() {
    let file = "Splines\\Marcel\\invis_street.sli";
    let Some(mut assets) = installed_spline(file) else { return };
    let lib = Library::default();
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 50.0, 50.0, 0.0, 40.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = file.into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Logic);
    ed.set_logic(LogicMode::Paths);
    ed.path_edit = true;
    let n = |ed: &Editor| ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).count();
    let report = |ed: &Editor, what: &str| {
        let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
        let v: Vec<String> = t.splines.iter().filter(|s| !s.deleted).map(|s| format!("[{} ({:.1},{:.1}) h{:.0} l{:.1} r{:.0} {}>{}]", s.id, s.pos[0], s.pos[1], s.heading, s.length, s.radius, s.prev_id, s.next_id)).collect();
        eprintln!("{what}: {}", v.join(" "));
    };
    // a click on the path picks it (as the app does: pick under the cursor, then the press)
    ed.cursor = Some(DVec3::new(50.5, 70.0, 0.0));
    ed.hover = ed.pick(&mut assets, DVec3::new(50.5, 70.0, 80.0), DVec3::new(0.0, 0.0, -1.0), Some(DVec3::new(50.5, 70.0, 0.0)));
    eprintln!("hover {:?}", ed.hover);
    ed.left_press(&mut assets, &lib, false);
    ed.tick(&mut assets, 0.0, false);
    eprintln!("selected {:?}", ed.selected);
    // drag its far end sideways
    ed.cursor = Some(DVec3::new(50.0, 90.0, 0.0));
    let found = ed.handle_at_ray(&mut assets, DVec3::new(50.0, 90.0, 40.0), -DVec3::Z);
    ed.hover_handle = found.map(|f| f.1);
    ed.hover_handle_of = found.map(|f| f.0);
    eprintln!("handle {:?}", ed.hover_handle);
    ed.left_press(&mut assets, &lib, false);
    for x in [52.0, 56.0, 62.0] {
        ed.hover_point(&mut assets, &lib, DVec3::new(x, 88.0, 0.0));
        ed.tick(&mut assets, 0.05, true);
    }
    ed.tick(&mut assets, 0.0, false);
    report(&ed, "after the end drag");
    assert_eq!(n(&ed), 1, "still one path");
    // drag its middle
    ed.select(Some(Sel::Spline((0, 0), 3)));
    let mid = ed.handles().iter().find(|h| h.1 == Handle::Mid).map(|h| h.2).unwrap();
    ed.cursor = Some(mid);
    let found = ed.handle_at_ray(&mut assets, mid + DVec3::new(0.0, 0.0, 40.0), -DVec3::Z);
    ed.hover_handle = found.map(|f| f.1);
    ed.hover_handle_of = found.map(|f| f.0);
    ed.left_press(&mut assets, &lib, false);
    for d in [3.0, 8.0, 12.0] {
        ed.hover_point(&mut assets, &lib, DVec3::new(mid.x - d, mid.y, 0.0));
        ed.tick(&mut assets, 0.05, true);
    }
    ed.tick(&mut assets, 0.0, false);
    report(&ed, "after the middle drag");
    assert!(n(&ed) >= 1);
    // the whole path moved by a drag of its body (the path is picked whole, as a click picks it)
    let before = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).map(|s| s.pos[0]).fold(f64::MAX, f64::min);
    ed.select_chain((0, 0), 3);
    let at = ed.doc.as_ref().map(|d| omsi_geometry::SplineCurve::from_map(d.spline((0, 0), 3).unwrap(), tile_origin((0, 0))).point_at(5.0)).unwrap();
    ed.cursor = Some(at);
    ed.hover_handle = None;
    ed.hover = Some(Sel::Spline((0, 0), 3));
    ed.last_click = None;
    ed.left_press(&mut assets, &lib, false);
    for d in [2.0, 5.0, 9.0] {
        ed.hover_point(&mut assets, &lib, DVec3::new(at.x + d, at.y, 0.0));
        ed.tick(&mut assets, 0.05, true);
    }
    ed.tick(&mut assets, 0.0, false);
    report(&ed, "after the body drag");
    let after = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).map(|s| s.pos[0]).fold(f64::MAX, f64::min);
    assert!(after > before + 5.0, "{before} -> {after}");
    // a point put in with Ctrl + click, then that point dragged
    ed.split_path_at((0, 0), 3, DVec2::new(55.0, 70.0));
    report(&ed, "after a point put in");
    assert_eq!(n(&ed), 3);
}

#[test]
fn an_ai_path_has_a_grip_at_every_point_and_a_point_can_be_taken_out() {
    let file = "Splines\\Marcel\\invis_street.sli";
    let Some(mut assets) = installed_spline(file) else { return };
    let lib = Library::default();
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 50.0, 50.0, 0.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = file.into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Logic);
    ed.set_logic(LogicMode::Paths);
    ed.path_edit = true;
    // two points put in: three pieces
    ed.split_path_at((0, 0), 3, DVec2::new(50.0, 70.0));
    let second = ed.doc.as_ref().unwrap().spline((0, 0), 3).unwrap().next_id;
    ed.split_path_at((0, 0), second, DVec2::new(50.0, 90.0));
    let pieces = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).count();
    assert_eq!(pieces, 3);
    // a click on the path picks all of it, a grip for each point (4) and each piece's middle (3)
    ed.hover = Some(Sel::Spline((0, 0), 3));
    ed.last_click = None;
    ed.left_press(&mut assets, &lib, false);
    ed.tick(&mut assets, 0.0, false);
    assert_eq!(ed.selection().len(), 3);
    assert_eq!(ed.handles().iter().filter(|h| h.1 != Handle::Mid).count(), 4);
    assert_eq!(ed.handles().iter().filter(|h| h.1 == Handle::Mid).count(), 3);
    // the first joint picked (a press on its grip) and taken out with Del: two pieces, still one path
    let joint = ed.handles().iter().find(|h| h.1 == Handle::End).unwrap().clone();
    ed.cursor = Some(joint.2);
    ed.hover_handle = Some(joint.1);
    ed.hover_handle_of = Some(joint.0);
    ed.left_press(&mut assets, &lib, false);
    ed.tick(&mut assets, 0.0, false);
    assert!(ed.path_point.is_some());
    ed.delete_selected();
    let doc = ed.doc.as_ref().unwrap();
    let left: Vec<_> = doc.tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).collect();
    assert_eq!(left.len(), 2, "{:?}", left.iter().map(|s| (s.id, s.prev_id, s.next_id, s.length)).collect::<Vec<_>>());
    assert!((left.iter().map(|s| s.length).sum::<f64>() - 60.0).abs() < 1.0);
    assert!(left.iter().any(|s| s.next_id != 0) && left.iter().any(|s| s.prev_id != 0));
    // undone, the path has its three pieces
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    assert_eq!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted).count(), 3);
}

#[test]
fn flattening_the_terrain_levels_every_tile_and_lays_the_roads_on_it() {
    let mut ed = editor();
    {
        let t = ed.doc.as_mut().unwrap().tiles.get_mut(&(0, 0)).unwrap();
        for (i, h) in t.terrain.heights.iter_mut().enumerate() {
            *h = 5.0 + (i % 7) as f32;
        }
        t.tile.splines[0].pos[2] = 9.0;
    }
    let n = ed.flatten_terrain();
    assert!(n >= 1);
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)];
    let first = t.terrain.heights[0];
    assert!(t.terrain.heights.iter().all(|h| (*h - first).abs() < 1e-6));
    assert!((first - 8.0).abs() < 0.2, "{first}");
    assert!((t.tile.splines[0].pos[2] - first as f64).abs() < 0.2, "{}", t.tile.splines[0].pos[2]);
    // one undo brings the relief back
    let d = ed.doc.as_mut().unwrap();
    ed.history.undo(d);
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)];
    assert!(t.terrain.heights.iter().any(|h| (*h - 5.0).abs() < 1e-6));
}

#[test]
fn a_press_on_a_roads_own_lane_asks_for_its_lanes_to_be_made_editable() {
    let road = "Splines\\Marcel\\str_2spur_8m_borkumer1.sli";
    let Some(mut assets) = installed_spline(road) else { return };
    let lib = Library::default();
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 50.0, 50.0, 0.0, 60.0, 0, 0);
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0].file = road.into();
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Logic);
    ed.set_logic(LogicMode::Paths);
    ed.path_edit = true;
    // (a car lane of this road lies 2 m right of its centre line: east of x 50)
    ed.cursor = Some(DVec3::new(52.0, 80.0, 0.0));
    ed.hover = None;
    ed.hover_handle = None;
    ed.left_press(&mut assets, &lib, false);
    let (pieces, at) = ed.lane_detach_request.clone().expect("a request");
    assert_eq!(pieces, vec![((0, 0), 3)]);
    assert!((at - DVec2::new(52.0, 80.0)).length() < 1e-9);
}

#[test]
fn each_track_gets_the_switch_that_looks_like_it() {
    let Some(mut assets) = installed_spline("Splines\\Ruede\\rail_wood_S49.sli") else {
        eprintln!("no OMSI 2 here: skipped");
        return;
    };
    let tracks = ["Splines\\Ruede\\rail_wood_S49.sli", "Splines\\Ruede\\rail_concrete_S49.sli", "Splines\\Ruede\\rail_wood_S41_kleinprofil_0.sli", "Splines\\Ruede\\rail_concrete_01.sli"];
    let names = ["Beton", "Klp_0_0", "Klp_0_1", "Klp_1_0", "Klp_1_1", "S49_0_0", "S49_0_1", "S49_1_0", "S49_1_1"];
    let mut ed = Editor::default();
    ed.switch_catalogue = names.iter().map(|n| crate::switches::Candidate { rel: format!("Sceneryobjects\\Railroad_RUE\\EW190_L_{n}.sco"), left: true }).collect();
    // (everything loaded first)
    for _ in 0..800 {
        let mut all = true;
        for c in ed.switch_catalogue.clone() {
            all &= assets.object(&c.rel).is_some() || assets.object_failed(&c.rel);
        }
        for t in tracks {
            all &= assets.spline(t).is_some() || assets.spline_failed(t);
        }
        if all {
            break;
        }
        assets.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(ed.best_switch(&mut assets, tracks[0], true).ends_with("EW190_L_S49_0_0.sco"));
    assert!(ed.best_switch(&mut assets, tracks[1], true).ends_with("EW190_L_Beton.sco"));
    assert!(ed.best_switch(&mut assets, tracks[2], true).ends_with("EW190_L_Klp_0_0.sco"));
    assert!(ed.best_switch(&mut assets, tracks[3], true).ends_with("EW190_L_Beton.sco"));
}

#[test]
fn a_road_drawn_on_from_a_road_of_another_width_is_tapered() {
    let narrow = "Splines\\Marcel\\str_2spur_8m_borkumer1.sli";
    let wide = "Splines\\Marcel\\str_2spur_13m_Omnibushof.sli";
    let Some(mut assets) = installed_spline(narrow) else { return };
    while assets.spline(wide).is_none() && !assets.spline_failed(wide) { assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    if assets.spline(wide).is_none() {
        return;
    }
    let content = std::env::temp_dir().join(format!("om-adapter-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("Adapter");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(narrow.into());
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 60.0, 150.0);
    click(&mut ed, &mut assets, 150.0, 150.0);
    ed.right_click();
    ed.road_type = Some(wide.into());
    ed.inherit_type = false;
    click(&mut ed, &mut assets, 150.0, 150.0);
    click(&mut ed, &mut assets, 240.0, 150.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    let j: Vec<_> = t.objects.iter().filter(|o| o.file.contains("junction_")).collect();
    assert_eq!(j.len(), 1, "one plate between the two widths");
    let centre = DVec2::new(j[0].pos[0], j[0].pos[1]);
    assert_eq!(crate::selection::tests::free_ends_near(doc, centre, 25.0), 2, "two arms");
    let _ = std::fs::remove_dir_all(&content);
}

/// Two road types made here, the second with a pocket lane, in a scratch content folder.
fn pocket_fixture(tag: &str) -> (Assets, std::path::PathBuf, String, String) {
    let dir = std::env::temp_dir().join(format!("om-pocket-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tex = dir.join("asph.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([80, 80, 80, 255])).save(&tex).unwrap();
    let side = dir.join("side.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([150, 150, 150, 255])).save(&side).unwrap();
    let content = dir.join("content");
    let plain = crate::road_maker::RoadSpec { name: "Plain".into(), roadway_tex: tex.clone(), footway_tex: side.clone(), ..Default::default() };
    let bay = crate::road_maker::RoadSpec { name: "Bay".into(), pocket: 3.0, roadway_tex: tex, footway_tex: side, ..Default::default() };
    let (a, b) = (plain.write(&content).unwrap(), bay.write(&content).unwrap());
    let mut assets = Assets::new(dir.join("omsi"), content.clone());
    for rel in [&a, &b] {
        assert!(assets.spline_wait(rel, 5000).is_some(), "{rel} loads");
    }
    (assets, dir, a, b)
}

/// A bay laid with the cursor `x` m east of a road running north at x 150 (mirrored or not):
/// the editor after it, and the road type's file.
fn lay_bay(tag: &str, x: f64, mirror: bool) -> (Editor, Assets, std::path::PathBuf, String) {
    let (mut assets, dir, plain, _) = pocket_fixture(tag);
    let mut doc = flat_map(1);
    doc.dir = dir.join("content").join("maps").join("Bay");
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.push(MapSpline { file: plain.clone(), id: 1, pos: [150.0, 80.0, 0.0], heading: 0.0, length: 100.0, mirror, tex_offset: 7.0, ..Default::default() });
    let mut ed = Editor::default();
    ed.content_dir = Some(dir.join("content"));
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.bus_pocket = true;
    ed.pocket_len = 20.0;
    ed.pocket_width = 3.0;
    ed.pocket_in_m = 15.0;
    ed.pocket_alike = true;
    ed.cursor = Some(DVec3::new(150.0 + x, 130.0, 0.0));
    ed.plan_road(&mut assets);
    assert!(ed.bay_problem().is_none(), "{:?}", ed.bay_problem());
    ed.bay_click(&mut assets, &Library::default());
    (ed, assets, dir, plain)
}

/// The road beside the bay keeps its type; only the bay's stretch is the road's own type with
/// the bay, the footway is laid round it from where the road's ends to where it starts again,
/// the bus lane forks off the outer lane and joins it again, and one undo takes it all away.
#[test]
fn a_bus_bay_keeps_the_road_and_lays_the_footway_round_it() {
    for (x, key) in [(5.0, "_bay_r_"), (-5.0, "_bay_l_")] {
        let (mut ed, _assets, dir, plain) = lay_bay(&format!("lay{key}"), x, false);
        let side = x.signum();
        let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
        let live: Vec<&MapSpline> = t.splines.iter().filter(|s| !s.deleted).collect();
        let files: Vec<&String> = live.iter().map(|s| &s.file).collect();
        // the road: its own type before and after (the stop centred on the cursor, 50 m in all)
        let mut road: Vec<&&MapSpline> = live.iter().filter(|s| s.file.eq_ignore_ascii_case(&plain)).collect();
        road.sort_by(|a, b| a.pos[1].total_cmp(&b.pos[1]));
        assert_eq!(road.len(), 2, "{files:?}");
        assert!((road[0].length - 25.0).abs() < 1e-6 && (road[1].pos[1] - 155.0).abs() < 1e-6, "{:?}", road.iter().map(|s| (s.pos, s.length)).collect::<Vec<_>>());
        let stretch: Vec<&&MapSpline> = live.iter().filter(|s| s.file.contains(key)).collect();
        assert_eq!(stretch.len(), 1, "{files:?}");
        assert!((stretch[0].length - 50.0).abs() < 1e-6 && (stretch[0].pos[0] - 150.0).abs() < 1e-9, "on the road's own line");
        assert_eq!((road[0].next_id, stretch[0].prev_id, stretch[0].next_id, road[1].prev_id), (stretch[0].id, road[0].id, road[1].id, stretch[0].id), "one chain");
        assert!((stretch[0].tex_offset - 32.0).abs() < 1e-6, "its texture runs on");
        // the footway: one chain from the road's kerb at the bay's start out and back to it
        let walk: Vec<&&MapSpline> = live.iter().filter(|s| s.file.contains("_walk_")).collect();
        assert!(walk.len() >= 5, "{files:?}");
        let first = walk.iter().find(|s| s.prev_id == 0).unwrap();
        assert!((first.pos[0] - (150.0 + 3.5 * side)).abs() < 1e-6 && (first.pos[1] - 105.0).abs() < 1e-6, "{:?}", first.pos);
        assert!((first.tex_offset - 32.0).abs() < 1e-6, "the paving runs on from the road's");
        let (mut cur, mut n, mut far) = (**first, 1, 0.0f64);
        while cur.next_id != 0 {
            cur = **walk.iter().find(|s| s.id == cur.next_id).unwrap();
            far = far.max((cur.pos[0] - 150.0) * side);
            n += 1;
        }
        assert_eq!(n, walk.len(), "all of it linked");
        assert!((far - 6.5).abs() < 1e-6, "out by the depth: {far}");
        let end = omsi_geometry::SplineCurve::from_map(cur, DVec2::ZERO).end_point();
        assert!((end.x - (150.0 + 3.5 * side)).abs() < 1e-6 && (end.y - 155.0).abs() < 1e-6, "back on the kerb: {end}");
        // the bus lane: off the outer lane (1.75 m out) and back on it
        let lanes: Vec<&&MapSpline> = live.iter().filter(|s| s.file.contains("bay_lane")).collect();
        assert!(!lanes.is_empty(), "{files:?}");
        let l0 = lanes.iter().find(|s| s.prev_id == 0).unwrap();
        let along = side > 0.0;
        let (sx, sy) = if along { (150.0 + 1.75, 105.0) } else { (150.0 - 1.75, 155.0) };
        assert!((l0.pos[0] - sx).abs() < 1e-6 && (l0.pos[1] - sy).abs() < 1e-6, "the lane starts where the traffic leaves the road's: {:?}", l0.pos);
        // one step back: the road whole again, nothing else
        ed.undo();
        let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
        let live: Vec<&MapSpline> = t.splines.iter().filter(|s| !s.deleted).collect();
        assert_eq!(live.len(), 1);
        assert!((live[0].length - 100.0).abs() < 1e-9 && live[0].file == plain);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Markings only when asked for: a dashed line laid as a marking spline along the bay; a stop
/// asked for where the catalogue has none is left out, and said so.
#[test]
fn a_bus_bay_paints_markings_only_when_asked() {
    let (ed, _a, dir, _) = lay_bay("nomarks", 5.0, false);
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    assert!(!t.splines.iter().any(|s| s.file.to_lowercase().contains("marks")), "no markings unless ticked");
    let _ = std::fs::remove_dir_all(&dir);
    let (mut assets, dir, plain, _) = pocket_fixture("marks");
    let mut doc = flat_map(1);
    doc.dir = dir.join("content").join("maps").join("Bay");
    doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.push(MapSpline { file: plain, id: 1, pos: [150.0, 80.0, 0.0], heading: 0.0, length: 100.0, ..Default::default() });
    let mut ed = Editor::default();
    ed.content_dir = Some(dir.join("content"));
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.bus_pocket = true;
    ed.pocket_marks = true;
    ed.pocket_stop = true;
    ed.cursor = Some(DVec3::new(155.0, 130.0, 0.0));
    ed.bay_click(&mut assets, &Library::default());
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    let marks: Vec<&MapSpline> = t.splines.iter().filter(|s| s.file.to_lowercase().contains("marks")).collect();
    assert!(!marks.is_empty(), "a dashed line");
    // (along the roadway's edge, just inside the bay, the whole bay long)
    assert!(marks.iter().all(|s| (s.pos[0] - 153.7).abs() < 1e-6), "{:?}", marks.iter().map(|s| s.pos).collect::<Vec<_>>());
    assert!((marks.iter().map(|s| s.length).sum::<f64>() - 50.0).abs() < 1e-6);
    assert!(t.objects.is_empty() && ed.toasts.last().map(|m| m.error).unwrap_or(false), "no stop in the catalogue: said, none placed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A road drawn mirrored has its sides the other way round in its type: the bay is still cut
/// in on the side the cursor is on, outwards.
#[test]
fn a_bus_bay_on_a_mirrored_road_goes_out_on_the_cursors_side() {
    let (ed, mut assets, dir, _) = lay_bay("mirror", 5.0, true);
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    let live: Vec<&MapSpline> = t.splines.iter().filter(|s| !s.deleted).collect();
    // (east of a road running north is its right, its type's left when mirrored)
    assert!(live.iter().any(|s| s.file.contains("_bay_l_")), "{:?}", live.iter().map(|s| &s.file).collect::<Vec<_>>());
    let walk: Vec<&&MapSpline> = live.iter().filter(|s| s.file.contains("_walk_")).collect();
    assert!(walk.iter().all(|s| s.mirror && s.pos[0] >= 153.5 - 1e-6), "east of the kerb");
    // the footway's type reaches out from its line to its left, drawn mirrored: east
    let m = assets.spline_wait(&walk[0].file, 5000).unwrap();
    let (lo, hi) = crate::pocket::extent(&m).unwrap();
    assert!(lo < -2.0 && hi.abs() < 1e-3, "{lo} {hi}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A custom junction drawn as a T of the road type, baked to an object, is used where
/// roads of that type meet like it, the roads bent onto its helpers.
#[test]
fn a_custom_junction_stands_in_for_the_plate_where_roads_meet_as_it_was_drawn() {
    use crate::cjunction::{Arm, LSeg, Layout, Piece};
    let (mut assets, dir, plain, _) = pocket_fixture("custom");
    let content = dir.join("content");
    let roots = crate::install::Roots { omsi: dir.join("omsi"), content: content.clone() };
    let line = |x: f64, y: f64, h: f64, len: f64| LSeg { x, y, heading: h, radius: 0.0, length: len };
    let mut layout = Layout {
        name: "My T".into(),
        pieces: vec![Piece { file: plain.clone(), segs: vec![line(-14.0, 0.0, 90.0, 28.0)], lift: 0.0, hidden: false, auto: false }, Piece { file: plain.clone(), segs: vec![line(0.0, 0.0, 0.0, 14.0)], lift: 0.0, hidden: false, auto: false }],
        arms: vec![Arm { x: -14.0, y: 0.0, out: 270.0, road: plain.clone(), ..Default::default() }, Arm { x: 14.0, y: 0.0, out: 90.0, road: plain.clone(), ..Default::default() }, Arm { x: 0.0, y: 14.0, out: 0.0, road: plain.clone(), ..Default::default() }],
        auto: true,
        baked: None,
        ..Default::default()
    };
    layout.build.plate = false;
    let rel = crate::cjunction::bake(&roots, &layout, &mut assets, true).unwrap();
    layout.baked = Some(rel.clone());
    layout.save(&content).unwrap();
    // the object as the game reads it: three helpers, and the lanes of its pieces
    let sco = omsi_scenery::SceneryObject::load(&omsi_cfg::resolve_path(&content, &rel)).unwrap();
    assert_eq!(sco.spline_helpers.len(), 3);
    assert_eq!(sco.paths.len(), 2 * 4, "four lanes (two car, two footway) along each piece");
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("Custom");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(plain.clone());
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 60.0, 150.0);
    click(&mut ed, &mut assets, 240.0, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 260.0);
    click(&mut ed, &mut assets, 150.0, 151.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    assert_eq!(t.objects.iter().filter(|o| o.file.contains("junction_")).count(), 0, "no plate of openMapper's own");
    let mine: Vec<_> = t.objects.iter().filter(|o| o.file == rel).collect();
    assert_eq!(mine.len(), 1, "the custom junction");
    // every helper has a road end on it: the roads were bent onto the arms
    let pts = crate::selection::helper_points(doc, (0, 0), mine[0].id, true, &sco.spline_helpers.iter().map(|h| [h.x, h.z, h.y, h.heading + 180.0]).collect::<Vec<_>>());
    assert_eq!(pts.len(), 3);
    for (p, _) in &pts {
        assert!(crate::selection::free_end_at(doc, p.truncate()).is_some(), "a road ends at {p:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Roads drawn across one another, one ending on another, or several ending at one place
/// are cut back and given a plate, as the Roads tool does; the arms stay at the roads' outer ends.
#[test]
fn auto_junction_cuts_roads_back_and_makes_a_plate_as_the_roads_tool_does() {
    use crate::cjunction::{LSeg, Layout, Piece};
    let (mut assets, dir, plain, _) = pocket_fixture("plate-layout");
    let content = dir.join("content");
    let roots = crate::install::Roots { omsi: dir.join("omsi"), content: content.clone() };
    let line = |x: f64, y: f64, h: f64, len: f64| Piece { file: plain.clone(), segs: vec![LSeg { x, y, heading: h, radius: 0.0, length: len }], lift: 0.0, hidden: false, auto: false };
    // a crossing: two roads of 80 m through the middle
    let mut layout = Layout { name: "Plate".into(), pieces: vec![line(0.0, -40.0, 0.0, 80.0), line(-40.0, 0.0, 90.0, 80.0)], auto: true, ..Default::default() };
    let kinds = crate::cjunction::road_kinds(&layout, &mut assets);
    let (is_road, half) = (|f: &str| kinds.get(&f.to_lowercase()).map(|k| k.0).unwrap_or(false), |f: &str| kinds.get(&f.to_lowercase()).map(|k| k.1).unwrap_or(1.5));
    let r = crate::cjunction::Layout::resolve(&layout, &is_road, &half);
    assert_eq!(r.plates.len(), 1);
    assert_eq!(r.plates[0].len(), 4, "a road each way");
    assert_eq!(r.pieces.len(), 4, "each road cut in two");
    let room = crate::junction::radius_at(&[half(&plain)], 90.0);
    for a in &r.plates[0] {
        assert!((a.pos.length() - room).abs() < 0.5, "cut back by the room the Roads tool leaves: {} vs {room}", a.pos.length());
    }
    // a T: one road ends on the other's middle
    layout.pieces = vec![line(-40.0, 0.0, 90.0, 80.0), line(0.0, 0.0, 0.0, 40.0)];
    let r = layout.resolve(&is_road, &half);
    assert_eq!((r.plates.len(), r.plates[0].len(), r.pieces.len()), (1, 3, 3));
    // a star: three roads end at the origin
    layout.pieces = vec![line(0.0, 0.0, 0.0, 40.0), line(0.0, 0.0, 120.0, 40.0), line(0.0, 0.0, 240.0, 40.0)];
    let r = layout.resolve(&is_road, &half);
    assert_eq!((r.plates.len(), r.plates[0].len()), (1, 3));
    // the arms are where the drawn roads end outside, none inside
    layout.sync_arms(&is_road, &half);
    assert_eq!(layout.arms.len(), 3);
    // saved: the object has the plate's lanes besides the roads'
    layout.pieces = vec![line(0.0, -40.0, 0.0, 80.0), line(-40.0, 0.0, 90.0, 80.0)];
    layout.sync_arms(&is_road, &half);
    let with = crate::cjunction::bake(&roots, &layout, &mut assets, true).unwrap();
    let sco = omsi_scenery::SceneryObject::load(&omsi_cfg::resolve_path(&content, &with)).unwrap();
    layout.build.plate = false;
    layout.baked = None;
    layout.name = "No plate".into();
    let without = crate::cjunction::bake(&roots, &layout, &mut assets, true).unwrap();
    let bare = omsi_scenery::SceneryObject::load(&omsi_cfg::resolve_path(&content, &without)).unwrap();
    assert_eq!(sco.spline_helpers.len(), 4);
    assert!(sco.paths.len() > bare.paths.len(), "the plate's lanes join the roads' ({} against {})", sco.paths.len(), bare.paths.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A custom junction drawn as a T of the road type, baked to an object, is used where
/// roads of that type meet like it, the roads bent onto its helpers.
#[test]
fn a_complex_junction_is_put_on_the_map_as_splines_in_one_undo_step() {
    use crate::cjunction::{LSeg, Layout, Piece};
    let mut doc = flat_map(1);
    doc.dir = std::env::temp_dir().join("om-complex");
    let mut ed = Editor::default();
    ed.open(doc);
    let layout = Layout { name: "C".into(), pieces: vec![Piece { file: "Splines\\a.sli".into(), segs: vec![LSeg { x: -8.0, y: 0.0, heading: 90.0, radius: 0.0, length: 16.0 }], lift: 0.0, hidden: false, auto: false }, Piece { file: "Splines\\b.sli".into(), segs: vec![LSeg { x: 0.0, y: -8.0, heading: 0.0, radius: 0.0, length: 16.0 }], lift: 0.02, hidden: false, auto: false }], ..Default::default() };
    let mut assets = Assets::new(std::env::temp_dir().join("om-complex-omsi"), std::env::temp_dir().join("om-complex-content"));
    ed.place_layout(&mut assets, &layout, DVec2::new(150.0, 150.0), 0.0);
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    assert_eq!(t.splines.len(), 2);
    assert!(t.splines.iter().all(|s| s.prev_id == 0 && s.next_id == 0), "separate pieces: nothing joined");
    assert_eq!(ed.selection().len(), 2, "all of it selected, to move together");
    ed.undo();
    assert!(ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.is_empty());
}

/// The roadway of a junction lies as high as the roads' surface (a road type drawn above
/// the line it is laid along), not under it.
#[test]
fn a_junctions_roadway_is_as_high_as_the_roads_surface() {
    let (mut assets, dir, plain, _) = pocket_fixture("plate");
    let content = dir.join("content");
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("Plate");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(plain.clone());
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 60.0, 150.0);
    click(&mut ed, &mut assets, 240.0, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 260.0);
    click(&mut ed, &mut assets, 150.0, 151.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
    let j = t.objects.iter().find(|o| o.file.contains("junction_")).expect("a junction");
    let x = std::fs::read_to_string(omsi_cfg::resolve_path(&content, &j.file).with_file_name("model").join(std::path::Path::new(&j.file.replace('\\', "/")).file_name().unwrap()).with_extension("x")).unwrap();
    // the vertices' heights (the second number of each `x;y;z` line): none under the road surface
    let heights: Vec<f64> = x.lines().take_while(|l| !l.contains("3;")).filter_map(|l| { let p: Vec<&str> = l.trim().trim_end_matches([',', ';']).split(';').collect(); (p.len() == 3).then(|| p[1].parse().ok()).flatten() }).collect();
    assert!(!heights.is_empty());
    let low = heights.iter().cloned().fold(f64::MAX, f64::min);
    assert!(low > 0.09, "lowest vertex at {low}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A road run into a wide one-way road whose roadway lies mostly to one side of its line
/// (8.3 m to its left, 4.55 m to its right, three lanes: as Chuguev's `3polos.sli`), with
/// the tightest corner style: the road run in ends at the wide road's kerb, not in its
/// lanes, and so does the arm its own wide side reaches over; the arm on its narrow side
/// keeps the style's tight cut.
#[test]
fn a_road_into_a_wide_one_sided_road_stops_at_its_kerb() {
    let content = std::env::temp_dir().join(format!("om-one-sided-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&content);
    std::fs::create_dir_all(&content).unwrap();
    let rel = "Splines\\Test\\3lanes_one_sided.sli";
    let lane = |x: f32| omsi_scenery::PathDef { kind: 0, start: [x, 0.1, 0.0], width: 3.75, direction: 0, ..Default::default() };
    let pt = |x: f32, u: f32| omsi_scenery::SplineProfilePoint { x, z: 0.1, u, v_scale: 0.167 };
    let model = crate::assets::SplineModel {
        def: omsi_scenery::Spline { profiles: vec![omsi_scenery::SplineProfile { texture: 0, points: vec![pt(-8.3, 0.995), pt(4.55, 0.005)] }], paths: vec![lane(-5.625), lane(-1.875), lane(1.875)], ..Default::default() },
        materials: Vec::new(),
        half_width: 8.3,
    };
    let mut assets = Assets::new(content.join("no-omsi"), content.clone());
    assets.splines.insert(rel.to_lowercase(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("OneSided");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(rel.into());
    ed.road_styles.set(rel, crate::road_maker::JunctionStyle { corner: 0.5, ..Default::default() });
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    // east along y = 150 (its wide side north), then a branch run in from the north
    // (heading south: its wide side east)
    click(&mut ed, &mut assets, 60.0, 150.0);
    click(&mut ed, &mut assets, 240.0, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 260.0);
    click(&mut ed, &mut assets, 150.0, 151.0);
    ed.right_click();
    for _ in 0..20 { ed.tick(&mut assets, 0.0, false); }
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    let j: Vec<_> = t.objects.iter().filter(|o| o.file.contains("junction_")).collect();
    assert_eq!(j.len(), 1);
    let centre = DVec2::new(j[0].pos[0], j[0].pos[1]);
    let ends: Vec<DVec2> = t
        .splines
        .iter()
        .filter(|s| !s.deleted)
        .flat_map(|s| {
            let c = omsi_geometry::SplineCurve::from_map(s, tile_origin((0, 0)));
            [(s.prev_id == 0).then(|| c.point_at(0.0).truncate()), (s.next_id == 0).then(|| c.end_point().truncate())]
        })
        .flatten()
        .filter(|p| (*p - centre).length() < 25.0)
        .collect();
    assert_eq!(ends.len(), 3, "{ends:?}");
    let north = ends.iter().find(|p| p.y > 152.0).expect("the branch's end");
    let east = ends.iter().find(|p| p.x > centre.x + 1.0).expect("the east arm's end");
    let west = ends.iter().find(|p| p.x < centre.x - 1.0).expect("the west arm's end");
    // (the corner style's cut: (8.3 * 1.15 + 4) * 0.5 = 6.77 m)
    assert!(north.y - 150.0 >= 8.3 + 0.3, "the branch ends {:.2} m from the wide road's line, inside its 8.3 m", north.y - 150.0);
    assert!(east.x - centre.x >= 8.3 + 0.3, "the east arm ends {:.2} m out, under the branch's wide side", east.x - centre.x);
    assert!(centre.x - west.x < 7.5, "the west arm keeps the tight corner: {:.2} m", centre.x - west.x);
    let _ = std::fs::remove_dir_all(&content);
}

#[test]
fn a_road_into_another_makes_a_t_junction() {
    let road_s = std::env::var("TJ_MAIN").unwrap_or("Splines\\Marcel\\str_2spur_8m_borkumer1.sli".into());
    let road = road_s.as_str();
    let Some(mut assets) = installed_spline(road) else { return };
    let content = std::env::temp_dir().join(format!("om-tj-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("TJ");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(road.into());
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 60.0, 150.0);
    click(&mut ed, &mut assets, 240.0, 150.0);
    ed.right_click();
    if let Ok(b) = std::env::var("TJ_BRANCH") {
        while assets.spline(&b).is_none() && !assets.spline_failed(&b) { assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        ed.road_type = Some(b);
        ed.inherit_type = false;
    }
    click(&mut ed, &mut assets, 150.0, 260.0);
    click(&mut ed, &mut assets, 150.0, 151.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    // one junction at the meeting point, three roads ending at its edge
    let j: Vec<_> = t.objects.iter().filter(|o| o.file.contains("junction_")).collect();
    assert_eq!(j.len(), 1);
    let centre = DVec2::new(j[0].pos[0], j[0].pos[1]);
    let ends = crate::selection::tests::free_ends_near(doc, centre, 25.0);
    assert_eq!(ends, 3, "three arms");
    // its file lost (the map moved without it): made again for the roads facing it
    let (old, old_file) = (j[0].id, j[0].file.clone());
    let file = omsi_cfg::resolve_path(&content, &old_file);
    std::fs::remove_file(&file).unwrap();
    let Some(mut fresh) = installed_spline(road) else { return };
    assert!(ed.remake_junction(old));
    for _ in 0..50 { fresh.poll(); ed.tick(&mut fresh, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let doc = ed.doc.as_ref().unwrap();
    let j: Vec<_> = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).collect();
    assert_eq!(j.len(), 1);
    assert_ne!(j[0].id, old);
    assert!(omsi_cfg::resolve_path(&content, &j[0].file).is_file());
    assert_eq!(crate::selection::tests::free_ends_near(doc, DVec2::new(j[0].pos[0], j[0].pos[1]), 25.0), 3);
    // every junction made again at once (one step), still one, for the same three roads
    assert_eq!(ed.remake_all_junctions(), 1);
    for _ in 0..50 { fresh.poll(); ed.tick(&mut fresh, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let doc = ed.doc.as_ref().unwrap();
    let j: Vec<_> = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).collect();
    assert_eq!(j.len(), 1);
    assert_eq!(crate::selection::tests::free_ends_near(doc, DVec2::new(j[0].pos[0], j[0].pos[1]), 25.0), 3);
    let _ = std::fs::remove_dir_all(content);
}

#[test]
fn a_road_drawn_out_of_a_junction_becomes_a_fourth_arm() {
    let road = "Splines\\Marcel\\str_2spur_8m_borkumer1.sli";
    let Some(omsi) = crate::install::find_omsi_root(&Default::default()) else { return };
    let content = std::env::temp_dir().join(format!("om-tjout-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut assets = Assets::new(omsi, content.clone());
    for _ in 0..500 { if assets.spline(road).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    if assets.spline(road).is_none() { return }
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("TJO");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(road.into());
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 60.0, 150.0);
    click(&mut ed, &mut assets, 240.0, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 260.0);
    click(&mut ed, &mut assets, 150.0, 151.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let centre = {
        let doc = ed.doc.as_ref().unwrap();
        let o = doc.tiles[&(0, 0)].tile.objects.iter().find(|o| o.file.contains("junction_")).expect("a junction");
        DVec2::new(o.pos[0], o.pos[1])
    };
    let r = {
        let mut r = None;
        for _ in 0..500 { assets.poll(); ed.tick(&mut assets, 0.0, false); r = ed.plate_at(&mut assets, centre).map(|p| p.2); if r.is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        r.expect("the plate")
    };
    eprintln!("plate at {centre:?} r {r}");
    // out of the open (northern) side: from the plate's middle, and from near its edge
    for (dx, from) in [(0.0, 0.0), (0.0, -r * 0.7), (r * 0.9, -r * 0.5)] {
        click(&mut ed, &mut assets, centre.x + dx, centre.y + from);
        let start = ed.road_start.expect("a start").0.pos;
        assert!((start.truncate() - centre).length() < 0.5, "from the plate's middle, not {start:?}");
        click(&mut ed, &mut assets, centre.x, centre.y - 90.0);
        ed.right_click();
        for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
        let doc = ed.doc.as_ref().unwrap();
        let j = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).count();
        let ends = crate::selection::tests::free_ends_near(doc, centre, r + 15.0);
        eprintln!("from {from}: {j} junctions, {ends} free ends, {} splines", doc.tiles[&(0, 0)].tile.splines.len());
        assert_eq!(j, 1);
        assert_eq!(ends, 4, "a fourth arm from {from}");
        ed.undo();
    }
    let _ = std::fs::remove_dir_all(content);
}

#[test]
fn a_road_drawn_into_a_junction_becomes_a_fourth_arm() {
    let road = "Splines\\Marcel\\str_3spur_12m_Stresowstr2.sli";
    let Some(omsi) = crate::install::find_omsi_root(&Default::default()) else { return };
    let content = std::env::temp_dir().join(format!("om-tjin-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut assets = Assets::new(omsi, content.clone());
    for _ in 0..500 { if assets.spline(road).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    if assets.spline(road).is_none() { return }
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("TJI");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(road.into());
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 52.6, 127.5);
    click(&mut ed, &mut assets, 247.4, 172.5);
    ed.right_click();
    click(&mut ed, &mut assets, 141.6, 265.2);
    click(&mut ed, &mut assets, 149.0, 150.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let centre = {
        let doc = ed.doc.as_ref().unwrap();
        let o = doc.tiles[&(0, 0)].tile.objects.iter().find(|o| o.file.contains("junction_")).expect("a junction");
        DVec2::new(o.pos[0], o.pos[1])
    };
    let r = {
        let mut r = None;
        for _ in 0..500 { assets.poll(); ed.tick(&mut assets, 0.0, false); r = ed.plate_at(&mut assets, centre).map(|p| p.2); if r.is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        r.expect("the plate")
    };
    eprintln!("plate at {centre:?} r {r}");
    eprintln!("T: {} splines, {} objects", ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.len(), ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.len());
    // into the open (southern) side from outside, to the plate's middle and to near its edge
    for (dx, to) in [(0.0, -r * 0.7), (0.0, -r * 0.8), (0.0, -r * 0.9), (0.0, -r), (3.0, -r * 1.2), (0.0, -r * 1.6)] {
        click(&mut ed, &mut assets, centre.x - 6.0, centre.y - 90.0);
        click(&mut ed, &mut assets, centre.x + dx, centre.y + to);
        ed.right_click();
        for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
        let doc = ed.doc.as_ref().unwrap();
        let j = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).count();
        let ends = crate::selection::tests::free_ends_near(doc, centre, r + 15.0);
        eprintln!("to {to}: {j} junctions, {ends} free ends, {} splines", doc.tiles[&(0, 0)].tile.splines.len());
        assert_eq!(j, 1);
        assert_eq!(ends, 4, "a fourth arm");
        ed.undo();
    }
    let _ = std::fs::remove_dir_all(content);
}

/// Six streets into one junction, three of them at sharp angles to the others: each road is
/// cut back far enough for every corner's kerb to be rounded off wider than its footway. The
/// footways of a junction of more than four roads were folded over at its sharp corners and
/// fanned out in steps (#152).
#[test]
fn a_junction_of_six_roads_has_room_for_its_footways_round_every_corner() {
    let road = "Splines\\Marcel\\str_3spur_12m_Stresowstr2.sli";
    let Some(omsi) = crate::install::find_omsi_root(&Default::default()) else { return };
    let content = std::env::temp_dir().join(format!("om-six-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut assets = Assets::new(omsi, content.clone());
    for _ in 0..500 { if assets.spline(road).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    if assets.spline(road).is_none() { return }
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("SIX");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(road.into());
    ed.snap_angle = false;
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    let settle = |ed: &mut Editor, a: &mut Assets| {
        for _ in 0..80 { a.poll(); ed.tick(a, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    };
    let c = DVec2::new(150.0, 150.0);
    click(&mut ed, &mut assets, 30.0, 150.0);
    click(&mut ed, &mut assets, 270.0, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 270.0);
    click(&mut ed, &mut assets, 150.0, 150.0);
    ed.right_click();
    settle(&mut ed, &mut assets);
    // (each new plate read in before the next road is drawn into it)
    let plate_ready = |ed: &mut Editor, a: &mut Assets| {
        for _ in 0..500 { a.poll(); ed.tick(a, 0.0, false); if ed.plate_at(a, c).is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
    };
    // three more, into its middle from between the others, 40° off them
    for out in [50.0f64, 220.0, 140.0] {
        plate_ready(&mut ed, &mut assets);
        let from = c + crate::roads::dir(out) * 100.0;
        click(&mut ed, &mut assets, from.x, from.y);
        click(&mut ed, &mut assets, c.x, c.y);
        ed.right_click();
        settle(&mut ed, &mut assets);
    }
    let doc = ed.doc.as_ref().unwrap();
    let plates: Vec<(TileKey, MapObject)> = doc.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().filter(|o| o.file.contains("junction_")).map(move |o| (*k, o.clone()))).collect();
    assert_eq!(plates.len(), 1, "one junction");
    let (k, o) = &plates[0];
    let (abs, helpers) = plate_helpers(&content, &mut assets, &o.file).expect("its helpers");
    let pts = selection::helper_points(doc, *k, o.id, abs, &helpers);
    let arms: Vec<crate::junction::Arm> = selection::arms_of(doc, &pts).iter().filter_map(|a| selection::free_end_at(doc, a.pos.truncate())).map(|(ak, id, at_end)| crate::junction::Arm { key: ak, id, at_end }).collect();
    eprintln!("{} arms: {:?}", arms.len(), ed.junction_arms(*k, o.id));
    assert_eq!(arms.len(), 6, "six roads");
    let more = crate::junction::corner_room(doc, &mut assets, &arms, 30.0);
    assert!(more.iter().all(|m| *m < 0.1), "corners still too tight for their footways: {more:?}");
    let _ = std::fs::remove_dir_all(content);
}

/// Junctions of three to six roads at the angles people draw them (square, skewed, crowded):
/// each comes out as one plate with every road an arm of it and room round every corner for
/// its footway, also when the streets meet the road a few metres apart. The cases reported
/// one by one (#142, #152) as a sweep, so a fix for one
/// shape that breaks another shows.
#[test]
fn junctions_of_three_to_six_roads_come_out_whole() {
    let road = "Splines\\Marcel\\str_3spur_12m_Stresowstr2.sli";
    let Some(omsi) = crate::install::find_omsi_root(&Default::default()) else { return };
    let lib = Library::default();
    for (n, outs) in [&[(0.0, 0.0)][..], &[(0.0, 0.0), (180.0, 0.0)], &[(20.0, 0.0), (200.0, 0.0)], &[(330.0, 0.0), (30.0, 0.0)], &[(0.0, 0.0), (135.0, 0.0), (225.0, 0.0)], &[(40.0, 0.0), (140.0, 0.0), (220.0, 0.0), (320.0, 0.0)], &[(0.0, -4.0), (180.0, 4.0)], &[(0.0, 0.0), (180.0, 7.0)]].into_iter().enumerate() {
        let content = std::env::temp_dir().join(format!("om-sweep-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&content).unwrap();
        let mut assets = Assets::new(omsi.clone(), content.clone());
        for _ in 0..500 { if assets.spline(road).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        if assets.spline(road).is_none() { return }
        let mut doc = flat_map(1);
        doc.dir = content.join("maps").join("SWEEP");
        let mut ed = Editor::default();
        ed.content_dir = Some(content.clone());
        ed.open(doc);
        ed.set_tool(Tool::Roads);
        ed.road_type = Some(road.into());
        ed.snap_angle = false;
        let click = |ed: &mut Editor, a: &mut Assets, p: DVec2| {
            ed.cursor = Some(p.extend(0.0));
            ed.plan_road(a);
            ed.road_click(a, &lib);
            ed.tick(a, 0.0, false);
        };
        let settle = |ed: &mut Editor, a: &mut Assets| {
            for _ in 0..80 { a.poll(); ed.tick(a, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
        };
        let c = DVec2::new(150.0, 150.0);
        // (a road straight through first, west to east; then each street into its middle,
        // from the heading given (0 is north), or that many metres east or west of it)
        click(&mut ed, &mut assets, DVec2::new(30.0, 150.0));
        click(&mut ed, &mut assets, DVec2::new(270.0, 150.0));
        ed.right_click();
        settle(&mut ed, &mut assets);
        for (i, (out, dx)) in outs.iter().enumerate() {
            if i > 0 {
                for _ in 0..500 { assets.poll(); ed.tick(&mut assets, 0.0, false); if ed.plate_at(&mut assets, c).is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
            }
            let at = c + DVec2::new(*dx, 0.0);
            click(&mut ed, &mut assets, at + crate::roads::dir(*out) * 100.0);
            click(&mut ed, &mut assets, at);
            ed.right_click();
            settle(&mut ed, &mut assets);
        }
        let doc = ed.doc.as_ref().unwrap();
        let plates: Vec<(TileKey, MapObject)> = doc.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().filter(|o| o.file.contains("junction_")).map(move |o| (*k, o.clone()))).collect();
        assert_eq!(plates.len(), 1, "{outs:?}: one junction");
        let (k, o) = &plates[0];
        let (abs, helpers) = plate_helpers(&content, &mut assets, &o.file).expect("its helpers");
        let pts = selection::helper_points(doc, *k, o.id, abs, &helpers);
        let arms: Vec<crate::junction::Arm> = selection::arms_of(doc, &pts).iter().filter_map(|a| selection::free_end_at(doc, a.pos.truncate())).map(|(ak, id, at_end)| crate::junction::Arm { key: ak, id, at_end }).collect();
        assert_eq!(arms.len(), 2 + outs.len(), "{outs:?}: every road an arm");
        let more = crate::junction::corner_room(doc, &mut assets, &arms, 30.0);
        assert!(more.iter().all(|m| *m < 0.1), "{outs:?}: corners too tight for their footways: {more:?}");
        let _ = std::fs::remove_dir_all(content);
    }
}

/// A street drawn onto the road across just beside a junction, a little past its plate (the
/// street across is offset): the piece of road left between the two was too short to keep,
/// both junctions were left with two roads each, and both were made into curves (#152).
#[test]
fn a_road_meeting_the_road_just_past_a_junction_does_not_turn_it_into_curves() {
    let road = "Splines\\Marcel\\str_3spur_12m_Stresowstr2.sli";
    let Some(omsi) = crate::install::find_omsi_root(&Default::default()) else { return };
    let content = std::env::temp_dir().join(format!("om-tjnear-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut assets = Assets::new(omsi, content.clone());
    for _ in 0..500 { if assets.spline(road).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    if assets.spline(road).is_none() { return }
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("TJNEAR");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(road.into());
    ed.snap_angle = false;
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    let settle = |ed: &mut Editor, a: &mut Assets| {
        for _ in 0..50 { a.poll(); ed.tick(a, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    };
    click(&mut ed, &mut assets, 52.6, 150.0);
    click(&mut ed, &mut assets, 247.4, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 265.2);
    click(&mut ed, &mut assets, 150.0, 150.0);
    ed.right_click();
    settle(&mut ed, &mut assets);
    let centre = {
        let doc = ed.doc.as_ref().unwrap();
        let o = doc.tiles[&(0, 0)].tile.objects.iter().find(|o| o.file.contains("junction_")).expect("a junction");
        DVec2::new(o.pos[0], o.pos[1])
    };
    let r = {
        let mut r = None;
        for _ in 0..500 { assets.poll(); ed.tick(&mut assets, 0.0, false); r = ed.plate_at(&mut assets, centre).map(|p| p.2); if r.is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        r.expect("the plate")
    };
    // (r + 17.5 and r + 21: once two junctions with a few metres of road between them, a
    // junction cut off between two others)
    for dx in [r + 1.0, r + 4.0, r + 8.0, r + 17.5, r + 21.0, r + 40.0] {
        // (from the south, straight north, onto the road across just past the junction)
        click(&mut ed, &mut assets, centre.x + dx, centre.y - 90.0);
        click(&mut ed, &mut assets, centre.x + dx, centre.y);
        ed.right_click();
        settle(&mut ed, &mut assets);
        let doc = ed.doc.as_ref().unwrap();
        let plates: Vec<DVec2> = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).map(|o| DVec2::new(o.pos[0], o.pos[1])).collect();
        // (the road across still runs east and west: no piece of it turned north or south)
        let bent: Vec<(f64, f64, f64)> = doc.tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted && s.radius.abs() > 1e-6).map(|s| (s.pos[0], s.pos[1], s.radius)).collect();
        eprintln!("dx {dx:.1}: plates {plates:?}, curved pieces {bent:?}");
        assert!(bent.is_empty(), "dx {dx}: the junctions were made into curves: {bent:?}");
        assert!(!plates.is_empty(), "dx {dx}: no junction left");
        // (one junction of four roads, or, far enough apart, two of three: no road end
        // left loose round them; one plate for both meeting points reaches half the way
        // between them further each side)
        let reach = 2.0 * r + if plates.len() == 1 { dx * 0.5 } else { 0.0 };
        let ends = plates.iter().map(|p| crate::selection::tests::free_ends_near(doc, *p, reach)).sum::<usize>();
        assert_eq!(ends, 2 + 2 * plates.len(), "dx {dx}: {} junctions, {ends} road ends", plates.len());
        if plates.len() == 1 {
            assert!((plates[0].x - (centre.x + dx * 0.5)).abs() < 2.0, "dx {dx}: one junction between the two meeting points: {plates:?}");
        } else {
            // (two junctions: a proper piece of road between them)
            let (w, e) = (plates[0].x.min(plates[1].x), plates[0].x.max(plates[1].x));
            let between: f64 = doc.tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted && (s.heading - 90.0).abs() < 1.0 && s.pos[0] > w && s.pos[0] + s.length < e).map(|s| s.length).sum();
            assert!(between >= SHORTEST_BETWEEN_JUNCTIONS - 0.5, "dx {dx}: {between:.1} m of road between the two junctions");
        }
        ed.undo();
        settle(&mut ed, &mut assets);
    }
    // (and a street drawn on over the road across, just beside the junction: one junction
    // of five roads)
    for dx in [r + 2.0, r + 6.0] {
        click(&mut ed, &mut assets, centre.x + dx, centre.y - 90.0);
        click(&mut ed, &mut assets, centre.x + dx, centre.y + 60.0);
        ed.right_click();
        settle(&mut ed, &mut assets);
        let doc = ed.doc.as_ref().unwrap();
        let plates: Vec<DVec2> = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).map(|o| DVec2::new(o.pos[0], o.pos[1])).collect();
        let bent = doc.tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted && s.radius.abs() > 1e-6).count();
        let ends = plates.iter().map(|p| crate::selection::tests::free_ends_near(doc, *p, 2.0 * r)).sum::<usize>();
        eprintln!("across, dx {dx:.1}: plates {plates:?}, {bent} curved pieces, {ends} road ends");
        assert_eq!(bent, 0, "dx {dx}: the junctions were made into curves");
        assert_eq!((plates.len(), ends), (1, 5), "dx {dx}: one junction of five roads");
        ed.undo();
        settle(&mut ed, &mut assets);
    }
    let _ = std::fs::remove_dir_all(content);
}

/// A street drawn into a T junction's open side a few metres off its middle (the street
/// across is offset, as in many towns) runs in straight as an arm of its own, not bent
/// round to the junction's centre (#142).
#[test]
fn a_road_meeting_a_junction_off_its_middle_comes_in_straight() {
    let road = "Splines\\Marcel\\str_3spur_12m_Stresowstr2.sli";
    let Some(omsi) = crate::install::find_omsi_root(&Default::default()) else { return };
    let content = std::env::temp_dir().join(format!("om-tjoff-{}", std::process::id()));
    std::fs::create_dir_all(&content).unwrap();
    let mut assets = Assets::new(omsi, content.clone());
    for _ in 0..500 { if assets.spline(road).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    if assets.spline(road).is_none() { return }
    let mut doc = flat_map(1);
    doc.dir = content.join("maps").join("TJOFF");
    let mut ed = Editor::default();
    ed.content_dir = Some(content.clone());
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(road.into());
    ed.snap_angle = false;
    let lib = Library::default();
    let click = |ed: &mut Editor, a: &mut Assets, x: f64, y: f64| {
        ed.cursor = Some(DVec3::new(x, y, 0.0));
        ed.plan_road(a);
        ed.road_click(a, &lib);
        ed.tick(a, 0.0, false);
    };
    click(&mut ed, &mut assets, 52.6, 150.0);
    click(&mut ed, &mut assets, 247.4, 150.0);
    ed.right_click();
    click(&mut ed, &mut assets, 150.0, 265.2);
    click(&mut ed, &mut assets, 150.0, 150.0);
    ed.right_click();
    for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
    let centre = {
        let doc = ed.doc.as_ref().unwrap();
        let o = doc.tiles[&(0, 0)].tile.objects.iter().find(|o| o.file.contains("junction_")).expect("a junction");
        DVec2::new(o.pos[0], o.pos[1])
    };
    let r = {
        let mut r = None;
        for _ in 0..500 { assets.poll(); ed.tick(&mut assets, 0.0, false); r = ed.plate_at(&mut assets, centre).map(|p| p.2); if r.is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        r.expect("the plate")
    };
    eprintln!("plate at {centre:?} r {r}");
    for dx in [4.0, 7.0, 10.0] {
        // (from the south, straight north, aimed at the road across beside the junction)
        click(&mut ed, &mut assets, centre.x + dx, centre.y - 90.0);
        click(&mut ed, &mut assets, centre.x + dx, centre.y - 2.0);
        ed.right_click();
        for _ in 0..50 { assets.poll(); ed.tick(&mut assets, 0.0, false); std::thread::sleep(std::time::Duration::from_millis(10)); }
        let doc = ed.doc.as_ref().unwrap();
        let j = doc.tiles[&(0, 0)].tile.objects.iter().filter(|o| o.file.contains("junction_")).count();
        let ends = crate::selection::tests::free_ends_near(doc, centre, r + 15.0);
        // the new street: straight north all the way, where it was drawn
        let new: Vec<(f64, f64)> = doc.tiles[&(0, 0)].tile.splines.iter().filter(|s| !s.deleted && s.pos[1] < centre.y - 1.0).map(|s| (s.pos[0], s.heading)).collect();
        eprintln!("dx {dx}: {j} junctions, {ends} free ends, new street {new:?}");
        assert_eq!(j, 1, "one junction");
        assert_eq!(ends, 4, "a fourth arm");
        assert!(!new.is_empty());
        for (x, h) in new {
            assert!((x - (centre.x + dx)).abs() < 0.5, "drawn where it was aimed: x {x}");
            assert!(crate::roads::norm_deg(h).min(360.0 - crate::roads::norm_deg(h)) < 1.0, "straight north, not bent round: {h}");
        }
        ed.undo();
    }
    let _ = std::fs::remove_dir_all(content);
}

#[test]
fn a_switch_on_a_bending_track_is_joined_again_gently() {
    let rail = "Splines\\Ruede\\rail_concrete_01.sli";
    let Some(mut assets) = installed_spline(rail) else { return };
    let sw = crate::switches::object_for(rail, true);
    for s in [sw.clone(), crate::switches::object_for(rail, false)] { for _ in 0..500 { if assets.object(&s).is_some() { break; } assets.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); } }
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 3, 150.0, 30.0, 0.0, 200.0, 0, 0);
    { let sp = &mut doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines[0]; sp.file = rail.into(); sp.radius = -300.0; }
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Roads);
    ed.road_type = Some(rail.into());
    ed.inherit_type = false;
    let lib = Library::default();
    let c = omsi_geometry::SplineCurve::from_map(ed.doc.as_ref().unwrap().spline((0,0),3).unwrap(), DVec2::ZERO);
    let p = c.point_at(80.0);
    ed.cursor = Some(p);
    ed.plan_road(&mut assets);
    ed.road_click(&mut assets, &lib);
    ed.cursor = Some(DVec3::new(p.x + 20.0, p.y + 60.0, 0.0));
    ed.plan_road(&mut assets);
    ed.road_click(&mut assets, &lib);
    let doc = ed.doc.as_ref().unwrap();
    let t = &doc.tiles[&(0, 0)].tile;
    let o = t.objects.iter().find(|o| o.file.contains("EW190_R")).expect("a switch");
    // the main track goes on from the straight heel, tangent, and bends back to its own
    // curve no tighter than a track should
    let model = assets.object(&o.file).unwrap();
    let shape = crate::switches::Shape::of(&model).unwrap();
    let (heel, hh) = shape.world(shape.straight, DVec3::new(o.pos[0], o.pos[1], 0.0), o.rot[0]);
    let first = t.splines.iter().find(|s| (DVec2::new(s.pos[0], s.pos[1]) - heel.truncate()).length() < 0.05).expect("a track from the heel");
    assert!((roads::norm_deg(first.heading - hh + 180.0) - 180.0).abs() < 0.1);
    let mut cur = first.clone();
    for _ in 0..8 {
        assert!(cur.radius == 0.0 || cur.radius.abs() >= 100.0, "{}", cur.radius);
        let Some(n) = doc.spline((0, 0), cur.next_id) else { break };
        if (n.radius + 300.0).abs() < 1e-6 {
            break;
        }
        cur = n.clone();
    }
}

/// A measurement, not a check: what a frame costs with a whole big map selected, and what
/// a grab of it costs as the pointer goes (`cargo test what_a_big_selection_costs --
/// --ignored --nocapture`). Selecting everything is what a map of 485 tiles answers
/// slowly with: the parts timed here are the ones that must not look at the map's size
/// for every thing selected.
#[test]
#[ignore]
fn what_a_big_selection_costs() {
    let _map = crate::doc::one_map();
    let Some(omsi) = crate::install::find_omsi_root(&crate::install::Prefs::default()) else {
        eprintln!("no OMSI 2 installation: skipped");
        return;
    };
    let mut cfg = omsi.join("maps").join("NT_merged_v2").join("global.cfg");
    if !cfg.is_file() {
        cfg = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("world").join("NT_merged_v2").join("global.cfg");
    }
    if !cfg.is_file() {
        eprintln!("no NT_merged_v2: skipped");
        return;
    }
    let roots = crate::install::Roots { omsi: omsi.clone(), content: std::env::temp_dir().join("openmapper-pick-content") };
    let doc = crate::doc::Document::load(&roots, &cfg, |_| {}).unwrap();
    let mut assets = Assets::new(omsi, roots.content);
    let mut ed = Editor::default();
    ed.open(doc);
    ed.set_tool(Tool::Select);
    let now = || std::time::Instant::now();
    let t = now();
    ed.select_all();
    eprintln!("\nselect all: {} things in {:?}", ed.also.len() + 1, t.elapsed());
    let t = now();
    let s = ed.selection();
    eprintln!("the selection read: {} in {:?}", s.len(), t.elapsed());
    // (the middle of the map, high enough to see a good part of it)
    let (mut lo, mut hi) = (DVec2::new(f64::MAX, f64::MAX), DVec2::new(f64::MIN, f64::MIN));
    for k in ed.doc.as_ref().unwrap().tiles.keys() {
        let o = crate::doc::tile_origin(*k);
        lo = DVec2::new(lo.x.min(o.x), lo.y.min(o.y));
        hi = DVec2::new(hi.x.max(o.x), hi.y.max(o.y));
    }
    let mut cam = crate::camera::Camera::default();
    cam.target = ((lo + hi) * 0.5).extend(0.0);
    cam.distance = 900.0;
    let t = now();
    let x = ed.extras(&cam, &mut assets);
    eprintln!("extras: {:?} ({} overlay, {} ghosts)", t.elapsed(), x.overlay.len(), x.ghosts.len());
    // (which part of it: the selection read, the records looked up one by one, the paths)
    {
        let t = now();
        let s = ed.selection();
        let _more: std::collections::HashSet<Sel> = s.iter().skip(1).copied().collect();
        eprintln!("  the picked set built: {:?}", t.elapsed());
        let doc = ed.doc.as_ref().unwrap();
        let t = now();
        let mut n = 0;
        for s in &s {
            if let Sel::Spline(k, id) = *s {
                if doc.spline(k, id).is_some() {
                    n += 1;
                }
            }
        }
        eprintln!("  a spline looked up for each ({n}): {:?}", t.elapsed());
        let t = now();
        let mut n = 0;
        for s in &s {
            if let Sel::Object(k, id) = *s {
                if doc.object(k, id).is_some() {
                    n += 1;
                }
            }
        }
        eprintln!("  an object looked up for each ({n}): {:?}", t.elapsed());
        let t = now();
        let mut x2 = FrameExtras::default();
        ed.selection_extras(&mut x2, &cam, 1.0, &mut assets);
        eprintln!("  the selection's own extras: {:?}", t.elapsed());
    }
    ed.cursor = Some(cam.target);
    let t = now();
    ed.grab_begin((100.0, 100.0));
    eprintln!("grab begin: {:?}", t.elapsed());
    for i in 1..4 {
        let t = now();
        ed.grab_follow(cam.target + DVec3::new(i as f64, 0.0, 0.0), (100.0 + i as f32, 100.0));
        eprintln!("grab follow {i}: {:?}", t.elapsed());
    }
    ed.grab_cancel();
    // (a chain: one road's pieces, which is what a drag of a road carries)
    let chain: Vec<Sel> = {
        let doc = ed.doc.as_ref().unwrap();
        let (k, t) = doc.tiles.iter().find(|(_, t)| t.tile.splines.len() > 40).unwrap();
        let mut id = t.tile.splines.iter().find(|s| !s.deleted).unwrap().id;
        let mut v = Vec::new();
        while v.len() < 40 {
            let Some(sp) = doc.spline(*k, id) else { break };
            v.push(Sel::Spline(*k, id));
            if sp.next_id == 0 || v.iter().any(|s| *s == Sel::Spline(*k, sp.next_id)) {
                break;
            }
            id = sp.next_id;
        }
        v
    };
    eprintln!("a chain of {} pieces", chain.len());
    ed.set_selection(chain);
    let t = now();
    ed.grab_begin((100.0, 100.0));
    eprintln!("grab begin (chain): {:?}", t.elapsed());
    for i in 1..4 {
        let t = now();
        ed.grab_follow(cam.target + DVec3::new(i as f64, 0.0, 0.0), (100.0 + i as f32, 100.0));
        eprintln!("grab follow (chain) {i}: {:?}", t.elapsed());
    }
    ed.grab_cancel();
}

#[test]
fn vertex_and_edge_snap_hit_a_spline_profile() {
    let mut doc = flat_map(1);
    add_spline(&mut doc, (0, 0), 7, 100.0, 100.0, 0.0, 40.0, 0, 0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));
    let model = crate::assets::SplineModel {
        def: omsi_scenery::Spline {
            profiles: vec![omsi_scenery::SplineProfile {
                points: vec![
                    omsi_scenery::SplineProfilePoint { x: -2.0, z: 0.0, ..Default::default() },
                    omsi_scenery::SplineProfilePoint { x: 2.0, z: 1.0, ..Default::default() },
                ],
                ..Default::default()
            }],
            ..Default::default()
        },
        materials: Vec::new(),
        half_width: 2.0,
    };
    assets.splines.insert("splines/road.sli".into(), crate::assets::Slot::Ready(std::sync::Arc::new(model)));
    // heading 0 runs north: the right profile point at 20 m is (102, 120, 1)
    let vertex = DVec3::new(102.0, 120.0, 1.0);
    let eye = vertex + DVec3::new(0.15, 0.0, 30.0);
    let dir = (vertex - eye).normalize();
    let hit = ed.vertex_at_ray(&mut assets, eye, dir, None, Some(DVec3::ZERO)).expect("a spline vertex");
    assert!((hit - vertex).length() < 0.4, "snaps to the profile vertex, got {hit}");
    // midway between stations the aim meets the edge, not only a vertex
    let on_edge = DVec3::new(102.0, 115.0, 1.0);
    let eye = on_edge + DVec3::new(0.0, 0.0, 25.0);
    let dir = (on_edge - eye).normalize();
    let (edge, at) = ed.edge_at_ray(&mut assets, eye, dir, None, true).expect("a spline edge");
    assert!((at - on_edge).length() < 0.4, "the hit lies on the edge, got {at}");
    assert!((edge[0].x - 102.0).abs() < 0.05 && (edge[1].x - 102.0).abs() < 0.05, "the edge is the profile's, got {edge:?}");
}

#[test]
fn test_vertex_to_vertex_snap() {
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    add_object(&mut doc, (0, 0), 2, 120.0, 150.0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));

    // Select object 1
    ed.select(Some(Sel::Object((0, 0), 1)));
    assert_eq!(ed.free_selected(), vec![((0, 0), 1)]);

    // Start vertex snapping
    ed.start_vertex_snap();
    assert!(ed.vertex_snap.is_some());
    assert_eq!(ed.vertex_snap.as_ref().unwrap().stage, VertexSnapStage::PickSource);

    // Advance to PickTarget with source vertex at (100.0, 100.0, 0.0)
    let source = DVec3::new(100.0, 100.0, 0.0);
    ed.vertex_snap.as_mut().unwrap().hover = Some(source);
    let lib = crate::library::Library::default();
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.vertex_snap.as_ref().unwrap().stage, VertexSnapStage::PickTarget { source });

    // Hover over target vertex at (120.0, 150.0, 5.0) and click
    let target = DVec3::new(120.0, 150.0, 5.0);
    ed.vertex_snap.as_mut().unwrap().hover = Some(target);
    ed.left_press(&mut assets, &lib, false);

    // In 2-point orient snap, point 1 translates the object and enters PickSource2
    assert!(matches!(ed.vertex_snap.as_ref().unwrap().stage, VertexSnapStage::PickSource2 { anchor } if anchor == target));

    // Pressing Esc / cancel finishes translation
    ed.cancel_vertex_snap();
    assert!(ed.vertex_snap.is_none());

    // Check object 1 position moved by (20.0, 50.0, 5.0)
    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (120.0, 150.0));
    assert!((o.pos[2] - 5.0).abs() < 1e-4);

    // Test Undo
    ed.undo();
    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (100.0, 100.0));
    assert!((o.pos[2] - 0.0).abs() < 1e-4);

    // Test full 2-point orient alignment (translation + rotation)
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.start_vertex_snap();
    ed.vertex_snap.as_mut().unwrap().hover = Some(source);
    ed.left_press(&mut assets, &lib, false);
    ed.vertex_snap.as_mut().unwrap().hover = Some(target);
    ed.left_press(&mut assets, &lib, false);
    // Now at PickSource2 with anchor = target (120, 150, 5)
    // Pick 2nd point on object east of anchor: (130, 150, 5) -> baseline vector (10, 0)
    let src2 = DVec3::new(130.0, 150.0, 5.0);
    ed.vertex_snap.as_mut().unwrap().hover = Some(src2);
    ed.left_press(&mut assets, &lib, false);
    assert!(matches!(ed.vertex_snap.as_ref().unwrap().stage, VertexSnapStage::PickTarget2 { anchor, source2 } if anchor == target && source2 == src2));

    // Pick target 2 north of anchor: (120, 160, 5) -> target vector (0, 10)
    let tgt2 = DVec3::new(120.0, 160.0, 5.0);
    ed.vertex_snap.as_mut().unwrap().hover = Some(tgt2);
    ed.left_press(&mut assets, &lib, false);
    // Snapping and orientation alignment completed
    assert!(ed.vertex_snap.is_none());

    // Check object rotated around pivot
    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    // Baseline heading (10, 0) is 90 deg. Target heading (0, 10) is 0 deg.
    // Difference is -90 deg (270 deg). Heading should change by 270 deg.
    assert!((o.rot[0] - 270.0).abs() < 1e-3 || (o.rot[0] + 90.0).abs() < 1e-3);

    // Test Shift (horizontal only snapping)
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.start_vertex_snap();
    let o_pos = ed.doc.as_ref().unwrap().object((0, 0), 1).unwrap().pos;
    let cur_source = DVec3::from(o_pos);
    ed.vertex_snap.as_mut().unwrap().hover = Some(cur_source);
    ed.left_press(&mut assets, &lib, false);
    let tgt3 = DVec3::new(200.0, 200.0, 50.0);
    ed.vertex_snap.as_mut().unwrap().hover = Some(tgt3);
    // Press with shift = true
    ed.left_press(&mut assets, &lib, true);
    ed.cancel_vertex_snap();
    assert!(ed.vertex_snap.is_none());

    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (200.0, 200.0));
    // Z should remain same because shift keeps horizontal only
    assert!((o.pos[2] - cur_source.z).abs() < 1e-4);
}

#[test]
fn test_edge_to_edge_snap() {
    let mut doc = flat_map(1);
    add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
    add_object(&mut doc, (0, 0), 2, 150.0, 200.0);
    let mut ed = Editor::default();
    ed.open(doc);
    let mut assets = Assets::new(std::env::temp_dir().join("openmapper-no-omsi"), std::env::temp_dir().join("openmapper-no-content"));

    // Select object 1
    ed.select(Some(Sel::Object((0, 0), 1)));
    assert_eq!(ed.free_selected(), vec![((0, 0), 1)]);

    // Start edge snapping
    ed.start_edge_snap();
    assert!(ed.edge_snap.is_some());
    assert_eq!(ed.edge_snap.as_ref().unwrap().stage, EdgeSnapStage::PickSource);

    // Pick source edge: (100.0, 100.0, 0.0) -> (110.0, 100.0, 0.0) (heading 90 deg)
    let src_edge = [DVec3::new(100.0, 100.0, 0.0), DVec3::new(110.0, 100.0, 0.0)];
    ed.edge_snap.as_mut().unwrap().hover = Some((src_edge, DVec3::new(102.0, 100.0, 0.0)));
    let lib = crate::library::Library::default();
    ed.left_press(&mut assets, &lib, false);
    assert_eq!(ed.edge_snap.as_ref().unwrap().stage, EdgeSnapStage::PickTarget { source: src_edge });

    // Hover over target edge: (150.0, 200.0, 4.0) -> (150.0, 210.0, 4.0) (heading 0 deg)
    let tgt_edge = [DVec3::new(150.0, 200.0, 4.0), DVec3::new(150.0, 210.0, 4.0)];
    ed.edge_snap.as_mut().unwrap().hover = Some((tgt_edge, DVec3::new(150.0, 200.2, 4.0)));
    ed.left_press(&mut assets, &lib, false);

    // Edge snap completed
    assert!(ed.edge_snap.is_none());

    // Check object 1 moved to target and rotated -90 deg (270 deg)
    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (150.0, 200.0));
    assert!((o.pos[2] - 4.0).abs() < 1e-4);
    assert!((o.rot[0] - 270.0).abs() < 1e-4);

    // Test Undo
    ed.undo();
    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (100.0, 100.0));
    assert!((o.pos[2] - 0.0).abs() < 1e-4);
    assert!((o.rot[0] - 0.0).abs() < 1e-4);

    // Test Shift (horizontal only snapping)
    ed.select(Some(Sel::Object((0, 0), 1)));
    ed.start_edge_snap();
    ed.edge_snap.as_mut().unwrap().hover = Some((src_edge, DVec3::new(102.0, 100.0, 0.0)));
    ed.left_press(&mut assets, &lib, false);
    ed.edge_snap.as_mut().unwrap().hover = Some((tgt_edge, DVec3::new(150.0, 200.2, 4.0)));
    // Press with shift = true
    ed.left_press(&mut assets, &lib, true);
    assert!(ed.edge_snap.is_none());

    let d = ed.doc.as_ref().unwrap();
    let o = d.object((0, 0), 1).unwrap();
    assert_eq!((o.pos[0].round(), o.pos[1].round()), (150.0, 200.0));
    // Z should remain 0 because shift keeps horizontal only
    assert!((o.pos[2] - 0.0).abs() < 1e-4);
    assert!((o.rot[0] - 270.0).abs() < 1e-4);
}
