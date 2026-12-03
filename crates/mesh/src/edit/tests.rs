use super::*;
use crate::primitives::Primitive;

type Op<'a> = Box<dyn Fn(&mut Mesh) -> Selection + 'a>;
type Edit = dyn Fn(&mut Mesh);

fn cube() -> Mesh {
    Primitive::Cube { size: Vec3::ONE }.build()
}

fn grid(n: u32) -> Mesh {
    Primitive::Grid { size: Vec2::splat(n as f32), x_div: n, y_div: n }.build()
}

fn volume(m: &Mesh) -> f32 {
    let t = m.triangles(30.0);
    t.indices.chunks(3).map(|c| t.positions[c[0] as usize].dot(t.positions[c[1] as usize].cross(t.positions[c[2] as usize]))).sum::<f32>() / 6.0
}

/// Closed, valid, every face agreeing with its neighbours (each edge run once each way).
fn sound(m: &Mesh) -> bool {
    let mut runs: HashMap<(u32, u32), i32> = HashMap::new();
    for f in &m.faces {
        for e in f.edges() {
            *runs.entry(e).or_default() += 1;
        }
    }
    m.is_valid() && m.is_closed() && runs.iter().all(|(&(a, b), &k)| k == 1 && runs.get(&(b, a)) == Some(&1))
}

/// Valid, and no edge run twice the same way.
fn consistent(m: &Mesh) -> bool {
    let mut seen = HashSet::new();
    m.is_valid() && m.faces.iter().all(|f| f.edges().all(|e| seen.insert(e)))
}

fn face_where(m: &Mesh, test: impl Fn(Vec3, Vec3) -> bool) -> usize {
    (0..m.faces.len()).find(|&f| test(m.face_center(f), m.face_normal(f))).unwrap()
}

fn top(m: &Mesh) -> usize {
    face_where(m, |_, n| n.z > 0.99)
}

fn verts_where(m: &Mesh, test: impl Fn(Vec3) -> bool) -> Vec<u32> {
    (0..m.positions.len() as u32).filter(|&v| test(m.positions[v as usize])).collect()
}

#[test]
fn selections_follow_each_other() {
    let m = cube();
    let t = top(&m);
    let s = Selection::from_faces(&m, [t]);
    assert_eq!((s.verts.len(), s.edges.len(), s.faces.len()), (4, 4, 1));
    assert_eq!(Selection::from_verts(&m, s.verts.clone()), s);
    assert_eq!(Selection::from_edges(&m, s.edges.clone()), s);
    let all = Selection::all(&m);
    assert_eq!((all.verts.len(), all.edges.len(), all.faces.len()), (8, 12, 6));
    let mut s = Selection::default();
    s.toggle_face(&m, t);
    assert_eq!(s.faces.len(), 1);
    s.toggle_face(&m, t);
    assert!(s.is_empty());
    let e = m.edges()[0];
    s.toggle_edge(&m, e);
    assert_eq!(s.vertices(), vec![e.0, e.1]);
    s.toggle_vert(&m, e.0);
    assert!(s.edges.is_empty());
    let odd = Selection { verts: [99].into(), edges: [(0, 99)].into(), faces: [42].into() };
    assert!(Selection::from_verts(&m, odd.verts.clone()).is_empty());
    assert!(kept(&m, &odd).is_empty());
}

#[test]
fn linked_more_less_and_invert() {
    let mut m = cube();
    let mut b = cube();
    b.transform(Mat4::from_translation(Vec3::X * 3.0));
    m.append(&b, 0);
    let s = select_linked(&m, &Selection::from_verts(&m, [0]));
    assert_eq!((s.verts.len(), s.faces.len()), (8, 6));
    assert!(s.verts.iter().all(|&v| v < 8));
    let g = grid(4);
    let centre = verts_where(&g, |p| p.length() < 1e-4);
    let more = select_more(&g, &Selection::from_verts(&g, centre.clone()));
    assert_eq!((more.verts.len(), more.faces.len()), (9, 4));
    let less = select_less(&g, &more);
    assert_eq!(less.vertices(), centre);
    let inv = invert(&g, &more, SelectMode::Face);
    assert_eq!(inv.faces.len(), 12);
    let inv = invert(&g, &more, SelectMode::Vertex);
    assert_eq!(inv.verts.len(), 25 - 9);
}

#[test]
fn edge_loops_and_rings_on_a_grid() {
    let g = grid(4);
    let at = |x: f32, y: f32| verts_where(&g, |p| (p.x - x).abs() < 1e-4 && (p.y - y).abs() < 1e-4)[0];
    // a line across the middle: four edges from side to side
    let l = edge_loop(&g, (at(0.0, 0.0), at(1.0, 0.0)));
    assert_eq!(l.edges.len(), 4);
    assert!(l.verts.iter().all(|&v| g.positions[v as usize].y.abs() < 1e-4));
    // a boundary edge follows the whole boundary
    let l = edge_loop(&g, (at(-2.0, -2.0), at(-1.0, -2.0)));
    assert_eq!(l.edges.len(), 16);
    // the ring through a middle edge: the edges parallel to it up the column of quads
    let r = edge_ring(&g, (at(0.0, 0.0), at(1.0, 0.0)));
    assert_eq!(r.edges.len(), 5);
    assert!(r.edges.iter().all(|&(a, b)| (g.positions[a as usize].y - g.positions[b as usize].y).abs() < 1e-4));
}

#[test]
fn a_loop_cut_round_a_cylinder_is_a_loop() {
    let mut m = Primitive::Cylinder { radius: 1.0, height: 2.0, segments: 16 }.build();
    let up = m.edges().into_iter().find(|&(a, b)| (m.positions[a as usize].z - m.positions[b as usize].z).abs() > 1.0).unwrap();
    let s = loop_cut(&mut m, up, 1, 0.0);
    assert_eq!(s.edges.len(), 16);
    assert!(sound(&m));
    assert!((volume(&m) - volume(&Primitive::Cylinder { radius: 1.0, height: 2.0, segments: 16 }.build())).abs() < 1e-4);
    let e = *s.edges.iter().next().unwrap();
    let l = edge_loop(&m, e);
    assert_eq!(l.edges.len(), 16);
    assert!(l.verts.iter().all(|&v| (m.positions[v as usize].z - 1.0).abs() < 1e-4));
    // the ring up across the two side quads stops at the caps
    let ring = edge_ring(&m, e);
    assert_eq!(ring.edges.len(), 3);
}

