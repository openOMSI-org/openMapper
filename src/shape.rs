//! Custom shapes (nEditor's "Custom Shape"): a surface made between rows of nodes, the strips,
//! each one a line of nodes the user moves, adds and takes away. Strip after strip, the space
//! between two neighbours is filled with triangles; a texture lies on it, turned, scaled,
//! moved and mirrored at will, or, with none chosen, red, green and blue stripes that show how
//! the texture would run. With Fit To Mesh on, every point of it is laid on the road, object or
//! ground under it (`shape_fit`), the shape cut finer so that it follows a curved, banked road
//! between its nodes too.
//!
//! A shape is an openMapper object (`editable`): its strips are kept in its source beside the
//! `.sco`, its mesh made from them again after every change, so it can be edited again later.

use glam::{Vec2, Vec3};
use openmapper_mesh::{Material, Mesh, Model, Part};
use serde::{Deserialize, Serialize};

/// The texture a shape without one of its own shows: red, green and blue stripes along U, a
/// grid and steps of brightness along V.
pub const UV_CHECK: &str = "uvcheck.bmp";

/// The name of the part a shape's mesh is written as.
pub const PART: &str = "Shape";

/// One row of nodes, in the object's frame (x right, y forward, z up; metres).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Strip {
    pub nodes: Vec<Vec3>,
}

/// How the texture's U and V are found on the shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UvMode {
    /// U along the strips (each strip's own length, so the texture keeps to both edges of a
    /// curve as a road's does), V across them.
    Strips,
    /// Seen from above: U east, V south.
    Above,
}

/// How the texture lies: metres per repeat, then turned, mirrored and moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UvMap {
    pub mode: UvMode,
    /// Metres one repeat of the texture covers along U and V.
    pub scale: [f32; 2],
    /// U and V scaled together.
    pub lock: bool,
    /// Moved by this much (in repeats).
    pub offset: [f32; 2],
    /// Turned by this many degrees.
    pub rotate: f32,
    pub mirror: [bool; 2],
}

impl Default for UvMap {
    fn default() -> UvMap {
        UvMap { mode: UvMode::Strips, scale: [2.0, 2.0], lock: true, offset: [0.0, 0.0], rotate: 0.0, mirror: [false, false] }
    }
}

impl UvMap {
    fn turned(&self, raw: Vec2) -> Vec2 {
        let (s, c) = self.rotate.to_radians().sin_cos();
        Vec2::new(raw.x * c - raw.y * s, raw.x * s + raw.y * c)
    }

    /// The texture's place of a point whose plain coordinates (metres along U and V) are `raw`.
    pub fn apply(&self, raw: Vec2) -> Vec2 {
        let q = self.turned(raw);
        let mut uv = Vec2::new(q.x / self.scale[0].max(1e-3), q.y / self.scale[1].max(1e-3));
        if self.mirror[0] {
            uv.x = -uv.x;
        }
        if self.mirror[1] {
            uv.y = -uv.y;
        }
        uv + Vec2::from(self.offset)
    }

    /// Scale and offset set so that the texture covers these points once, from 0 to 1 (the
    /// turn and the mirroring kept).
    pub fn fit(&mut self, raw: &[Vec2]) {
        if raw.is_empty() {
            return;
        }
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for r in raw {
            let q = self.turned(*r);
            lo = lo.min(q);
            hi = hi.max(q);
        }
        let size = (hi - lo).max(Vec2::splat(0.01));
        self.scale = [size.x, size.y];
        self.lock = (size.x - size.y).abs() < 1e-3;
        self.offset = [0.0, 0.0];
        let mut lo = Vec2::splat(f32::MAX);
        for r in raw {
            let q = self.apply(*r);
            lo = lo.min(q);
        }
        self.offset = [-lo.x, -lo.y];
    }

    /// U's scale set, V's following it while locked (keeping their ratio).
    pub fn set_scale_u(&mut self, u: f32) {
        let u = u.max(0.01);
        if self.lock {
            let ratio = self.scale[1] / self.scale[0].max(1e-3);
            self.scale[1] = (u * ratio).max(0.01);
        }
        self.scale[0] = u;
    }

    pub fn set_scale_v(&mut self, v: f32) {
        let v = v.max(0.01);
        if self.lock {
            let ratio = self.scale[0] / self.scale[1].max(1e-3);
            self.scale[0] = (v * ratio).max(0.01);
        }
        self.scale[1] = v;
    }
}

