use super::*;

/// Turning the view swings the point looked at and leaves the eye. The tiles stay round
/// the eye: the ones under the camera must not drop because the aim moved.
#[test]
fn turning_the_view_keeps_the_tiles_under_the_camera() {
    let doc = crate::selection::tests::flat_map(12);
    let mut cam = Camera::default();
    // looking steeply down: the eye stands on tile (2, 0), the point looked at is there too
    cam.jump_to(DVec3::new(750.0, 150.0, 0.0), 80.0);
    cam.pitch = 75.0;
    cam.yaw = 15.0;
    cam.snap();
    let eye_tile = crate::doc::tile_of(cam.wanted_eye().truncate());
    assert_eq!(eye_tile, (2, 0), "the camera stands on tile (2, 0)");
    let mut at = None;
    let first = stream_window(&doc, true, 4, &mut at, &cam, None).expect("a window");
    let set = first.0.expect("streaming a large map");
    assert!(set.contains(&eye_tile), "the tile under the camera is loaded: {eye_tile:?} not in {set:?}");
    for _ in 0..40 {
        cam.look_pixels(30.0, -8.0);
    }
    assert_eq!(crate::doc::tile_of(cam.wanted_eye().truncate()), eye_tile, "turning leaves the camera where it stands");
    assert!(stream_window(&doc, true, 4, &mut at, &cam, Some(first.1)).is_none(), "turning does not load another window");
}

/// A green end gathered on the map is handed to the paths in the object's frame: where it
/// is and the way it runs both turned back. Taken as it stands (the map's frame), a joint
/// is millions of metres from the paths, and the join made from it lands out there.
#[test]
fn a_map_joint_is_written_in_the_objects_frame() {
    let world = DVec3::new(1200.0, -3400.0, 5.0);
    let yaw = 37.0f64;
    let m = crate::render::object_matrix(DVec3::ZERO, [yaw, 0.0, 0.0]);
    // (an end 10 m ahead of the object, running along its own way)
    let local = DVec3::new(0.0, 10.0, 1.5);
    let at = world + m.transform_point3(local.as_vec3()).as_dvec3();
    let map_joint = crate::crossing_edit::Joint { pos: at, heading: yaw, slope: 0.02, flow: 1, dir: 0, travel: 0.0, geom: 0.0, kind: 0 };
    let j = joint_in_object(map_joint, world, &m);
    assert!((j.pos.truncate() - local.truncate()).length() < 1e-3, "it is written where the path has it: {:?} vs {local:?}", j.pos);
    assert!(j.heading.abs() < 0.05 || (j.heading - 360.0).abs() < 0.05, "and the way it runs is the object's: {}", j.heading);
    assert_eq!((j.slope, j.flow), (0.02, 1), "the rise and the traffic direction come through");
    // (what a joint left in the map's frame would be: a join of millions of metres)
    assert!(map_joint.pos.truncate().length() > 1000.0);
}

/// A green circle is drawn at the map's point but hands over the joint in the object's
/// frame, unconverted: converting it twice puts it millions of metres out (and `FAR_JOIN`
/// then refuses the click, so the circle answers nothing at all).
#[test]
fn a_green_circle_keeps_its_joint_in_the_objects_frame() {
    let world = DVec3::new(1200.0, -3400.0, 5.0);
    let yaw = 37.0f64;
    let m = crate::render::object_matrix(DVec3::ZERO, [yaw, 0.0, 0.0]);
    let local = DVec3::new(2.0, 9.0, 1.5);
    let j = crate::crossing_edit::Joint { pos: local, heading: 12.0, slope: 0.02, flow: 1, dir: 0, travel: 0.0, geom: 0.0, kind: 0 };
    let drawn = nearby_on_map(&[j], world, &m);
    assert_eq!(drawn.len(), 1);
    let (at, back) = drawn[0];
    // (the dot is where the object has the end, in the world)
    let want = world + m.transform_point3(local.as_vec3()).as_dvec3();
    assert!((at - want).length() < 1e-6, "the dot is on the map: {at:?} vs {want:?}");
    // (the joint comes through as it went in - nothing converted it)
    assert_eq!(back.pos, local, "the joint stays in the object's frame");
    assert_eq!((back.heading, back.slope, back.flow), (12.0, 0.02, 1));
    // (and it is near its own path, so `FAR_JOIN` has nothing to refuse)
    assert!(back.pos.truncate().length() < 10_000.0);
}