#[test]
fn similar_material_and_path() {
    let mut m = cube();
    let t = top(&m);
    m.faces[t].material = 3;
    assert_eq!(select_by_material(&m, 3).faces, BTreeSet::from([t]));
    let s = select_similar_normal(&m, &Selection::from_faces(&m, [t]), 10.0);
    assert_eq!(s.faces.len(), 1);
    assert_eq!(select_similar_normal(&m, &Selection::from_faces(&m, [t]), 91.0).faces.len(), 5);
    let g = grid(4);
    let a = verts_where(&g, |p| (p - Vec3::new(-2.0, -2.0, 0.0)).length() < 1e-4)[0];
    let b = verts_where(&g, |p| (p - Vec3::new(2.0, -2.0, 0.0)).length() < 1e-4)[0];
    let p = shortest_path(&g, a, b);
    assert_eq!((p.verts.len(), p.edges.len()), (5, 4));
    assert_eq!(shortest_path(&g, a, 999), Selection::default());
}

#[test]
fn extruding_a_cube_top_by_one_doubles_it() {
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    let s = extrude(&mut m, &sel, SelectMode::Face);
    assert_eq!(m.faces.len(), 10);
    assert_eq!(s.faces.len(), 1);
    assert!(sound(&m));
    transform_selection(&mut m, &s, Mat4::from_translation(Vec3::Z));
    assert!((volume(&m) - 2.0).abs() < 1e-5);
    assert!(sound(&m));
    let mut n = cube();
    let sel = Selection::from_faces(&n, [top(&n)]);
    let s = extrude_along_normals(&mut n, &sel, 1.0);
    assert!((volume(&n) - 2.0).abs() < 1e-5 && sound(&n));
    assert!((selection_center(&n, &s).unwrap().z - 2.0).abs() < 1e-5);
    // the walls' UVs are a metre square each
    let wall = face_where(&n, |c, nn| nn.y < -0.99 && c.z > 1.0);
    let uv = &n.faces[wall].uvs;
    let span = uv.iter().fold(Vec2::ZERO, |a, b| a.max(*b)) - uv.iter().fold(Vec2::splat(9.0), |a, b| a.min(*b));
    assert!((span - Vec2::ONE).length() < 1e-4);
}

#[test]
fn extruding_a_lone_plane_makes_a_box_and_regions_stay_one() {
    let mut m = Primitive::Plane { size: Vec2::ONE }.build();
    let sel = Selection::all(&m);
    let s = extrude_along_normals(&mut m, &sel, 1.0);
    assert_eq!(m.faces.len(), 6);
    assert!(sound(&m));
    assert!((volume(&m) - 1.0).abs() < 1e-5);
    assert_eq!(s.faces.len(), 1);
    // two neighbouring faces of a grid extrude as one region: 6 walls, 2 caps
    let mut g = grid(2);
    let s = Selection::from_faces(&g, [0, 1]);
    let out = extrude(&mut g, &s, SelectMode::Face);
    assert_eq!(g.faces.len(), 4 - 2 + 6 + 2);
    assert_eq!(out.faces.len(), 2);
    assert!(consistent(&g));
}

#[test]
fn edge_and_individual_extrusions() {
    let mut m = Primitive::Plane { size: Vec2::ONE }.build();
    let e = m.edges()[0];
    let sel = Selection::from_edges(&m, [e]);
    let s = extrude(&mut m, &sel, SelectMode::Edge);
    assert_eq!(m.faces.len(), 2);
    assert_eq!(s.edges.len(), 1);
    assert!(consistent(&m));
    // vertices: only a boundary chain extrudes; a lone vertex stays
    let mut g = grid(2);
    let before = g.faces.len();
    let sel = Selection::from_verts(&g, [0]);
    let s = extrude(&mut g, &sel, SelectMode::Vertex);
    assert_eq!((g.faces.len(), s.vertices()), (before, vec![0]));
    let sel = Selection::from_verts(&g, [0, 1, 2]);
    let s = extrude(&mut g, &sel, SelectMode::Vertex);
    assert_eq!((g.faces.len(), s.edges.len()), (before + 2, 2));
    assert!(consistent(&g));
    // two faces of a cube each pushed out half a metre
    let mut c = cube();
    let front = face_where(&c, |_, n| n.y < -0.99);
    let sel = Selection::from_faces(&c, [top(&c), front]);
    let s = extrude_individual(&mut c, &sel, 0.5);
    assert_eq!(s.faces.len(), 2);
    assert!(sound(&c));
    assert!((volume(&c) - 2.0).abs() < 1e-5);
}

#[test]
fn inset_makes_a_ring_inside() {
    let mut m = Primitive::Plane { size: Vec2::ONE }.build();
    let sel = Selection::all(&m);
    let s = inset(&mut m, &sel, 0.1, 0.0, false);
    assert_eq!(m.faces.len(), 5);
    let inner = *s.faces.iter().next().unwrap();
    assert!((m.face_area(inner) - 0.64).abs() < 1e-5);
    assert!(consistent(&m));
    // UVs of the inner face continue the plane's
    let f = &m.faces[inner];
    for (v, uv) in f.verts.iter().zip(&f.uvs) {
        let p = m.positions[*v as usize];
        assert!((*uv - Vec2::new(p.x + 0.5, 0.5 - p.y)).length() < 1e-4);
    }
    // a region of two faces: one ring round both
    let mut g = grid(2);
    let sel = Selection::from_faces(&g, [0, 1]);
    let s = inset(&mut g, &sel, 0.1, 0.0, false);
    assert_eq!((g.faces.len(), s.faces.len()), (4 + 6, 2));
    assert!(consistent(&g));
    let mut g = grid(2);
    let sel = Selection::from_faces(&g, [0, 1]);
    inset(&mut g, &sel, 0.1, 0.0, true);
    assert_eq!(g.faces.len(), 4 + 8);
    assert!(consistent(&g));
    // the cube's top inset and pushed in stays closed
    let mut c = cube();
    let sel = Selection::from_faces(&c, [top(&c)]);
    let s = inset(&mut c, &sel, 0.1, -0.2, false);
    assert!(sound(&c));
    // a frustum 0.2 deep from the 1 x 1 top down to the 0.8 x 0.8 inner face taken out
    assert!((volume(&c) - (1.0 - 0.2 / 3.0 * (1.0 + 0.64 + 0.8))).abs() < 1e-4);
    assert!((selection_center(&c, &s).unwrap().z - 0.8).abs() < 1e-5);
}