/// Laying the shape on what is under it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fit {
    /// Fit To Mesh: on while it is moved, its nodes and every point between them follow the
    /// road, object or ground under them.
    pub on: bool,
    /// How far above that it lies (m), so the two do not flicker through each other.
    pub offset: f32,
    /// The finest it is cut to follow what is under it (m between points).
    pub step: f32,
}

impl Default for Fit {
    fn default() -> Fit {
        Fit { on: true, offset: 0.02, step: 1.0 }
    }
}

/// A custom shape: its strips, its texture and how it lies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomShape {
    pub strips: Vec<Strip>,
    /// Its picture, a file in the object's `texture` folder; None: the UV check.
    pub texture: Option<String>,
    /// The picture's transparency, as OMSI's `[matl_alpha]` (0 none, 1 cut out, 2 blended).
    pub alpha: u8,
    pub uv: UvMap,
    pub fit: Fit,
    /// Seen from below as well as from above.
    pub two_sided: bool,
    /// Part of the road it lies on (OMSI's `[surface]`, as a junction's plate): wheels roll on
    /// it, and it is drawn over the road rather than flickering with it.
    pub surface: bool,
}

impl Default for CustomShape {
    fn default() -> CustomShape {
        CustomShape::grid(3, 3, 4.0, 4.0)
    }
}

/// A node of a shape: its strip and its place along it.
pub type NodeId = (usize, usize);

/// The most triangles a fitted shape is cut into.
const MAX_TRIANGLES: usize = 60_000;
/// The most pieces a side of one of its triangles is cut into.
const MAX_CUTS: usize = 32;

impl CustomShape {
    /// `rows` strips of `cols` nodes, `w` m across and `l` m from the first strip to the last,
    /// round the object's origin; the strips run along x.
    pub fn grid(rows: usize, cols: usize, w: f32, l: f32) -> CustomShape {
        let rows = rows.max(2);
        let cols = cols.max(2);
        let strips = (0..rows)
            .map(|r| Strip { nodes: (0..cols).map(|c| Vec3::new(-w / 2.0 + w * c as f32 / (cols - 1) as f32, -l / 2.0 + l * r as f32 / (rows - 1) as f32, 0.0)).collect() })
            .collect();
        CustomShape { strips, texture: None, alpha: 0, uv: UvMap::default(), fit: Fit::default(), two_sided: false, surface: true }
    }

