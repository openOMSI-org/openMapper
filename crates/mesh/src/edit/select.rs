//! Growing and changing the selection: linked, more and less, loops and rings, similar
//! faces, the shortest path.

use super::*;

/// Everything joined to the selection through faces.
pub fn select_linked(mesh: &Mesh, sel: &Selection) -> Selection {
    let vf = mesh.vertex_faces();
    let mut seen = vec![false; mesh.positions.len()];
    let mut stack: Vec<u32> = sel_verts(mesh, sel).into_iter().collect();
    for &v in &stack {
        seen[v as usize] = true;
    }
    while let Some(v) = stack.pop() {
        for &f in &vf[v as usize] {
            for &w in &mesh.faces[f].verts {
                if !seen[w as usize] {
                    seen[w as usize] = true;
                    stack.push(w);
                }
            }
        }
    }
    Selection::from_verts(mesh, (0..mesh.positions.len() as u32).filter(|&v| seen[v as usize]))
}

/// The selection grown by the faces touching it.
pub fn select_more(mesh: &Mesh, sel: &Selection) -> Selection {
    let verts = sel_verts(mesh, sel);
    let mut out = verts.clone();
    for f in &mesh.faces {
        if f.verts.iter().any(|v| verts.contains(v)) {
            out.extend(f.verts.iter().copied());
        }
    }
    Selection::from_verts(mesh, out)
}

/// The selection shrunk: vertices next to an unselected one let go.
pub fn select_less(mesh: &Mesh, sel: &Selection) -> Selection {
    let verts = sel_verts(mesh, sel);
    let vf = mesh.vertex_faces();
    let keep = verts.iter().copied().filter(|&v| {
        let faces = &vf[v as usize];
        !faces.is_empty() && faces.iter().all(|&f| mesh.faces[f].verts.iter().all(|w| verts.contains(w)))
    });
    Selection::from_verts(mesh, keep.collect::<Vec<_>>())
}

/// Everything not selected, in the given mode's terms.
pub fn invert(mesh: &Mesh, sel: &Selection, mode: SelectMode) -> Selection {
    match mode {
        SelectMode::Vertex => {
            let verts = sel_verts(mesh, sel);
            Selection::from_verts(mesh, (0..mesh.positions.len() as u32).filter(|v| !verts.contains(v)))
        }
        SelectMode::Edge => {
            let edges = sel_edges(mesh, sel);
            Selection::from_edges(mesh, mesh.edges().into_iter().filter(|e| !edges.contains(e)))
        }
        SelectMode::Face => {
            let faces = sel_faces(mesh, sel);
            Selection::from_faces(mesh, (0..mesh.faces.len()).filter(|f| !faces.contains(f)))
        }
    }
}

/// The edge loop through an edge (Blender's Alt+click): on through vertices of four edges
/// between four faces, to the edge across from the one it came by; it stops at other
/// vertices. A boundary edge's loop follows the boundary.
pub fn edge_loop(mesh: &Mesh, edge: (u32, u32)) -> Selection {
    let ef = mesh.edge_faces();
    let start = edge_key(edge.0, edge.1);
    let Some(start_faces) = ef.get(&start) else { return Selection::default() };
    let boundary = start_faces.len() == 1;
    let nb = neighbours(mesh);
    let faces_of = |a: u32, b: u32| ef.get(&edge_key(a, b)).cloned().unwrap_or_default();
    let step = |prev: u32, cur: u32| -> Option<u32> {
        let around = &nb[cur as usize];
        if boundary {
            let mut it = around.iter().copied().filter(|&w| w != prev && faces_of(cur, w).len() == 1);
            let next = it.next()?;
            return it.next().is_none().then_some(next);
        }
        if around.len() != 4 || around.iter().any(|&w| faces_of(cur, w).len() != 2) {
            return None;
        }
        let here = faces_of(prev, cur);
        let mut it = around.iter().copied().filter(|&w| w != prev && faces_of(cur, w).iter().all(|f| !here.contains(f)));
        let next = it.next()?;
        it.next().is_none().then_some(next)
    };
    let mut seen: HashSet<(u32, u32)> = HashSet::from([start]);
    let mut out = vec![start];
    for (from, at) in [(start.0, start.1), (start.1, start.0)] {
        let (mut prev, mut cur) = (from, at);
        let mut closed = false;
        while let Some(n) = step(prev, cur) {
            let k = edge_key(cur, n);
            if !seen.insert(k) {
                closed = k == start;
                break;
            }
            out.push(k);
            prev = cur;
            cur = n;
        }
        if closed {
            break;
        }
    }
    Selection::from_edges(mesh, out)
}

/// The edge ring through an edge (Blender's Ctrl+Alt+click): edges across quads.
pub fn edge_ring(mesh: &Mesh, edge: (u32, u32)) -> Selection {
    let ef = mesh.edge_faces();
    match ring(mesh, &ef, edge) {
        Some(r) => Selection::from_edges(mesh, r.edges),
        None => Selection::default(),
    }
}

/// Faces facing within `angle_deg` of a selected face.
pub fn select_similar_normal(mesh: &Mesh, sel: &Selection, angle_deg: f32) -> Selection {
    let picked: Vec<Vec3> = sel_faces(mesh, sel).into_iter().map(|f| mesh.face_normal(f)).collect();
    let cos = angle_deg.to_radians().cos();
    Selection::from_faces(
        mesh,
        (0..mesh.faces.len()).filter(|&f| {
            let n = mesh.face_normal(f);
            picked.iter().any(|p| p.dot(n) >= cos - 1e-6)
        }),
    )
}

/// The faces of one material.
pub fn select_by_material(mesh: &Mesh, material: u32) -> Selection {
    Selection::from_faces(mesh, (0..mesh.faces.len()).filter(|&f| mesh.faces[f].material == material))
}

/// The shortest way along edges from one vertex to another (just the two when there is none).
pub fn shortest_path(mesh: &Mesh, from_vert: u32, to_vert: u32) -> Selection {
    let n = mesh.positions.len();
    if from_vert as usize >= n || to_vert as usize >= n {
        return Selection::default();
    }
    let nb = neighbours(mesh);
    let mut dist = vec![f32::INFINITY; n];
    let mut prev = vec![u32::MAX; n];
    let mut heap = BinaryHeap::new();
    dist[from_vert as usize] = 0.0;
    heap.push(std::cmp::Reverse((0u32, from_vert)));
    while let Some(std::cmp::Reverse((bits, v))) = heap.pop() {
        let d = f32::from_bits(bits);
        if d > dist[v as usize] {
            continue;
        }
        if v == to_vert {
            break;
        }
        for &w in &nb[v as usize] {
            let nd = d + mesh.positions[v as usize].distance(mesh.positions[w as usize]);
            if nd < dist[w as usize] {
                dist[w as usize] = nd;
                prev[w as usize] = v;
                heap.push(std::cmp::Reverse((nd.to_bits(), w)));
            }
        }
    }
    if !dist[to_vert as usize].is_finite() {
        let mut s = Selection::default();
        s.verts.extend([from_vert, to_vert]);
        return s;
    }
    let mut edges = Vec::new();
    let mut v = to_vert;
    while v != from_vert {
        let p = prev[v as usize];
        edges.push((p, v));
        v = p;
    }
    let mut s = Selection::from_edges(mesh, edges);
    s.verts.insert(from_vert);
    s
}