#[test]
fn bevelling_a_cube_edge_stays_closed() {
    for segs in 1..=8 {
        let mut m = cube();
        let e = m.edges().into_iter().find(|&(a, b)| {
            let (p, q) = (m.positions[a as usize], m.positions[b as usize]);
            p.z > 0.5 && q.z > 0.5 && p.y < 0.0 && q.y < 0.0
        });
        let sel = Selection::from_edges(&m, e);
        let s = bevel(&mut m, &sel, SelectMode::Edge, 0.2, segs);
        assert!(sound(&m), "segments {segs}");
        assert_eq!(m.faces.len(), 6 + segs as usize, "segments {segs}");
        assert_eq!(s.faces.len(), segs as usize);
        let v = volume(&m);
        assert!(v < 1.0 && v > 1.0 - 0.02 - 1e-5, "segments {segs}: {v}");
        if segs == 8 {
            // a round profile cuts off close to a quarter circle's corner
            assert!((v - (1.0 - 0.04 * (1.0 - std::f32::consts::FRAC_PI_4))).abs() < 1e-3, "{v}");
        }
    }
}

#[test]
fn bevelling_every_cube_edge_and_corners() {
    for segs in 1..=4 {
        let mut m = cube();
        let sel = Selection::all(&m);
        let s = bevel(&mut m, &sel, SelectMode::Edge, 0.1, segs);
        assert!(sound(&m), "segments {segs}");
        assert_eq!(m.faces.len(), 6 + 12 * segs as usize + 8, "segments {segs}");
        assert_eq!(s.faces.len(), 12 * segs as usize + 8);
        assert!(volume(&m) < 1.0 && volume(&m) > 0.9);
    }
    // two edges of a corner
    let mut m = cube();
    let c = verts_where(&m, |p| p.z > 0.5 && p.x > 0.0 && p.y > 0.0)[0];
    let edges: Vec<(u32, u32)> = m.edges().into_iter().filter(|&(a, b)| (a == c || b == c) && (m.positions[a as usize].z - m.positions[b as usize].z).abs() < 0.5).collect();
    let sel = Selection::from_edges(&m, edges);
    bevel(&mut m, &sel, SelectMode::Edge, 0.1, 3);
    assert!(sound(&m));
    // a vertex cut off flat
    let mut m = cube();
    let sel = Selection::from_verts(&m, [c]);
    let s = bevel(&mut m, &sel, SelectMode::Vertex, 0.25, 1);
    assert!(sound(&m));
    assert_eq!((m.faces.len(), s.faces.len()), (7, 1));
    assert!((volume(&m) - (1.0 - 0.25f32.powi(3) / 6.0)).abs() < 1e-5);
    // a grid's boundary edge cannot be bevelled; nothing happens
    let mut g = grid(2);
    let before = g.clone();
    let sel = Selection::from_edges(&g, [g.edges()[0]]);
    bevel(&mut g, &sel, SelectMode::Edge, 0.1, 2);
    assert_eq!(g, before);
}

#[test]
fn bevelling_an_edge_loop_of_a_grid() {
    let mut g = grid(4);
    let mid: Vec<(u32, u32)> = g.edges().into_iter().filter(|&(a, b)| g.positions[a as usize].y.abs() < 1e-4 && g.positions[b as usize].y.abs() < 1e-4).collect();
    let sel = Selection::from_edges(&g, mid);
    let s = bevel(&mut g, &sel, SelectMode::Edge, 0.2, 2);
    assert_eq!(s.faces.len(), 8);
    assert!(consistent(&g));
    let area: f32 = (0..g.faces.len()).map(|f| g.face_area(f)).sum();
    assert!((area - 16.0).abs() < 1e-4, "{area}");
}

#[test]
fn loop_cuts_on_a_cube() {
    for cuts in 1..=3 {
        let mut m = cube();
        let e = m.edges()[0];
        let s = loop_cut(&mut m, e, cuts, 0.0);
        assert_eq!(m.faces.len(), 6 + 4 * cuts as usize);
        assert_eq!(s.edges.len(), 4 * cuts as usize);
        assert!(sound(&m));
        assert!((volume(&m) - 1.0).abs() < 1e-5);
    }
    // a slid cut on a strip of two quads; the triangle beyond it takes the new vertex
    let mut m = Mesh::default();
    for p in [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [0.0, 1.0], [1.0, 1.0], [2.0, 1.0], [1.0, 2.0]] {
        m.add_vertex(Vec3::new(p[0], p[1], 0.0));
    }
    m.add_face(vec![0, 1, 4, 3], vec![Vec2::ZERO; 4], 0);
    m.add_face(vec![1, 2, 5, 4], vec![Vec2::ZERO; 4], 0);
    m.add_face(vec![3, 4, 6], vec![Vec2::ZERO; 3], 0);
    let strip = m.clone();
    let s = loop_cut(&mut m, (0, 1), 1, 0.5);
    assert_eq!(s.edges.len(), 1);
    assert!(s.verts.iter().all(|&v| (m.positions[v as usize].x - 0.75).abs() < 1e-5));
    assert_eq!(m.faces.iter().find(|f| f.verts.contains(&6)).unwrap().verts.len(), 4);
    assert!(consistent(&m));
    // across both quads
    let mut m = strip;
    let s = loop_cut(&mut m, (0, 3), 1, -0.5);
    assert_eq!((s.edges.len(), m.faces.len()), (2, 5));
    assert!(s.verts.iter().all(|&v| (m.positions[v as usize].y - 0.25).abs() < 1e-5));
    assert!(consistent(&m));
}