    pub fn node(&self, id: NodeId) -> Option<Vec3> {
        self.strips.get(id.0)?.nodes.get(id.1).copied()
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Vec3> {
        self.strips.get_mut(id.0)?.nodes.get_mut(id.1)
    }

    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, Vec3)> + '_ {
        self.strips.iter().enumerate().flat_map(|(s, st)| st.nodes.iter().enumerate().map(move |(n, p)| ((s, n), *p)))
    }

    pub fn node_count(&self) -> usize {
        self.strips.iter().map(|s| s.nodes.len()).sum()
    }

    /// The material its mesh is drawn with.
    pub fn material(&self) -> Material {
        Material { name: "Shape".into(), color: [1.0, 1.0, 1.0, 1.0], texture: Some(self.texture.clone().unwrap_or_else(|| UV_CHECK.to_string())), alpha: self.alpha, specular: [0.0; 3], ..Default::default() }
    }

    // ------------------------------------------------------------------- strips and nodes

    /// A node put in after `id`, halfway to the next one (or as far beyond the last one as the
    /// one before it is); its id.
    pub fn insert_after(&mut self, id: NodeId) -> Option<NodeId> {
        let st = self.strips.get_mut(id.0)?;
        let p = *st.nodes.get(id.1)?;
        let q = match (st.nodes.get(id.1 + 1), id.1.checked_sub(1).and_then(|i| st.nodes.get(i))) {
            (Some(next), _) => (p + *next) * 0.5,
            (None, Some(before)) => p + (p - *before),
            (None, None) => p + Vec3::X,
        };
        st.nodes.insert(id.1 + 1, q);
        Some((id.0, id.1 + 1))
    }

    /// A node put in at `p` on the segment after `id` of its strip.
    pub fn insert_at(&mut self, id: NodeId, p: Vec3) -> Option<NodeId> {
        let st = self.strips.get_mut(id.0)?;
        if id.1 >= st.nodes.len() {
            return None;
        }
        st.nodes.insert(id.1 + 1, p);
        Some((id.0, id.1 + 1))
    }

    /// The nodes taken away (a strip left with none goes too).
    pub fn delete(&mut self, ids: &[NodeId]) {
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        for (s, n) in ids.into_iter().rev() {
            if let Some(st) = self.strips.get_mut(s).filter(|st| n < st.nodes.len()) {
                st.nodes.remove(n);
            }
        }
        self.strips.retain(|s| !s.nodes.is_empty());
    }

    /// A new strip after strip `i`: halfway to the next one, or as far beyond the last as the
    /// one before it lies (2 m aside of a lone strip). Its index.
    pub fn add_strip_after(&mut self, i: usize) -> usize {
        if self.strips.is_empty() {
            self.strips.push(Strip { nodes: vec![Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)] });
            return 0;
        }
        let i = i.min(self.strips.len() - 1);
        let base = self.strips[i].clone();
        let new = if i + 1 < self.strips.len() {
            let next = resample(&self.aligned(i + 1, i), base.nodes.len());
            Strip { nodes: base.nodes.iter().zip(&next).map(|(a, b)| (*a + *b) * 0.5).collect() }
        } else if i > 0 {
            let prev = resample(&self.aligned(i - 1, i), base.nodes.len());
            Strip { nodes: base.nodes.iter().zip(&prev).map(|(a, b)| *a + (*a - *b)).collect() }
        } else {
            let d = sideways(&base.nodes) * 2.0;
            Strip { nodes: base.nodes.iter().map(|p| *p + d).collect() }
        };
        self.strips.insert(i + 1, new);
        i + 1
    }

    /// Strip `i`'s nodes the other way round.
    pub fn reverse_strip(&mut self, i: usize) {
        if let Some(s) = self.strips.get_mut(i) {
            s.nodes.reverse();
        }
    }

    /// Strip `i` moved one place towards the first (`up`) or the last.
    pub fn move_strip(&mut self, i: usize, up: bool) -> usize {
        let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < self.strips.len()) };
        match j {
            Some(j) if i < self.strips.len() => {
                self.strips.swap(i, j);
                j
            }
            _ => i,
        }
    }

    // ------------------------------------------------------------------------ the mesh

    /// Strip `i`'s nodes in the order that runs the same way as strip `to` (reversed if they
    /// were drawn the other way round).
    fn aligned(&self, i: usize, to: usize) -> Vec<Vec3> {
        let mut n = self.strips[i].nodes.clone();
        if against(&self.strips[to].nodes, &n) {
            n.reverse();
        }
        n
    }

    /// Whether each strip runs against the one before it (so its nodes are taken from the
    /// other end): the first strip's own way decides for all.
    fn flips(&self) -> Vec<bool> {
        let mut f = vec![false; self.strips.len()];
        for i in 1..self.strips.len() {
            let prev: Vec<Vec3> = if f[i - 1] { self.strips[i - 1].nodes.iter().rev().copied().collect() } else { self.strips[i - 1].nodes.clone() };
            f[i] = against(&prev, &self.strips[i].nodes);
        }
        f
    }

    /// Each node's plain texture coordinates (metres along U and V, before the map's scale,
    /// turn, mirroring and offset).
    pub fn raw_uvs(&self) -> Vec<Vec<Vec2>> {
        match self.uv.mode {
            UvMode::Above => self.strips.iter().map(|s| s.nodes.iter().map(|p| Vec2::new(p.x, -p.y)).collect()).collect(),
            UvMode::Strips => {
                let flips = self.flips();
                let lens: Vec<f32> = self.strips.iter().map(|s| length(&s.nodes)).filter(|l| *l > 1e-4).collect();
                let mean = if lens.is_empty() { 1.0 } else { lens.iter().sum::<f32>() / lens.len() as f32 };
                let mut v = 0.0;
                let mut out = Vec::with_capacity(self.strips.len());
                for (i, s) in self.strips.iter().enumerate() {
                    if i > 0 {
                        v += gap(&self.strips[i - 1].nodes, &s.nodes);
                    }
                    let t = params(&s.nodes);
                    out.push(t.iter().map(|t| Vec2::new(if flips[i] { 1.0 - t } else { *t } * mean, v)).collect());
                }
                out
            }
        }
    }

    /// The triangles between neighbouring strips, by their nodes, each facing up (anticlockwise
    /// seen from above, unless the shape stands upright).
    pub fn triangles(&self) -> Vec<[NodeId; 3]> {
        let flips = self.flips();
        let order = |i: usize| -> Vec<usize> {
            let n = self.strips[i].nodes.len();
            if flips[i] { (0..n).rev().collect() } else { (0..n).collect() }
        };
        let mut out = Vec::new();
        for i in 1..self.strips.len() {
            let (ia, ib) = (order(i - 1), order(i));
            let pa: Vec<Vec3> = ia.iter().map(|&k| self.strips[i - 1].nodes[k]).collect();
            let pb: Vec<Vec3> = ib.iter().map(|&k| self.strips[i].nodes[k]).collect();
            for t in ladder(&pa, &pb) {
                out.push(t.map(|(in_a, k)| if in_a { (i - 1, ia[k]) } else { (i, ib[k]) }));
            }
        }
        // (one way up for all: the way most of its area faces)
        let n: Vec3 = out.iter().map(|t| {
            let p = t.map(|id| self.node(id).unwrap_or_default());
            (p[1] - p[0]).cross(p[2] - p[0])
        }).sum();
        if n.z < 0.0 {
            for t in &mut out {
                t.swap(1, 2);
            }
        }
        out
    }

    /// How many pieces each side of its triangles is cut into, so that no piece is longer
    /// than the fit's step (1 when it is not fitted).
    pub fn cuts(&self) -> usize {
        if !self.fit.on {
            return 1;
        }
        let tris = self.triangles();
        let longest = tris.iter().flat_map(|t| {
            let p = t.map(|id| self.node(id).unwrap_or_default());
            [(p[1] - p[0]).length(), (p[2] - p[1]).length(), (p[0] - p[2]).length()]
        }).fold(0.0f32, f32::max);
        let mut n = ((longest / self.fit.step.max(0.05)).ceil() as usize).clamp(1, MAX_CUTS);
        while n > 1 && tris.len() * n * n > MAX_TRIANGLES {
            n -= 1;
        }
        n
    }

    /// Its nodes laid where `fit` puts them (Fit To Mesh: on what is under them).
    pub fn fit_nodes(&mut self, fit: &dyn Fn(Vec3) -> Vec3) {
        for s in &mut self.strips {
            for p in &mut s.nodes {
                *p = fit(*p);
            }
        }
    }

    /// The shape's mesh: its triangles, cut finer and each point laid by `fit` when it is
    /// fitted; the texture's coordinates by its UV map. Seen from below too when two-sided.
    pub fn mesh(&self, fit: Option<&dyn Fn(Vec3) -> Vec3>) -> Mesh {
        let tris = self.triangles();
        let raw = self.raw_uvs();
        let cuts = if fit.is_some() { self.cuts() } else { 1 };
        let mut mesh = Mesh::default();
        let mut corner_uv: Vec<(u32, Vec2)> = Vec::new();
        let mut faces: Vec<[usize; 3]> = Vec::new();
        for t in &tris {
            let p = t.map(|id| self.node(id).unwrap_or_default());
            let r = t.map(|(s, n)| raw[s][n]);
            // (a triangle cut into `cuts`² as a grid of its two sides: row `a` of the grid holds
            // `cuts + 1 - a` points)
            let first = corner_uv.len();
            let at = |a: usize, b: usize| first + a * (cuts + 1) - a * a.saturating_sub(1) / 2 + b;
            for a in 0..=cuts {
                for b in 0..=cuts - a {
                    let (fa, fb) = (a as f32 / cuts as f32, b as f32 / cuts as f32);
                    let pos = p[0] + (p[1] - p[0]) * fa + (p[2] - p[0]) * fb;
                    let uv = r[0] + (r[1] - r[0]) * fa + (r[2] - r[0]) * fb;
                    corner_uv.push((mesh.add_vertex(pos), uv));
                }
            }
            for a in 0..cuts {
                for b in 0..cuts - a {
                    faces.push([at(a, b), at(a + 1, b), at(a, b + 1)]);
                    if a + b + 2 <= cuts {
                        faces.push([at(a + 1, b), at(a + 1, b + 1), at(a, b + 1)]);
                    }
                }
            }
        }
        for f in &faces {
            let verts = f.map(|c| corner_uv[c].0).to_vec();
            let uvs = f.map(|c| self.uv.apply(corner_uv[c].1)).to_vec();
            mesh.add_face(verts, uvs, 0);
        }
        // (the corners the triangles share made one, so that the points laid on what is under
        // them stay together)
        mesh.weld(1e-4);
        if let Some(fit) = fit {
            for p in &mut mesh.positions {
                *p = fit(*p);
            }
        }
        for f in &mut mesh.faces {
            f.smooth = true;
        }
        if self.two_sided {
            let mut back = mesh.clone();
            back.flip_normals();
            let n = mesh.positions.len() as u32;
            mesh.positions.extend(back.positions);
            for mut f in back.faces {
                for v in &mut f.verts {
                    *v += n;
                }
                mesh.faces.push(f);
            }
        }
        mesh
    }

    /// The object's model: the shape's mesh and its one material.
    pub fn model(&self, fit: Option<&dyn Fn(Vec3) -> Vec3>) -> Model {
        Model { parts: vec![Part::new(PART, self.mesh(fit))], materials: vec![self.material()] }
    }
}