/// The 3D snap is judged where the circles are drawn, not at the bare points: a path's own
/// end is drawn 0.40 m above it and a lane's joint 0.55 m above it, which at a low camera is
/// more than the 16 px reach - so a cursor sitting on a circle found nothing when the snap
/// was judged on the bare point. (`crossing_snap_end` needs the whole running app - camera,
/// loaded map and assets - so this checks the projection it compares against, with a camera
/// of its own: the lift is exactly what the fix changed and the reach is a plain comparison.)
#[test]
fn a_snap_is_judged_where_its_circle_is_drawn() {
    let world = DVec3::new(1200.0, -3400.0, 5.0);
    let yaw = 37.0f64;
    let m = crate::render::object_matrix(DVec3::ZERO, [yaw, 0.0, 0.0]);
    let local = DVec3::new(2.0, 9.0, 1.5);
    let at = world + m.transform_point3(local.as_vec3()).as_dvec3();
    // (a low camera: the angle the fix is for)
    let mut cam = Camera::default();
    cam.target = at;
    cam.yaw = 40.0;
    cam.pitch = 8.0;
    cam.distance = 12.0;
    cam.snap();
    let (w, h) = (1200.0f32, 800.0f32);
    let p = |q: DVec3| cam.project(q, w, h).expect("the crossing is in front of the eye");
    let apart = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    // (the bare end is further from its own circle than the reach the snap works at)
    let own = apart(p(at), p(at + DVec3::Z * 0.40));
    assert!(own > 16.0, "the drawn circle is {own} px above the bare point: judging the bare point misses it");
    // (a lane's circle, 0.55 m up, is further still: that is the green one that never
    // answered)
    let lane = apart(p(at), p(at + DVec3::Z * 0.55));
    assert!(lane > own && lane > 16.0, "the lane's circle is {lane} px above its joint");
}

#[test]
fn map_picture_is_omsi_sized() {
    let dir = std::env::temp_dir().join(format!("openmapper-picture-{}", std::process::id()));
    let path = dir.join("picture.jpg");
    let img = image::RgbaImage::from_pixel(1600, 900, image::Rgba([40, 120, 60, 255]));
    super::save_map_picture(img, [200, 50, 1200, 800], &path).unwrap();
    let back = image::open(&path).unwrap();
    assert_eq!((back.width(), back.height()), (370, 280));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_map_is_copied_under_a_new_name_and_moved_to_the_bin() {
    let roots = crate::doc::tests::scratch("copymap");
    let mut doc = crate::doc::tests::sample_map(&roots);
    crate::doc::save(&mut doc).unwrap();
    let cfg = doc.dir.join("global.cfg");
    let copy = copy_map(&roots, &cfg).unwrap();
    assert!(copy.parent().unwrap().ends_with(format!("Roundtrip {}", tr("copy", "копия"))));
    let back = Document::load(&roots, &copy, |_| {}).unwrap();
    assert_eq!(back.tiles.len(), doc.tiles.len());
    assert!(back.global.friendly_name.ends_with(&format!("({})", tr("copy", "копия"))));
    // a second copy takes the next free name
    let again = copy_map(&roots, &cfg).unwrap();
    assert_ne!(again, copy);
    bin_map(&roots.content, &copy).unwrap();
    assert!(!copy.exists());
    assert!(roots.content.join("openMapper").join("bin").join("maps").join(copy.parent().unwrap().file_name().unwrap()).join("global.cfg").is_file());
    // never a map outside the content folder
    assert!(bin_map(&roots.content.join("maps"), &roots.omsi.join("maps").join("x").join("global.cfg")).is_err());
    let _ = std::fs::remove_dir_all(&roots.content);
}

/// Every end of this crossing is drawn, however far it sits. A neighbour is kept when it
/// is near the view, and one past the reach is not.
#[test]
fn nearby_circles_keep_the_near_ones_and_a_neighbour() {
    let j = |x: f64| crate::crossing_edit::Joint { pos: DVec3::new(x, 0.0, 0.0), heading: 0.0, slope: 0.0, flow: 0, dir: 0, travel: 0.0, geom: 0.0, kind: 0 };
    let near = j(0.0);
    let far = j(500.0);
    let neighbour = j(10.0);
    let far_neighbour = j(400.0);
    let items = vec![(near.pos, near), (far.pos, far), (neighbour.pos, neighbour), (far_neighbour.pos, far_neighbour)];
    let kept = cull_nearby(items, 2, DVec2::ZERO, 80.0, 4);
    let xs: Vec<f64> = kept.iter().map(|(_, q)| q.pos.x).collect();
    assert!(xs.contains(&0.0), "the near own end stays");
    assert!(xs.contains(&500.0), "an own end stays even when it is far from the view");
    assert!(xs.contains(&10.0), "the neighbour stays");
    assert!(!xs.contains(&400.0), "a neighbour outside the view is not drawn");
}