#[test]
fn subdividing_keeps_neighbours_whole() {
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    let s = subdivide(&mut m, &sel, 1);
    assert_eq!((m.faces.len(), s.faces.len()), (9, 4));
    assert!(sound(&m));
    assert!((volume(&m) - 1.0).abs() < 1e-5);
    assert_eq!(m.faces.iter().filter(|f| f.verts.len() == 5).count(), 4);
    let mut m = cube();
    let sel = Selection::all(&m);
    subdivide(&mut m, &sel, 2);
    assert_eq!(m.faces.len(), 54);
    assert!(sound(&m));
    // triangles and a polygon of more corners
    let mut p = Primitive::Pyramid { width: 1.0, depth: 1.0, height: 1.0 }.build();
    let sel = Selection::all(&p);
    let s = subdivide(&mut p, &sel, 2);
    assert_eq!(s.faces.len(), 4 * 9 + 9);
    assert!(sound(&p));
    let mut c = Primitive::Cylinder { radius: 1.0, height: 1.0, segments: 8 }.build();
    let cap = top(&c);
    let v = volume(&c);
    let sel = Selection::from_faces(&c, [cap]);
    subdivide(&mut c, &sel, 3);
    assert!(sound(&c));
    assert!((volume(&c) - v).abs() < 1e-4);
}

/// Whether every corner of a flat grid of `size` metres still has the UV of where it lies.
fn uvs_follow_ground(m: &Mesh, size: f32) -> bool {
    m.faces.iter().all(|f| {
        f.verts.iter().zip(&f.uvs).all(|(&v, uv)| {
            let p = m.positions[v as usize];
            (*uv - Vec2::new(p.x + size / 2.0, size / 2.0 - p.y)).length() < 1e-4
        })
    })
}

#[test]
fn new_corners_take_uvs_from_the_faces_they_split() {
    let mut g = grid(2);
    let sel = Selection::from_faces(&g, [0, 3]);
    subdivide(&mut g, &sel, 2);
    assert!(uvs_follow_ground(&g, 2.0));
    let mut g = grid(2);
    let sel = Selection::all(&g);
    knife_plane(&mut g, &sel, Vec3::new(0.3, 0.0, 0.0), Vec3::new(1.0, 0.4, 0.0));
    assert!(uvs_follow_ground(&g, 2.0));
    let mut g = grid(2);
    let e = g.edges()[0];
    loop_cut(&mut g, e, 3, 0.0);
    assert!(uvs_follow_ground(&g, 2.0));
    let mut g = grid(2);
    let sel = Selection::all(&g);
    poke(&mut g, &sel);
    let sel = Selection::from_faces(&g, [0, 1, 2]);
    inset(&mut g, &sel, 0.05, 0.0, false);
    assert!(uvs_follow_ground(&g, 2.0));
    let mut g = grid(2);
    let c = verts_where(&g, |p| p.length() < 1e-4);
    let sel = Selection::from_verts(&g, c);
    let cap = bevel(&mut g, &sel, SelectMode::Vertex, 0.3, 1);
    assert_eq!((g.faces.len(), cap.faces.len()), (5, 1));
    g.faces.retain(|f| f.verts.len() == 5);
    assert!(uvs_follow_ground(&g, 2.0));
    let mut g = grid(2);
    let s = Selection::from_verts(&g, [0, 4]);
    connect(&mut g, &s);
    assert!(uvs_follow_ground(&g, 2.0));
}

#[test]
fn merging() {
    let mut m = cube();
    let tops = verts_where(&m, |p| p.z > 0.5);
    let sel = Selection::from_verts(&m, tops);
    let s = merge(&mut m, &sel, MergeAt::Center);
    assert_eq!((m.faces.len(), m.positions.len(), s.verts.len()), (5, 5, 1));
    assert!(sound(&m));
    assert!((volume(&m) - 1.0 / 3.0).abs() < 1e-5);
    // two edges far apart collapse to a vertex each
    let mut g = grid(4);
    let a = verts_where(&g, |p| p.y < -1.9 && p.x < -0.9);
    let b = verts_where(&g, |p| p.y > 1.9 && p.x > 0.9);
    assert_eq!((a.len(), b.len()), (2, 2));
    let sel = Selection::from_verts(&g, a.into_iter().chain(b));
    let s = merge(&mut g, &sel, MergeAt::Collapse);
    assert_eq!((s.verts.len(), g.positions.len()), (2, 23));
    assert!(consistent(&g));
    let mut g = grid(2);
    let sel = Selection::from_verts(&g, [0, 1]);
    let s = merge(&mut g, &sel, MergeAt::Cursor(Vec3::new(5.0, 5.0, 5.0)));
    assert_eq!(g.positions[s.vertices()[0] as usize], Vec3::splat(5.0));
    // two quads side by side, not joined, welded where they touch
    let mut m = Primitive::Plane { size: Vec2::ONE }.build();
    let mut b = m.clone();
    b.transform(Mat4::from_translation(Vec3::X));
    m.append(&b, 0);
    let sel = Selection::all(&m);
    assert_eq!(merge_by_distance(&mut m, &sel, 1e-4), 2);
    assert_eq!((m.positions.len(), m.edges().len()), (6, 7));
    assert!(consistent(&m));
}