/// The extra lines of an object's `.sco` with `[surface]` in them or not.
pub fn with_surface(extra: &str, on: bool) -> String {
    let mut out: String = extra.lines().filter(|l| !l.trim().eq_ignore_ascii_case("[surface]")).map(|l| format!("{l}\n")).collect();
    out = out.trim_start_matches('\n').to_string();
    if on {
        out.insert_str(0, "[surface]\n\n");
    }
    out
}

/// Whether strip `b` runs against strip `a`: its first node nearer `a`'s last.
fn against(a: &[Vec3], b: &[Vec3]) -> bool {
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    let (a0, a1, b0, b1) = (a[0], a[a.len() - 1], b[0], b[b.len() - 1]);
    (a0 - b1).length() + (a1 - b0).length() < (a0 - b0).length() + (a1 - b1).length() - 1e-4
}

fn length(p: &[Vec3]) -> f32 {
    p.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

/// How far along its strip each node lies, 0 at the first and 1 at the last (a lone node
/// stands in the middle).
fn params(p: &[Vec3]) -> Vec<f32> {
    let total = length(p);
    if p.len() < 2 || total < 1e-6 {
        return vec![0.5; p.len()];
    }
    let mut acc = 0.0;
    let mut out = vec![0.0];
    for w in p.windows(2) {
        acc += (w[1] - w[0]).length();
        out.push(acc / total);
    }
    out
}

/// The point of polyline `p` nearest `q`.
fn nearest_on(p: &[Vec3], q: Vec3) -> Vec3 {
    if p.len() == 1 {
        return p[0];
    }
    let mut best = (f32::MAX, p.first().copied().unwrap_or(q));
    for w in p.windows(2) {
        let d = w[1] - w[0];
        let t = if d.length_squared() < 1e-12 { 0.0 } else { ((q - w[0]).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
        let c = w[0] + d * t;
        let l = (c - q).length();
        if l < best.0 {
            best = (l, c);
        }
    }
    best.1
}

/// How far apart two strips lie: the mean distance of each one's nodes from the other.
fn gap(a: &[Vec3], b: &[Vec3]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let ab: f32 = b.iter().map(|q| (nearest_on(a, *q) - *q).length()).sum::<f32>() / b.len() as f32;
    let ba: f32 = a.iter().map(|q| (nearest_on(b, *q) - *q).length()).sum::<f32>() / a.len() as f32;
    (ab + ba) * 0.5
}

/// `n` points evenly along polyline `p` (by length).
fn resample(p: &[Vec3], n: usize) -> Vec<Vec3> {
    if p.len() < 2 || n < 2 {
        return vec![p.first().copied().unwrap_or_default(); n];
    }
    let t = params(p);
    (0..n)
        .map(|k| {
            let want = k as f32 / (n - 1) as f32;
            let i = t.windows(2).position(|w| want <= w[1]).unwrap_or(t.len() - 2);
            let span = (t[i + 1] - t[i]).max(1e-6);
            p[i] + (p[i + 1] - p[i]) * ((want - t[i]) / span).clamp(0.0, 1.0)
        })
        .collect()
}

/// Level and across a strip, to the left of the way it runs.
fn sideways(p: &[Vec3]) -> Vec3 {
    let d = match (p.first(), p.last()) {
        (Some(a), Some(b)) if (*b - *a).truncate().length() > 1e-4 => (*b - *a).truncate().normalize(),
        _ => glam::Vec2::X,
    };
    Vec3::new(-d.y, d.x, 0.0)
}

/// Triangles filling the space between two strips running the same way: each step takes the
/// next node of the strip that is behind along its length (the shorter diagonal on a tie), so
/// strips of different node counts meet without long slivers. Corners are (in `a`, index).
fn ladder(a: &[Vec3], b: &[Vec3]) -> Vec<[(bool, usize); 3]> {
    if a.is_empty() || b.is_empty() || (a.len() < 2 && b.len() < 2) {
        return Vec::new();
    }
    let (ta, tb) = (params(a), params(b));
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i + 1 < a.len() || j + 1 < b.len() {
        let take_a = if i + 1 >= a.len() {
            false
        } else if j + 1 >= b.len() {
            true
        } else if (ta[i + 1] - tb[j + 1]).abs() < 1e-4 {
            (a[i + 1] - b[j]).length() <= (a[i] - b[j + 1]).length()
        } else {
            ta[i + 1] < tb[j + 1]
        };
        if take_a {
            out.push([(true, i), (false, j), (true, i + 1)]);
            i += 1;
        } else {
            out.push([(true, i), (false, j), (false, j + 1)]);
            j += 1;
        }
    }
    out
}

/// The UV check picture: red, green and blue stripes along U, steps of brightness along V, a
/// grid of eighths and a white corner at (0, 0), so that the way the texture runs shows.
pub fn uv_check(size: u32) -> image::RgbaImage {
    let size = size.max(16);
    let bands = [[226u8, 52, 52], [48, 186, 72], [52, 96, 230]];
    image::RgbaImage::from_fn(size, size, |x, y| {
        let band = bands[((x * 3) / size).min(2) as usize];
        // (V in four steps, lighter towards 1)
        let step = (y * 4) / size;
        let k = [0.62, 0.76, 0.88, 1.0][step.min(3) as usize];
        let cell = size / 8;
        let line = x % cell == 0 || y % cell == 0;
        let corner = x < size / 10 && y < size / 10;
        if corner {
            image::Rgba([255, 255, 255, 255])
        } else if line {
            image::Rgba([24, 24, 28, 255])
        } else {
            image::Rgba([(band[0] as f32 * k) as u8, (band[1] as f32 * k) as u8, (band[2] as f32 * k) as u8, 255])
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area_up(mesh: &Mesh) -> f32 {
        (0..mesh.faces.len()).map(|f| mesh.face_normal(f).z * mesh.face_area(f)).sum()
    }

    fn area(mesh: &Mesh) -> f32 {
        (0..mesh.faces.len()).map(|f| mesh.face_area(f)).sum()
    }

    #[test]
    fn a_grid_fills_its_rectangle_facing_up() {
        let s = CustomShape::grid(3, 4, 6.0, 4.0);
        let tris = s.triangles();
        // (2 gaps between 3 strips, each 3 quads of 2 triangles)
        assert_eq!(tris.len(), 12);
        let m = s.mesh(None);
        assert!((area(&m) - 24.0).abs() < 1e-3, "{}", area(&m));
        assert!((area_up(&m) - 24.0).abs() < 1e-3, "all of it faces up");
    }

    #[test]
    fn strips_of_different_counts_meet_without_gaps_or_overlaps() {
        // (a trapezoid: 5 nodes at the bottom, 2 at the top)
        let mut s = CustomShape::grid(2, 2, 4.0, 3.0);
        s.strips[0] = Strip { nodes: (0..5).map(|i| Vec3::new(-4.0 + 2.0 * i as f32, -1.5, 0.0)).collect() };
        let tris = s.triangles();
        assert_eq!(tris.len(), 5, "n + m - 2 triangles");
        let m = s.mesh(None);
        // (8 at the bottom, 4 at the top, 3 high)
        assert!((area(&m) - 18.0).abs() < 1e-3, "{}", area(&m));
        assert!((area_up(&m) - 18.0).abs() < 1e-3, "no triangle turned over");
        // (each triangle has nodes of both strips: none lies along one strip)
        for t in &tris {
            assert!(t.iter().any(|n| n.0 == 0) && t.iter().any(|n| n.0 == 1), "{t:?}");
        }
    }

    #[test]
    fn a_strip_drawn_the_other_way_is_not_twisted() {
        let mut s = CustomShape::grid(2, 3, 4.0, 2.0);
        let straight = area(&s.mesh(None));
        s.reverse_strip(1);
        let m = s.mesh(None);
        assert!((area(&m) - straight).abs() < 1e-3, "{} against {}", area(&m), straight);
        assert!((area_up(&m) - straight).abs() < 1e-3);
        // (and the texture runs the same way along both strips)
        let raw = s.raw_uvs();
        assert!((raw[0][0].x - raw[1][2].x).abs() < 1e-4, "{raw:?}");
    }

    #[test]
    fn a_shape_drawn_from_the_far_side_still_faces_up() {
        let mut s = CustomShape::grid(3, 3, 4.0, 4.0);
        s.strips.reverse();
        assert!(area_up(&s.mesh(None)) > 15.9);
        for st in &mut s.strips {
            st.nodes.reverse();
        }
        assert!(area_up(&s.mesh(None)) > 15.9);
    }

    #[test]
    fn a_lone_node_makes_a_fan() {
        let mut s = CustomShape::grid(2, 4, 3.0, 2.0);
        s.strips[1].nodes = vec![Vec3::new(0.0, 1.0, 0.0)];
        assert_eq!(s.triangles().len(), 3);
        assert!((area_up(&s.mesh(None)) - 3.0).abs() < 1e-3);
    }

    #[test]
    fn uvs_run_along_the_strips_by_their_mean_length() {
        let s = CustomShape::grid(3, 3, 6.0, 4.0);
        let raw = s.raw_uvs();
        assert_eq!(raw[0][0], Vec2::new(0.0, 0.0));
        assert!((raw[0][2].x - 6.0).abs() < 1e-4);
        assert!((raw[2][1] - Vec2::new(3.0, 4.0)).length() < 1e-4, "{:?}", raw[2][1]);
        // (2 m a repeat: three repeats along, two across)
        let m = s.mesh(None);
        let hi = m.faces.iter().flat_map(|f| f.uvs.iter()).fold(Vec2::splat(f32::MIN), |a, b| a.max(*b));
        assert!((hi - Vec2::new(3.0, 2.0)).length() < 1e-4, "{hi:?}");
    }

    #[test]
    fn on_a_curve_the_texture_keeps_to_both_edges() {
        // (the inner strip shorter than the outer: both start at U 0 and end at the same U)
        let arc = |r: f32| Strip { nodes: (0..=8).map(|i| {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / 8.0;
            Vec3::new(r * a.cos(), r * a.sin(), 0.0)
        }).collect() };
        let mut s = CustomShape::grid(2, 2, 1.0, 1.0);
        s.strips = vec![arc(10.0), arc(14.0)];
        let raw = s.raw_uvs();
        assert!((raw[0][8].x - raw[1][8].x).abs() < 1e-4);
        assert!(raw[0][0].x.abs() < 1e-6 && raw[1][0].x.abs() < 1e-6);
        assert!((raw[1][0].y - 4.0).abs() < 0.01, "4 m across: {}", raw[1][0].y);
    }

    #[test]
    fn the_uv_map_turns_scales_mirrors_and_moves() {
        let mut m = UvMap { scale: [2.0, 4.0], ..Default::default() };
        assert!((m.apply(Vec2::new(2.0, 4.0)) - Vec2::new(1.0, 1.0)).length() < 1e-5);
        m.rotate = 90.0;
        // (U along the raw V once turned)
        assert!((m.apply(Vec2::new(2.0, 0.0)) - Vec2::new(0.0, 0.5)).length() < 1e-5, "{:?}", m.apply(Vec2::new(2.0, 0.0)));
        m.rotate = 0.0;
        m.mirror = [true, false];
        m.offset = [1.0, 0.25];
        assert!((m.apply(Vec2::new(2.0, 2.0)) - Vec2::new(0.0, 0.75)).length() < 1e-5);
        // (scales locked keep their ratio)
        m.lock = true;
        m.set_scale_u(4.0);
        assert_eq!(m.scale, [4.0, 8.0]);
        m.lock = false;
        m.set_scale_v(1.0);
        assert_eq!(m.scale, [4.0, 1.0]);
    }

    #[test]
    fn fit_lays_the_texture_once_over_the_shape() {
        for (rotate, mirror) in [(0.0, [false, false]), (90.0, [false, false]), (30.0, [true, false]), (180.0, [true, true])] {
            let mut s = CustomShape::grid(3, 4, 7.0, 3.0);
            s.uv.rotate = rotate;
            s.uv.mirror = mirror;
            let raw: Vec<Vec2> = s.raw_uvs().into_iter().flatten().collect();
            s.uv.fit(&raw);
            let m = s.mesh(None);
            let all: Vec<Vec2> = m.faces.iter().flat_map(|f| f.uvs.iter().copied()).collect();
            let lo = all.iter().fold(Vec2::splat(f32::MAX), |a, b| a.min(*b));
            let hi = all.iter().fold(Vec2::splat(f32::MIN), |a, b| a.max(*b));
            assert!(lo.length() < 1e-4 && (hi - Vec2::ONE).length() < 1e-4, "{rotate} {mirror:?}: {lo:?} {hi:?}");
        }
    }

    #[test]
    fn seen_from_above_the_texture_is_upright() {
        let mut s = CustomShape::grid(2, 2, 4.0, 4.0);
        s.uv.mode = UvMode::Above;
        let raw = s.raw_uvs();
        // (north is the top of the picture: V smaller)
        assert!(raw[1][0].y < raw[0][0].y);
    }

    #[test]
    fn a_fitted_shape_is_cut_finer_and_laid_on_the_surface() {
        let mut s = CustomShape::grid(2, 2, 4.0, 4.0);
        s.fit.step = 1.0;
        assert_eq!(s.cuts(), 6, "the diagonal is 5.7 m");
        // (a surface that is not flat: a bump in the middle)
        let bump = |p: Vec3| Vec3::new(p.x, p.y, 1.0 - (p.x * p.x + p.y * p.y) * 0.05);
        let m = s.mesh(Some(&bump));
        assert_eq!(m.faces.len(), 2 * 36);
        for p in &m.positions {
            assert!((p.z - bump(*p).z).abs() < 1e-5);
        }
        // (one surface: the shared corners welded, no crack along the diagonal)
        assert_eq!(m.positions.len(), 7 * 7);
        let edges = m.edge_faces();
        let open = edges.values().filter(|f| f.len() == 1).count();
        assert_eq!(open, 4 * 6, "only the outline is open");
        // (and not fitted, not cut)
        s.fit.on = false;
        assert_eq!(s.mesh(Some(&bump)).faces.len(), 2);
    }

    #[test]
    fn a_big_fitted_shape_is_not_cut_beyond_the_limit() {
        let mut s = CustomShape::grid(30, 30, 400.0, 400.0);
        s.fit.step = 0.1;
        let n = s.cuts();
        assert!(s.triangles().len() * n * n <= MAX_TRIANGLES);
    }

    #[test]
    fn two_sided_adds_the_back() {
        let mut s = CustomShape::grid(2, 2, 2.0, 2.0);
        s.two_sided = true;
        let m = s.mesh(None);
        assert_eq!(m.faces.len(), 4);
        assert!(area_up(&m).abs() < 1e-4);
    }

    #[test]
    fn nodes_and_strips_are_added_and_taken_away() {
        let mut s = CustomShape::grid(2, 3, 4.0, 2.0);
        assert_eq!(s.insert_after((0, 0)), Some((0, 1)));
        assert_eq!(s.node((0, 1)), Some(Vec3::new(-1.0, -1.0, 0.0)));
        // (after the last: as far again)
        assert_eq!(s.insert_after((1, 2)), Some((1, 3)));
        assert_eq!(s.node((1, 3)), Some(Vec3::new(4.0, 1.0, 0.0)));
        // (a strip between two lies halfway)
        let i = s.add_strip_after(0);
        assert_eq!(i, 1);
        assert!(s.strips[1].nodes.iter().all(|p| p.y.abs() < 1e-5));
        assert_eq!(s.strips[1].nodes.len(), 4);
        // (beyond the last, as far again)
        let j = s.add_strip_after(2);
        assert!(s.strips[j].nodes.iter().all(|p| (p.y - 2.0).abs() < 1e-5), "{:?}", s.strips[j]);
        s.delete(&[(0, 0), (0, 1), (0, 2), (0, 3)]);
        assert_eq!(s.strips.len(), 3, "an empty strip goes");
        assert_eq!(s.move_strip(0, false), 1);
        assert_eq!(s.move_strip(0, true), 0);
    }

    #[test]
    fn a_shape_keeps_through_its_source() {
        let mut s = CustomShape::grid(2, 3, 4.0, 2.0);
        s.texture = Some("cobbles.dds".into());
        s.uv.rotate = 45.0;
        let text = serde_json::to_string(&s).unwrap();
        let back: CustomShape = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        // (a source from before a setting existed reads with its default)
        let old: CustomShape = serde_json::from_str(r#"{"strips":[{"nodes":[[0,0,0],[1,0,0]]}]}"#).unwrap();
        assert_eq!(old.fit, Fit::default());
        assert_eq!(old.material().texture.as_deref(), Some(UV_CHECK));
    }

    #[test]
    fn surface_is_set_and_taken_away_in_the_sco_lines() {
        let on = with_surface("[onlyeditor]\n", true);
        assert!(on.starts_with("[surface]") && on.contains("[onlyeditor]"));
        assert_eq!(with_surface(&on, true).matches("[surface]").count(), 1);
        let off = with_surface(&on, false);
        assert!(!off.contains("[surface]") && off.contains("[onlyeditor]"));
    }

    #[test]
    fn the_uv_check_shows_three_stripes() {
        let img = uv_check(96);
        let px = |x: u32| img.get_pixel(x, 62).0;
        let (r, g, b) = (px(17), px(49), px(81));
        assert!(r[0] > r[1] && r[0] > r[2]);
        assert!(g[1] > g[0] && g[1] > g[2]);
        assert!(b[2] > b[0] && b[2] > b[1]);
        assert_eq!(img.get_pixel(1, 1).0, [255, 255, 255, 255]);
    }
}