#[test]
fn dissolving() {
    let mut g = grid(2);
    let c = verts_where(&g, |p| p.length() < 1e-4);
    let sel = Selection::from_verts(&g, c);
    let s = dissolve_vertices(&mut g, &sel);
    assert_eq!((g.faces.len(), g.faces[0].verts.len(), s.faces.len()), (1, 8, 1));
    assert!(g.face_normal(0).z > 0.99);
    // a vertex on the boundary joins its two faces
    let mut g = grid(2);
    let side = verts_where(&g, |p| p.x.abs() < 1e-4 && p.y < -0.9);
    let sel = Selection::from_verts(&g, side);
    dissolve_vertices(&mut g, &sel);
    assert_eq!((g.faces.len(), g.positions.len()), (3, 8));
    assert!(consistent(&g));
    // a vertex between just two edges only leaves the face
    let mut q = grid(1);
    let mid = q.add_vertex(Vec3::new(0.0, -0.5, 0.0));
    q.faces[0].verts.insert(1, mid);
    q.faces[0].uvs.insert(1, Vec2::ZERO);
    let sel = Selection::from_verts(&q, [mid]);
    dissolve_vertices(&mut q, &sel);
    assert_eq!((q.faces[0].verts.len(), q.positions.len()), (4, 4));
    // a cube's edge: its two faces become one, its ends go
    let mut m = cube();
    let e = m.edges()[0];
    let sel = Selection::from_edges(&m, [e]);
    let s = dissolve_edges(&mut m, &sel);
    assert_eq!((m.faces.len(), m.positions.len(), s.faces.len()), (5, 6, 1));
    assert!(sound(&m));
    let mut g = grid(2);
    let mid: Vec<(u32, u32)> = g.edges().into_iter().filter(|&(a, b)| g.positions[a as usize].x.abs() < 1e-4 && g.positions[b as usize].x.abs() < 1e-4).collect();
    let sel = Selection::from_edges(&g, mid);
    dissolve_edges(&mut g, &sel);
    assert_eq!(g.faces.len(), 2);
    assert!(consistent(&g));
    // all faces of a grid into one
    let mut g = grid(3);
    let sel = Selection::all(&g);
    let s = dissolve_faces(&mut g, &sel);
    assert_eq!((g.faces.len(), g.faces[0].verts.len(), s.faces.len()), (1, 12, 1));
    assert!(g.face_normal(0).z > 0.99);
    assert!((g.face_area(0) - 9.0).abs() < 1e-4);
    // the cube's top and front into one bent face
    let mut m = cube();
    let front = face_where(&m, |_, n| n.y < -0.99);
    let sel = Selection::from_faces(&m, [top(&m), front]);
    dissolve_faces(&mut m, &sel);
    assert_eq!(m.faces.len(), 5);
    assert!(sound(&m));
}

#[test]
fn deleting() {
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    assert!(delete(&mut m, &sel, Delete::Faces).is_empty());
    assert_eq!((m.faces.len(), m.positions.len()), (5, 8));
    let mut m = cube();
    let sel = Selection::from_verts(&m, [0]);
    delete(&mut m, &sel, Delete::Vertices);
    assert_eq!((m.faces.len(), m.positions.len()), (3, 7));
    assert!(consistent(&m));
    let mut m = cube();
    let sel = Selection::from_edges(&m, [m.edges()[0]]);
    delete(&mut m, &sel, Delete::Edges);
    assert_eq!((m.faces.len(), m.positions.len()), (4, 8));
    let mut g = grid(1);
    let sel = Selection::all(&g);
    let s = delete(&mut g, &sel, Delete::OnlyFaces);
    assert_eq!((g.faces.len(), g.positions.len(), s.verts.len()), (0, 4, 4));
}

#[test]
fn filling_closes_a_hole() {
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    delete(&mut m, &sel, Delete::Faces);
    assert!(!m.is_closed());
    let rim = verts_where(&m, |p| p.z > 0.5);
    let sel = Selection::from_verts(&m, rim.clone());
    let s = fill(&mut m, &sel);
    assert_eq!(s.faces.len(), 1);
    assert!(sound(&m));
    assert!((volume(&m) - 1.0).abs() < 1e-5);
    // the same from the vertices alone (no edges between them selected)
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    delete(&mut m, &sel, Delete::Faces);
    let sel = Selection { verts: rim.into_iter().collect(), ..Default::default() };
    let mut sel = sel;
    sel.edges.clear();
    fill(&mut m, &Selection { edges: [(99, 100)].into(), ..sel });
    assert!(sound(&m));
    // two vertices of one face: joined across it
    let mut g = grid(1);
    let sel = Selection::from_verts(&g, [0, 3]);
    fill(&mut g, &sel);
    assert_eq!(g.faces.len(), 2);
}

#[test]
fn connecting_corners() {
    let mut g = grid(1);
    let sel = Selection::from_verts(&g, [0, 3]);
    let s = connect(&mut g, &sel);
    assert_eq!((g.faces.len(), s.edges.len()), (2, 1));
    assert!(g.faces.iter().all(|f| f.verts.len() == 3));
    assert!(consistent(&g));
    let mut m = cube();
    let before = m.clone();
    let sel = Selection::from_faces(&m, [top(&m)]);
    connect(&mut m, &sel);
    assert_eq!(m, before);
}

#[test]
fn bridging_two_circles_makes_a_tube() {
    let mut m = Primitive::Circle { radius: 1.0, segments: 16 }.build();
    let mut b = m.clone();
    b.transform(Mat4::from_translation(Vec3::Z * 2.0));
    m.append(&b, 0);
    let sel = Selection::all(&m);
    let s = bridge_loops(&mut m, &sel);
    assert_eq!((m.faces.len(), s.faces.len()), (16, 16));
    assert!(m.faces.iter().all(|f| f.verts.len() == 4));
    assert!(consistent(&m));
    for f in 0..m.faces.len() {
        let c = m.face_center(f);
        assert!(m.face_normal(f).dot(Vec3::new(c.x, c.y, 0.0)) > 0.9, "face {f} looks in");
    }
    // two cubes' facing sides: one closed shape
    let mut m = cube();
    let mut b = cube();
    b.transform(Mat4::from_translation(Vec3::Z * 2.0));
    m.append(&b, 0);
    let up = face_where(&m, |c, n| n.z > 0.99 && c.z < 1.5);
    let down = face_where(&m, |c, n| n.z < -0.99 && c.z > 1.5);
    let sel = Selection::from_faces(&m, [up, down]);
    let s = bridge_loops(&mut m, &sel);
    assert_eq!(s.faces.len(), 4);
    assert!(sound(&m));
    assert!((volume(&m) - 3.0).abs() < 1e-5);
    // loops of 8 and 4 vertices: quads and triangles
    let mut m = Primitive::Circle { radius: 1.0, segments: 8 }.build();
    let mut b = Primitive::Circle { radius: 0.5, segments: 4 }.build();
    b.transform(Mat4::from_translation(Vec3::Z));
    m.append(&b, 0);
    let sel = Selection::all(&m);
    let s = bridge_loops(&mut m, &sel);
    assert!(!s.faces.is_empty());
    assert!(consistent(&m));
    assert_eq!(m.edge_faces().values().filter(|l| l.len() == 1).count(), 12);
}

#[test]
fn bisecting_a_cube() {
    let mut m = cube();
    let sel = Selection::all(&m);
    let s = knife_plane(&mut m, &sel, Vec3::new(0.0, 0.0, 0.5), Vec3::Z);
    assert_eq!((m.faces.len(), s.edges.len()), (10, 4));
    assert!(s.verts.iter().all(|&v| (m.positions[v as usize].z - 0.5).abs() < 1e-5));
    assert!(sound(&m));
    assert!((volume(&m) - 1.0).abs() < 1e-5);
    // only the top face selected: its neighbours take the new vertices, nothing cracks
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    let s = knife_plane(&mut m, &sel, Vec3::ZERO, Vec3::X);
    assert_eq!((m.faces.len(), s.edges.len()), (7, 1));
    assert!(sound(&m));
}

#[test]
fn spinning_a_profile() {
    // a square in the xz plane facing -y, spun round z
    let mut m = Mesh::default();
    for p in [[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]] {
        m.add_vertex(Vec3::new(p[0], 0.0, p[1]));
    }
    m.add_face(vec![0, 1, 2, 3], vec![Vec2::ZERO; 4], 0);
    let profile = m.clone();
    let sel = Selection::all(&m);
    let s = spin(&mut m, &sel, Vec3::Z, Vec3::ZERO, 360.0, 16);
    assert_eq!((m.faces.len(), m.positions.len(), s.faces.len()), (64, 64, 64));
    assert!(sound(&m));
    let ring = 16.0 / 2.0 * (std::f32::consts::TAU / 16.0).sin();
    assert!((volume(&m) - ring * (4.0 - 1.0)).abs() < 1e-3, "{}", volume(&m));
    // a quarter turn the other way: capped at both ends
    let mut m = profile.clone();
    let sel = Selection::all(&m);
    let s = spin(&mut m, &sel, Vec3::Z, Vec3::ZERO, -90.0, 4);
    assert_eq!(s.faces.len(), 1);
    assert!(sound(&m));
    assert!(volume(&m) > 0.0);
    // edges: a band
    let mut m = profile;
    let e = m.edges()[0];
    let sel = Selection::from_edges(&m, [e]);
    let s = spin(&mut m, &sel, Vec3::Z, Vec3::ZERO, 90.0, 3);
    assert_eq!((m.faces.len(), s.edges.len()), (4, 1));
    assert!(consistent(&m));
}

#[test]
fn duplicate_separate_and_split() {
    let mut m = cube();
    let t = top(&m);
    let sel = Selection::from_faces(&m, [t]);
    let s = duplicate(&mut m, &sel);
    assert_eq!((m.faces.len(), m.positions.len(), s.verts.len()), (7, 12, 4));
    assert!(s.verts.iter().all(|&v| v >= 8));
    let mut m = cube();
    let mut b = cube();
    b.transform(Mat4::from_translation(Vec3::X * 3.0));
    m.append(&b, 0);
    m.set_seam(8, 9, true);
    let far = select_linked(&m, &Selection::from_verts(&m, [8]));
    let out = separate(&mut m, &far);
    assert_eq!((m.faces.len(), m.positions.len(), out.faces.len(), out.positions.len()), (6, 8, 6, 8));
    assert!(sound(&m) && sound(&out));
    assert!(m.seams.is_empty() && out.seams.len() == 1);
    let mut m = cube();
    let t = top(&m);
    let sel = Selection::from_faces(&m, [t]);
    let s = split(&mut m, &sel);
    assert_eq!((m.positions.len(), s.faces.len()), (12, 1));
    assert!(!m.is_closed());
    assert!(consistent(&m));
}

#[test]
fn triangles_and_quads_round_trip() {
    let mut g = grid(3);
    let sel = Selection::all(&g);
    let s = triangulate(&mut g, &sel);
    assert_eq!((g.faces.len(), s.faces.len()), (18, 18));
    assert!(consistent(&g));
    let sel = Selection::all(&g);
    let s = tris_to_quads(&mut g, &sel, 40.0);
    assert_eq!((g.faces.len(), s.faces.len()), (9, 9));
    assert!(g.faces.iter().all(|f| f.verts.len() == 4));
    assert!(consistent(&g));
    assert!((0..9).all(|f| (g.face_area(f) - 1.0).abs() < 1e-5));
    // a cube round trip stays closed
    let mut m = cube();
    let sel = Selection::all(&m);
    triangulate(&mut m, &sel);
    let sel = Selection::all(&m);
    tris_to_quads(&mut m, &sel, 40.0);
    assert_eq!(m.faces.len(), 6);
    assert!(sound(&m));
}

#[test]
fn poke_smooth_flip_and_recalculate() {
    let mut m = cube();
    let sel = Selection::from_faces(&m, [top(&m)]);
    let s = poke(&mut m, &sel);
    assert_eq!((m.faces.len(), s.faces.len()), (9, 4));
    assert!(sound(&m));
    let mut g = grid(2);
    let c = verts_where(&g, |p| p.length() < 1e-4)[0];
    g.positions[c as usize].z = 1.0;
    let sel = Selection::from_verts(&g, [c]);
    smooth_vertices(&mut g, &sel, 0.5, 2);
    assert!((g.positions[c as usize].z - 0.25).abs() < 1e-5);
    let mut m = cube();
    let sel = Selection::from_faces(&m, [0, 2]);
    flip_normals(&mut m, &sel);
    assert!(!sound(&m));
    let sel = Selection::all(&m);
    recalculate_outside(&mut m, &sel);
    assert!(sound(&m) && volume(&m) > 0.0);
}

#[test]
fn mirror_attributes_and_marks() {
    let mut m = cube();
    let sel = Selection::all(&m);
    mirror(&mut m, &sel, Axis::X, Vec3::new(2.0, 0.0, 0.0));
    let (lo, hi) = m.bounds().unwrap();
    assert!((lo.x - 3.5).abs() < 1e-5 && (hi.x - 4.5).abs() < 1e-5);
    assert!(sound(&m) && (volume(&m) - 1.0).abs() < 1e-5);
    let s = Selection::from_faces(&m, [top(&m)]);
    set_smooth(&mut m, &s, true);
    set_material(&mut m, &s, 2);
    assert!(m.faces[top(&m)].smooth && m.faces[top(&m)].material == 2);
    mark_seam(&mut m, &s, true);
    mark_sharp(&mut m, &s, true);
    assert_eq!((m.seams.len(), m.sharp.len()), (4, 4));
    // marks carried through a loop cut across them
    let e = *s.edges.iter().next().unwrap();
    loop_cut(&mut m, e, 1, 0.0);
    assert_eq!(m.seams.len(), 6);
    let sel = Selection::all(&m);
    mark_seam(&mut m, &sel, false);
    assert!(m.seams.is_empty());
    assert!(selection_normal(&m, &Selection::from_faces(&m, [top(&m)])).z > 0.99);
    assert_eq!(selection_center(&m, &Selection::default()), None);
    assert_eq!(selection_normal(&m, &Selection::default()), Vec3::Z);
}

#[test]
fn nothing_breaks_on_any_selection() {
    let odd = Selection { verts: [0, 3, 1000].into(), edges: [(0, 1000), (2, 1)].into(), faces: [1, 77].into() };
    let picks = [Selection::default(), odd];
    let shapes = [
        cube(),
        grid(2),
        Primitive::IcoSphere { radius: 1.0, subdivisions: 1 }.build(),
        Primitive::Torus { major: 1.0, minor: 0.3, major_segments: 8, minor_segments: 6 }.build(),
        Mesh::default(),
    ];
    for shape in &shapes {
        for sel in &picks {
            let ops: Vec<Op> = vec![
                Box::new(|m| extrude(m, sel, SelectMode::Vertex)),
                Box::new(|m| extrude(m, sel, SelectMode::Edge)),
                Box::new(|m| extrude_along_normals(m, sel, 0.3)),
                Box::new(|m| extrude_individual(m, sel, 0.3)),
                Box::new(|m| inset(m, sel, 0.05, 0.1, false)),
                Box::new(|m| inset(m, sel, 0.05, 0.0, true)),
                Box::new(|m| bevel(m, sel, SelectMode::Edge, 0.1, 3)),
                Box::new(|m| bevel(m, sel, SelectMode::Vertex, 0.1, 1)),
                Box::new(|m| loop_cut(m, (0, 1), 2, 0.0)),
                Box::new(|m| loop_cut(m, (5000, 1), 1, 0.0)),
                Box::new(|m| subdivide(m, sel, 2)),
                Box::new(|m| merge(m, sel, MergeAt::Center)),
                Box::new(|m| merge(m, sel, MergeAt::Collapse)),
                Box::new(|m| {
                    merge_by_distance(m, sel, 0.5);
                    Selection::default()
                }),
                Box::new(|m| dissolve_vertices(m, sel)),
                Box::new(|m| dissolve_edges(m, sel)),
                Box::new(|m| dissolve_faces(m, sel)),
                Box::new(|m| delete(m, sel, Delete::Vertices)),
                Box::new(|m| delete(m, sel, Delete::OnlyFaces)),
                Box::new(|m| fill(m, sel)),
                Box::new(|m| connect(m, sel)),
                Box::new(|m| bridge_loops(m, sel)),
                Box::new(|m| knife_plane(m, sel, Vec3::new(0.1, 0.2, 0.3), Vec3::new(1.0, 1.0, 0.5))),
                Box::new(|m| spin(m, sel, Vec3::Z, Vec3::ZERO, 120.0, 3)),
                Box::new(|m| duplicate(m, sel)),
                Box::new(|m| {
                    separate(m, sel);
                    Selection::default()
                }),
                Box::new(|m| triangulate(m, sel)),
                Box::new(|m| tris_to_quads(m, sel, 40.0)),
                Box::new(|m| poke(m, sel)),
                Box::new(|m| split(m, sel)),
                Box::new(|m| select_linked(m, sel)),
                Box::new(|m| select_more(m, sel)),
                Box::new(|m| select_less(m, sel)),
                Box::new(|m| invert(m, sel, SelectMode::Edge)),
                Box::new(|m| edge_loop(m, (0, 1))),
                Box::new(|m| edge_ring(m, (0, 1))),
                Box::new(|m| shortest_path(m, 0, 3)),
                Box::new(|m| {
                    smooth_vertices(m, sel, 0.5, 3);
                    mirror(m, sel, Axis::Y, Vec3::ZERO);
                    flip_normals(m, sel);
                    recalculate_outside(m, sel);
                    mark_seam(m, sel, true);
                    Selection::default()
                }),
            ];
            for (k, op) in ops.iter().enumerate() {
                let mut m = shape.clone();
                let out = op(&mut m);
                assert!(m.is_valid(), "op {k}");
                assert_eq!(kept(&m, &out), out, "op {k} selects what is not there");
            }
        }
    }
}

#[test]
fn operations_on_whole_solids_keep_them_sound() {
    let shapes = [
        cube(),
        Primitive::IcoSphere { radius: 1.0, subdivisions: 1 }.build(),
        Primitive::Torus { major: 1.0, minor: 0.3, major_segments: 8, minor_segments: 6 }.build(),
        Primitive::Cylinder { radius: 0.5, height: 1.0, segments: 8 }.build(),
    ];
    for shape in &shapes {
        let ops: Vec<Box<Edit>> = vec![
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0, 1]);
                extrude_along_normals(m, &sel, 0.2);
            }),
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0, 1]);
                extrude_individual(m, &sel, 0.2);
            }),
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0, 1]);
                inset(m, &sel, 0.02, 0.05, false);
            }),
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0]);
                inset(m, &sel, 0.02, 0.05, true);
            }),
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0]);
                bevel(m, &sel, SelectMode::Edge, 0.05, 2);
            }),
            Box::new(|m| {
                let sel = Selection::from_verts(m, [0, 1]);
                bevel(m, &sel, SelectMode::Vertex, 0.05, 1);
            }),
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0, 1]);
                subdivide(m, &sel, 2);
            }),
            Box::new(|m| {
                let sel = Selection::all(m);
                knife_plane(m, &sel, Vec3::new(0.01, 0.02, 0.4), Vec3::new(0.3, 0.2, 1.0));
            }),
            Box::new(|m| {
                let sel = Selection::all(m);
                triangulate(m, &sel);
                let sel = Selection::all(m);
                tris_to_quads(m, &sel, 40.0);
            }),
            Box::new(|m| {
                let sel = Selection::from_faces(m, [0]);
                poke(m, &sel);
            }),
            Box::new(|m| {
                let e = m.edges()[0];
                loop_cut(m, e, 2, 0.0);
            }),
        ];
        for (k, op) in ops.iter().enumerate() {
            let mut m = shape.clone();
            op(&mut m);
            assert!(sound(&m), "op {k} on a shape of {} faces", shape.faces.len());
            assert!(volume(&m) > 0.0, "op {k}");
        }
    }
}

/// Whether a shape is free of the oddities that operations cannot be expected to keep
/// sound: faces of no area, two faces on the same corners or sharing more than one edge,
/// faces folded back onto each other.
fn plain(m: &Mesh) -> bool {
    let ef = m.edge_faces();
    let mut pairs = HashSet::new();
    let corners: HashSet<Vec<u32>> = m
        .faces
        .iter()
        .map(|f| {
            let mut v = f.verts.clone();
            v.sort_unstable();
            v
        })
        .collect();
    corners.len() == m.faces.len()
        && (0..m.faces.len()).all(|f| m.face_area(f) > 1e-6)
        && ef.values().all(|l| l.len() <= 2)
        && ef.values().filter(|l| l.len() == 2).all(|l| pairs.insert((l[0].min(l[1]), l[0].max(l[1]))) && m.face_normal(l[0]).dot(m.face_normal(l[1])) > -0.9)
}

#[test]
fn random_edits_keep_meshes_sound() {
    let mut seed = 777u64;
    let mut rnd = move |n: usize| -> usize {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n.max(1)
    };
    let shapes = [
        cube(),
        grid(3),
        Primitive::IcoSphere { radius: 1.0, subdivisions: 1 }.build(),
        Primitive::Torus { major: 1.0, minor: 0.3, major_segments: 8, minor_segments: 6 }.build(),
        Primitive::Cylinder { radius: 0.5, height: 1.0, segments: 8 }.build(),
        Primitive::Tube { outer: 1.0, inner: 0.5, height: 1.0, segments: 6 }.build(),
        Primitive::Stairs { width: 1.2, depth: 2.4, height: 1.6, steps: 3 }.build(),
        Primitive::Arch { width: 2.0, height: 2.5, depth: 0.5, thickness: 0.3, segments: 4 }.build(),
        Primitive::Pyramid { width: 1.0, depth: 1.0, height: 1.0 }.build(),
    ];
    for run in 0..1500 {
        let mut m = shapes[rnd(shapes.len())].clone();
        for step in 0..3 {
            let edges = m.edges();
            let sel = match rnd(4) {
                0 => Selection::from_faces(&m, (0..1 + rnd(3)).map(|_| rnd(m.faces.len())).collect::<Vec<_>>()),
                1 => Selection::from_verts(&m, (0..1 + rnd(4)).map(|_| rnd(m.positions.len()) as u32).collect::<Vec<_>>()),
                2 => Selection::from_edges(&m, (0..1 + rnd(4)).filter_map(|_| edges.get(rnd(edges.len())).copied()).collect::<Vec<_>>()),
                _ => edges.get(rnd(edges.len())).map(|&e| edge_loop(&m, e)).unwrap_or_default(),
            };
            let ordinary = plain(&m);
            let (agreed, closed) = (consistent(&m), sound(&m));
            let w = [0.05, 0.1, 0.3][rnd(3)];
            let op = rnd(24);
            let out = match op {
                0 => {
                    let s = extrude(&mut m, &sel, SelectMode::Face);
                    transform_selection(&mut m, &s, Mat4::from_translation(Vec3::new(0.1, 0.2, 0.3)));
                    s
                }
                1 => extrude_along_normals(&mut m, &sel, w),
                2 => extrude_individual(&mut m, &sel, w),
                3 => inset(&mut m, &sel, w * 0.3, w, false),
                4 => inset(&mut m, &sel, w * 0.3, 0.0, true),
                5 => bevel(&mut m, &sel, SelectMode::Edge, w, 1 + rnd(5) as u32),
                6 => bevel(&mut m, &sel, SelectMode::Vertex, w, 1),
                7 => match edges.get(rnd(edges.len())) {
                    Some(&e) => loop_cut(&mut m, e, 1 + rnd(3) as u32, 0.3),
                    None => Selection::default(),
                },
                8 => subdivide(&mut m, &sel, 1 + rnd(3) as u32),
                9 => merge(&mut m, &sel, MergeAt::Center),
                10 => merge(&mut m, &sel, MergeAt::Collapse),
                11 => dissolve_vertices(&mut m, &sel),
                12 => dissolve_edges(&mut m, &sel),
                13 => dissolve_faces(&mut m, &sel),
                14 => knife_plane(&mut m, &sel, Vec3::new(0.01, 0.02, 0.33), Vec3::new(0.2, 0.1, 1.0)),
                15 => triangulate(&mut m, &sel),
                16 => tris_to_quads(&mut m, &sel, 40.0),
                17 => poke(&mut m, &sel),
                18 => connect(&mut m, &sel),
                19 => split(&mut m, &sel),
                20 => spin(&mut m, &sel, Vec3::Z, Vec3::new(3.0, 0.0, 0.0), 90.0, 3),
                21 => {
                    let s = delete(&mut m, &sel, Delete::Faces);
                    let all = Selection::all(&m);
                    fill(&mut m, &all);
                    s
                }
                22 => bridge_loops(&mut m, &sel),
                _ => duplicate(&mut m, &sel),
            };
            let at = format!("run {run} step {step} op {op}");
            assert!(m.is_valid(), "{at}");
            assert_eq!(kept(&m, &out), out, "{at}");
            // (edges pulled out of a closed surface make fins; a polygon far from flat may
            // triangulate across an edge it has)
            let by_faces = !sel.faces.is_empty();
            if ordinary && agreed && (matches!(op, 2..=8 | 11..=14 | 16..=19 | 21 | 23) || (op < 2 && by_faces)) {
                assert!(consistent(&m), "{at} turned faces against each other");
            }
            if ordinary && closed && (matches!(op, 2..=8 | 14 | 16..=18) || (op < 2 && by_faces)) {
                assert!(sound(&m), "{at} opened a closed shape");
            }
        }
    }
}
