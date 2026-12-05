//! Custom shapes (nEditor's "Custom Shape"): a surface made of vertices of your own, clicked on
//! the ground or a road one by one as a lake's shore is (the first again, or Enter, closes the
//! outline). Each vertex is then a handle of its own: moved, typed in, put in on an edge, taken
//! away; holes cut out of it, and vertices inside it to shape a relief. The surface between
//! them is a constrained Delaunay triangulation of the outline, the holes and the vertices
//! inside. A texture lies on it, turned, scaled, moved and mirrored at will, or, with none
//! chosen, red, green and blue stripes that show how a texture would run. With Fit To Mesh on,
//! every point of it is laid on the road, object or ground under it (`shape_fit`), the shape
//! cut finer so that it follows a curved, banked road between its vertices too.
//!
//! A shape is an openMapper object (`editable`): its vertices are kept in its source beside the
//! `.sco`, its mesh made from them again after every change, so it can be edited again later.

use glam::{DVec2, Vec2, Vec3};
use openmapper_mesh::{Material, Mesh, Model, Part};
use serde::{Deserialize, Serialize};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

/// The texture a shape without one of its own shows: the UV test grid (`uv_grid`) of that
/// many pixels a side.
pub fn grid_name(size: u32) -> String {
    format!("uvgrid_{}.png", crate::uv_grid::size_of(size))
}

/// The rainbow a shape without a texture of its own shows by default: the hue going round once
/// along U, so the texture's run, its repeats and its stretch show at a glance.
pub const RAINBOW: &str = "uvrainbow.png";

/// What a shape (or a face of it) without a texture of its own shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// Rainbow bands along U.
    #[default]
    Rainbow,
    /// The UV test grid of named cells.
    Grid,
}

/// One of the shape's textures (the strip along the bottom of the view), a picture in the
/// object's `texture` folder, and what OMSI's `.cfg` beside it says of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeTex {
    pub file: String,
    /// Its transparency, as OMSI's `[matl_alpha]` (0 none, 1 cut out, 2 blended).
    pub alpha: u8,
    /// It gets wet in rain, holds puddles, is mapped as the ground is (`.cfg`).
    pub moisture: bool,
    pub puddles: bool,
    pub terrain_mapping: bool,
    /// What it is made of for the wheels (`[surface]` of the `.cfg`: 0 asphalt … 7 deep snow).
    pub surface: Option<i32>,
}

/// A face's own texture and mapping (its three vertices, in order).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceStyle {
    pub verts: [Vid; 3],
    /// One of the shape's textures; None: the shape's main one.
    pub tex: Option<usize>,
    pub uv: UvMap,
}

/// A face's three vertices in one order, whichever way round it is given.
pub fn face_key(t: [Vid; 3]) -> [Vid; 3] {
    let mut k = t;
    k.sort_unstable();
    k
}

/// The name of the part a shape's mesh is written as.
pub const PART: &str = "Shape";

/// A vertex of a shape: the `i`-th of outline `r` (0 the shape's own, the others holes), or
/// the `i`-th of those inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Vid {
    Ring(usize, usize),
    Inner(usize),
}

/// How the texture lies: seen from above, metres per repeat, then turned, mirrored and moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UvMap {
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
        UvMap { scale: [2.0, 2.0], lock: true, offset: [0.0, 0.0], rotate: 0.0, mirror: [false, false] }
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
            lo = lo.min(self.apply(*r));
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
    /// Fit To Mesh: on while it is moved, its vertices and every point between them follow the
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

/// A custom shape: its vertices, its texture and how it lies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomShape {
    /// Its outline (the first) and the holes cut out of it, each a closed ring of vertices in
    /// the object's frame (x right, y forward, z up; metres).
    pub rings: Vec<Vec<Vec3>>,
    /// Vertices inside it, for a relief.
    pub inner: Vec<Vec3>,
    /// Its textures, and the one it wears (None: its look, the rainbow or the UV grid).
    pub textures: Vec<ShapeTex>,
    pub main: Option<usize>,
    pub look: Look,
    /// The UV test grid's size (pixels a side).
    pub grid: u32,
    /// How its texture lies, and the faces that have one of their own.
    pub uv: UvMap,
    pub faces: Vec<FaceStyle>,
    pub fit: Fit,
    /// Seen from below as well as from above.
    pub two_sided: bool,
    /// Part of the road it lies on (OMSI's `[surface]`, as a junction's plate): wheels roll on
    /// it, and it is drawn over the road rather than flickering with it.
    pub surface: bool,
}

impl Default for CustomShape {
    fn default() -> CustomShape {
        CustomShape::outline(vec![Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0), Vec3::new(-2.0, 2.0, 0.0)])
    }
}

/// The most triangles a fitted shape is cut into.
const MAX_TRIANGLES: usize = 60_000;
/// The most pieces a side of one of its triangles is cut into.
const MAX_CUTS: usize = 32;
/// Vertices nearer than this (m, seen from above) are one.
const SAME: f64 = 1e-3;

impl CustomShape {
    /// A shape of this outline (in either direction), nothing cut out of it.
    pub fn outline(pts: Vec<Vec3>) -> CustomShape {
        CustomShape { rings: vec![pts], inner: Vec::new(), textures: Vec::new(), main: None, look: Look::Rainbow, grid: 512, uv: UvMap::default(), faces: Vec::new(), fit: Fit::default(), two_sided: false, surface: true }
    }

    pub fn vertex(&self, v: Vid) -> Option<Vec3> {
        match v {
            Vid::Ring(r, i) => self.rings.get(r)?.get(i).copied(),
            Vid::Inner(i) => self.inner.get(i).copied(),
        }
    }

    pub fn vertex_mut(&mut self, v: Vid) -> Option<&mut Vec3> {
        match v {
            Vid::Ring(r, i) => self.rings.get_mut(r)?.get_mut(i),
            Vid::Inner(i) => self.inner.get_mut(i),
        }
    }

    pub fn vertices(&self) -> impl Iterator<Item = (Vid, Vec3)> + '_ {
        let rings = self.rings.iter().enumerate().flat_map(|(r, ring)| ring.iter().enumerate().map(move |(i, p)| (Vid::Ring(r, i), *p)));
        rings.chain(self.inner.iter().enumerate().map(|(i, p)| (Vid::Inner(i), *p)))
    }

    pub fn vertex_count(&self) -> usize {
        self.rings.iter().map(Vec::len).sum::<usize>() + self.inner.len()
    }

    /// The edges of its outline and holes: (ring, the vertex it starts at, its two ends).
    pub fn edges(&self) -> impl Iterator<Item = (usize, usize, Vec3, Vec3)> + '_ {
        self.rings.iter().enumerate().flat_map(|(r, ring)| (0..ring.len()).map(move |i| (r, i, ring[i], ring[(i + 1) % ring.len()])))
    }

    /// The picture of its look (the rainbow or the UV grid).
    pub fn look_file(&self) -> String {
        match self.look {
            Look::Rainbow => RAINBOW.to_string(),
            Look::Grid => grid_name(self.grid),
        }
    }

    /// The materials its mesh is drawn with: its look's first, then one for each texture.
    pub fn materials(&self) -> Vec<Material> {
        let plain = |name: &str, file: String, alpha: u8| Material { name: name.into(), color: [1.0, 1.0, 1.0, 1.0], texture: Some(file), alpha, specular: [0.0; 3], ..Default::default() };
        let mut out = vec![plain("Look", self.look_file(), 0)];
        out.extend(self.textures.iter().enumerate().map(|(i, t)| plain(&format!("Texture{i}"), t.file.clone(), t.alpha)));
        out
    }

    /// The style a face has of its own: by its three vertices, or (once the triangles were made
    /// again another way, a vertex having moved) the style whose triangle holds its middle.
    pub fn style_of(&self, t: [Vid; 3]) -> Option<&FaceStyle> {
        let key = face_key(t);
        if let Some(s) = self.faces.iter().find(|f| f.verts == key) {
            return Some(s);
        }
        let c = t.iter().filter_map(|v| self.vertex(*v)).sum::<Vec3>().truncate() / 3.0;
        self.faces.iter().find(|f| {
            let p: Option<Vec<Vec2>> = f.verts.iter().map(|v| self.vertex(*v).map(|q| q.truncate())).collect();
            p.is_some_and(|p| in_triangle(c, p[0], p[1], p[2]))
        })
    }

    /// A face's material (in `materials`) and texture mapping.
    pub fn face_look(&self, t: [Vid; 3]) -> (u32, &UvMap) {
        let style = self.style_of(t);
        let tex = style.and_then(|s| s.tex).or(self.main);
        let material = tex.filter(|i| *i < self.textures.len()).map_or(0, |i| i as u32 + 1);
        (material, style.map_or(&self.uv, |s| &s.uv))
    }

    /// These faces given texture `tex` (None: the main one), each made a style of its own from
    /// the shape's mapping if it has none.
    pub fn set_face_tex(&mut self, faces: &[[Vid; 3]], tex: Option<usize>) {
        for f in faces {
            let key = face_key(*f);
            match self.faces.iter_mut().find(|s| s.verts == key) {
                Some(s) => s.tex = tex,
                None => self.faces.push(FaceStyle { verts: key, tex, uv: self.uv.clone() }),
            }
        }
    }

    /// These faces given this mapping (their texture kept).
    pub fn set_face_uv(&mut self, faces: &[[Vid; 3]], uv: &UvMap) {
        for f in faces {
            let key = face_key(*f);
            match self.faces.iter_mut().find(|s| s.verts == key) {
                Some(s) => s.uv = uv.clone(),
                None => self.faces.push(FaceStyle { verts: key, tex: None, uv: uv.clone() }),
            }
        }
    }

    /// These faces back to the shape's own texture and mapping.
    pub fn clear_faces(&mut self, faces: &[[Vid; 3]]) {
        let keys: Vec<[Vid; 3]> = faces.iter().map(|f| face_key(*f)).collect();
        self.faces.retain(|s| !keys.contains(&s.verts));
    }

    /// A texture added to the strip; its number.
    pub fn add_texture(&mut self, file: &str) -> usize {
        if let Some(i) = self.textures.iter().position(|t| t.file.eq_ignore_ascii_case(file)) {
            return i;
        }
        self.textures.push(ShapeTex { file: file.to_string(), ..Default::default() });
        self.textures.len() - 1
    }

    /// Texture `i` taken out of the strip: what wore it wears the main texture (or the look).
    pub fn remove_texture(&mut self, i: usize) {
        if i >= self.textures.len() {
            return;
        }
        self.textures.remove(i);
        let shift = |t: Option<usize>| match t {
            Some(j) if j == i => None,
            Some(j) if j > i => Some(j - 1),
            t => t,
        };
        self.main = shift(self.main);
        for f in &mut self.faces {
            f.tex = shift(f.tex);
        }
    }

    /// The faces' styles carried over a change of the vertices' numbers (`f`: a vertex's new
    /// number, None if it went): a style of a face that lost a vertex goes.
    fn renumber(&mut self, f: impl Fn(Vid) -> Option<Vid>) {
        self.faces.retain_mut(|s| match (f(s.verts[0]), f(s.verts[1]), f(s.verts[2])) {
            (Some(a), Some(b), Some(c)) => {
                s.verts = face_key([a, b, c]);
                true
            }
            _ => false,
        });
    }

    /// Whether a point (seen from above) is inside the shape: in its outline and in none of
    /// its holes.
    pub fn contains(&self, p: Vec2) -> bool {
        let p = p.as_dvec2();
        self.rings.iter().filter(|r| r.len() >= 3).fold(false, |inside, ring| inside ^ in_ring(ring, p))
    }

    // ------------------------------------------------------------------- vertices

    /// A vertex put in on the edge of ring `r` from its vertex `i` to the next, at `p`; its id.
    pub fn insert_on_edge(&mut self, r: usize, i: usize, p: Vec3) -> Option<Vid> {
        let ring = self.rings.get_mut(r)?;
        if i >= ring.len() {
            return None;
        }
        ring.insert(i + 1, p);
        self.renumber(|v| match v {
            Vid::Ring(q, j) if q == r && j > i => Some(Vid::Ring(q, j + 1)),
            v => Some(v),
        });
        Some(Vid::Ring(r, i + 1))
    }

    /// A vertex put in halfway along the edge after `v` (a vertex inside: none).
    pub fn insert_after(&mut self, v: Vid) -> Option<Vid> {
        let Vid::Ring(r, i) = v else { return None };
        let ring = self.rings.get(r)?;
        let (a, b) = (*ring.get(i)?, ring[(i + 1) % ring.len()]);
        self.insert_on_edge(r, i, (a + b) * 0.5)
    }

    /// A vertex inside the shape, for a relief; its id.
    pub fn add_inner(&mut self, p: Vec3) -> Vid {
        self.inner.push(p);
        Vid::Inner(self.inner.len() - 1)
    }

    /// A hole of this outline cut out of the shape (three vertices at least); its ring.
    pub fn add_hole(&mut self, pts: Vec<Vec3>) -> Option<usize> {
        if pts.len() < 3 {
            return None;
        }
        self.rings.push(pts);
        Some(self.rings.len() - 1)
    }

    /// Hole `r` (from 1 on) filled again: its vertices go.
    pub fn remove_hole(&mut self, r: usize) {
        if r == 0 || r >= self.rings.len() {
            return;
        }
        self.rings.remove(r);
        self.renumber(|v| match v {
            Vid::Ring(q, _) if q == r => None,
            Vid::Ring(q, j) if q > r => Some(Vid::Ring(q - 1, j)),
            v => Some(v),
        });
    }

    /// The vertices taken away: a hole left with fewer than three goes, the outline keeps
    /// three at least. Whether any went.
    pub fn delete(&mut self, ids: &[Vid]) -> bool {
        let gone: std::collections::BTreeSet<Vid> = ids.iter().copied().collect();
        let outline = self.rings.first().map_or(0, Vec::len);
        let outline_gone = gone.iter().filter(|v| matches!(v, Vid::Ring(0, i) if *i < outline)).count();
        // (each vertex's new number, or None)
        let mut map: std::collections::HashMap<Vid, Option<Vid>> = std::collections::HashMap::new();
        let mut rings = Vec::with_capacity(self.rings.len());
        for (r, ring) in self.rings.iter().enumerate() {
            let keep = |i: usize| !gone.contains(&Vid::Ring(r, i)) || (r == 0 && outline - outline_gone < 3);
            let kept: Vec<usize> = (0..ring.len()).filter(|i| keep(*i)).collect();
            if r > 0 && kept.len() < 3 {
                for i in 0..ring.len() {
                    map.insert(Vid::Ring(r, i), None);
                }
                continue;
            }
            let nr = rings.len();
            for i in 0..ring.len() {
                map.insert(Vid::Ring(r, i), kept.iter().position(|k| *k == i).map(|j| Vid::Ring(nr, j)));
            }
            rings.push(kept.iter().map(|i| ring[*i]).collect::<Vec<Vec3>>());
        }
        let kept_inner: Vec<usize> = (0..self.inner.len()).filter(|i| !gone.contains(&Vid::Inner(*i))).collect();
        for i in 0..self.inner.len() {
            map.insert(Vid::Inner(i), kept_inner.iter().position(|k| *k == i).map(Vid::Inner));
        }
        let before = self.vertex_count();
        self.inner = kept_inner.iter().map(|i| self.inner[*i]).collect();
        self.rings = rings;
        self.renumber(|v| map.get(&v).copied().flatten());
        self.vertex_count() != before
    }

    // ------------------------------------------------------------------------ the mesh

    /// The texture's plain coordinates (metres) of a point: seen from above, north up.
    pub fn raw_uv(p: Vec3) -> Vec2 {
        Vec2::new(p.x, -p.y)
    }

    /// Its triangles where they lie on the texture (texture coordinates), as the UV layout is
    /// drawn: the same coordinates its mesh has, cut finer or not.
    pub fn layout_triangles(&self) -> Vec<[Vec2; 3]> {
        self.triangles()
            .iter()
            .map(|t| {
                let uv = self.face_look(*t).1;
                t.map(|v| uv.apply(CustomShape::raw_uv(self.vertex(v).unwrap_or_default())))
            })
            .collect()
    }

    /// The texture turned so that U runs along the outline's longest way (its main axis, seen
    /// from above): the look's bands then lie across the shape, as along a road.
    pub fn turn_along(&mut self) {
        let pts: Vec<Vec2> = self.rings.first().map(|r| r.iter().map(|p| CustomShape::raw_uv(*p)).collect()).unwrap_or_default();
        if pts.len() < 2 {
            return;
        }
        let c = pts.iter().sum::<Vec2>() / pts.len() as f32;
        let (mut sxx, mut syy, mut sxy) = (0.0f32, 0.0f32, 0.0f32);
        for p in &pts {
            let d = *p - c;
            sxx += d.x * d.x;
            syy += d.y * d.y;
            sxy += d.x * d.y;
        }
        // (the main axis's angle in the texture's plain coordinates; U turned onto it)
        let a = 0.5 * (2.0 * sxy).atan2(sxx - syy);
        self.uv.rotate = -a.to_degrees();
    }

    pub fn raw_uvs(&self) -> Vec<Vec2> {
        self.vertices().map(|(_, p)| CustomShape::raw_uv(p)).collect()
    }

    /// The triangles between its vertices (a constrained Delaunay triangulation of the outline,
    /// the holes and the vertices inside, seen from above), each anticlockwise from above.
    pub fn triangles(&self) -> Vec<[Vid; 3]> {
        let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> = ConstrainedDelaunayTriangulation::new();
        // (whose vertex each of the triangulation's is: the first one put there)
        let mut owner: Vec<Option<Vid>> = Vec::new();
        let mut put = |cdt: &mut ConstrainedDelaunayTriangulation<Point2<f64>>, v: Vid, p: Vec3| {
            let h = cdt.insert(Point2::new(p.x as f64, p.y as f64)).ok()?;
            if owner.len() <= h.index() {
                owner.resize(h.index() + 1, None);
            }
            owner[h.index()].get_or_insert(v);
            Some(h)
        };
        for (r, ring) in self.rings.iter().enumerate().filter(|(_, r)| r.len() >= 3) {
            let handles: Vec<_> = ring.iter().enumerate().filter_map(|(i, p)| put(&mut cdt, Vid::Ring(r, i), *p)).collect();
            for k in 0..handles.len() {
                let (a, b) = (handles[k], handles[(k + 1) % handles.len()]);
                // (an outline crossing itself keeps the edges that came first)
                if a != b && cdt.can_add_constraint(a, b) {
                    cdt.add_constraint(a, b);
                }
            }
        }
        for (i, p) in self.inner.iter().enumerate() {
            if self.contains(p.truncate()) {
                put(&mut cdt, Vid::Inner(i), *p);
            }
        }
        let mut out = Vec::new();
        for f in cdt.inner_faces() {
            let vs = f.vertices();
            let pts = vs.map(|v| DVec2::new(v.position().x, v.position().y));
            let centre = (pts[0] + pts[1] + pts[2]) / 3.0;
            if !self.contains(centre.as_vec2()) || (pts[1] - pts[0]).perp_dot(pts[2] - pts[0]).abs() < SAME * SAME {
                continue;
            }
            let Some(ids) = vs.iter().map(|v| owner.get(v.fix().index()).copied().flatten()).collect::<Option<Vec<Vid>>>() else { continue };
            let mut t = [ids[0], ids[1], ids[2]];
            if (pts[1] - pts[0]).perp_dot(pts[2] - pts[0]) < 0.0 {
                t.swap(1, 2);
            }
            out.push(t);
        }
        out
    }

    /// How many pieces each side of its triangles is cut into, so that no piece is longer
    /// than the fit's step (1 when it is not fitted).
    pub fn cuts(&self, tris: &[[Vid; 3]]) -> usize {
        if !self.fit.on {
            return 1;
        }
        let longest = tris
            .iter()
            .flat_map(|t| {
                let p = t.map(|id| self.vertex(id).unwrap_or_default());
                [(p[1] - p[0]).length(), (p[2] - p[1]).length(), (p[0] - p[2]).length()]
            })
            .fold(0.0f32, f32::max);
        let mut n = ((longest / self.fit.step.max(0.05)).ceil() as usize).clamp(1, MAX_CUTS);
        while n > 1 && tris.len() * n * n > MAX_TRIANGLES {
            n -= 1;
        }
        n
    }

    /// Its vertices laid where `fit` puts them (Fit To Mesh: on what is under them).
    pub fn fit_vertices(&mut self, fit: &dyn Fn(Vec3) -> Vec3) {
        for p in self.rings.iter_mut().flatten().chain(self.inner.iter_mut()) {
            *p = fit(*p);
        }
    }

    /// The shape's mesh: its triangles, cut finer and each point laid by `fit` when it is
    /// fitted; the texture's coordinates by its UV map. Seen from below too when two-sided.
    pub fn mesh(&self, fit: Option<&dyn Fn(Vec3) -> Vec3>) -> Mesh {
        let tris = self.triangles();
        let cuts = if fit.is_some() { self.cuts(&tris) } else { 1 };
        let mut mesh = Mesh::default();
        let mut corners: Vec<u32> = Vec::new();
        let mut faces: Vec<([usize; 3], usize)> = Vec::new();
        for (ti, t) in tris.iter().enumerate() {
            let p = t.map(|id| self.vertex(id).unwrap_or_default());
            // (a triangle cut into `cuts`² as a grid of its two sides: row `a` of the grid holds
            // `cuts + 1 - a` points)
            let first = corners.len();
            let at = |a: usize, b: usize| first + a * (cuts + 1) - a * a.saturating_sub(1) / 2 + b;
            for a in 0..=cuts {
                for b in 0..=cuts - a {
                    let (fa, fb) = (a as f32 / cuts as f32, b as f32 / cuts as f32);
                    corners.push(mesh.add_vertex(p[0] + (p[1] - p[0]) * fa + (p[2] - p[0]) * fb));
                }
            }
            for a in 0..cuts {
                for b in 0..cuts - a {
                    faces.push(([at(a, b), at(a + 1, b), at(a, b + 1)], ti));
                    if a + b + 2 <= cuts {
                        faces.push(([at(a + 1, b), at(a + 1, b + 1), at(a, b + 1)], ti));
                    }
                }
            }
        }
        // (the texture lies by where the points are seen from above, before they are laid on
        // what is under them: it does not swim as the shape is laid)
        let looks: Vec<(u32, &UvMap)> = tris.iter().map(|t| self.face_look(*t)).collect();
        for (f, ti) in &faces {
            let (material, uv) = looks[*ti];
            let verts = f.map(|c| corners[c]).to_vec();
            let uvs = verts.iter().map(|v| uv.apply(CustomShape::raw_uv(mesh.positions[*v as usize]))).collect();
            mesh.add_face(verts, uvs, material);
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
        Model { parts: vec![Part::new(PART, self.mesh(fit))], materials: self.materials() }
    }
}

/// Whether `p` is in the triangle `a b c` (either way round, edges included).
fn in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let (x, y, z) = ((b - a).perp_dot(p - a), (c - b).perp_dot(p - b), (a - c).perp_dot(p - c));
    (x >= -1e-6 && y >= -1e-6 && z >= -1e-6) || (x <= 1e-6 && y <= 1e-6 && z <= 1e-6)
}

/// Whether `p` is inside the closed ring (even-odd, seen from above).
fn in_ring(ring: &[Vec3], p: DVec2) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i].truncate().as_dvec2(), ring[(i + 1) % ring.len()].truncate().as_dvec2());
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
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

#[cfg(test)]
mod tests {
    use super::*;

    fn area_up(mesh: &Mesh) -> f32 {
        (0..mesh.faces.len()).map(|f| mesh.face_normal(f).z * mesh.face_area(f)).sum()
    }

    fn area(mesh: &Mesh) -> f32 {
        (0..mesh.faces.len()).map(|f| mesh.face_area(f)).sum()
    }

    fn square(c: Vec2, h: f32) -> Vec<Vec3> {
        vec![Vec3::new(c.x - h, c.y - h, 0.0), Vec3::new(c.x + h, c.y - h, 0.0), Vec3::new(c.x + h, c.y + h, 0.0), Vec3::new(c.x - h, c.y + h, 0.0)]
    }

    #[test]
    fn an_outline_is_filled_facing_up_either_way_round() {
        // (an L: concave, so a fan from one corner would not do)
        let l = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0), Vec3::new(6.0, 2.0, 0.0), Vec3::new(2.0, 2.0, 0.0), Vec3::new(2.0, 6.0, 0.0), Vec3::new(0.0, 6.0, 0.0)];
        for pts in [l.clone(), l.iter().rev().copied().collect()] {
            let s = CustomShape::outline(pts);
            assert_eq!(s.triangles().len(), 4, "n - 2 triangles");
            let m = s.mesh(None);
            assert!((area(&m) - 20.0).abs() < 1e-3, "{}", area(&m));
            assert!((area_up(&m) - 20.0).abs() < 1e-3, "all of it faces up");
        }
    }

    #[test]
    fn a_hole_is_cut_out() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 4.0));
        assert_eq!(s.add_hole(square(Vec2::new(1.0, 0.0), 1.0)), Some(1));
        let m = s.mesh(None);
        assert!((area(&m) - (64.0 - 4.0)).abs() < 1e-3, "{}", area(&m));
        assert!((area_up(&m) - 60.0).abs() < 1e-3);
        assert!(!s.contains(Vec2::new(1.0, 0.0)) && s.contains(Vec2::new(-3.0, 0.0)));
        // (every triangle stays out of the hole)
        for t in s.triangles() {
            let c = t.iter().map(|v| s.vertex(*v).unwrap()).sum::<Vec3>() / 3.0;
            assert!(s.contains(c.truncate()));
        }
    }

    #[test]
    fn a_vertex_inside_shapes_a_relief() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        let v = s.add_inner(Vec3::new(0.5, 0.0, 1.0));
        let tris = s.triangles();
        assert_eq!(tris.len(), 4, "the inner vertex takes part");
        assert!(tris.iter().all(|t| t.contains(&v)));
        let m = s.mesh(None);
        assert!(m.positions.iter().any(|p| (p.z - 1.0).abs() < 1e-6));
        // (one outside the outline is left out of the mesh)
        s.add_inner(Vec3::new(9.0, 9.0, 0.0));
        assert_eq!(s.triangles().len(), 4);
    }

    #[test]
    fn an_outline_crossing_itself_does_not_break_the_mesh() {
        // (a bow tie)
        let s = CustomShape::outline(vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 4.0, 0.0), Vec3::new(4.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.0)]);
        let m = s.mesh(None);
        assert!(area(&m) > 0.0 && area(&m) <= 16.0 + 1e-3);
        assert!(area_up(&m) > 0.0);
    }

    #[test]
    fn vertices_are_put_in_and_taken_away() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        assert_eq!(s.insert_after(Vid::Ring(0, 0)), Some(Vid::Ring(0, 1)));
        assert_eq!(s.vertex(Vid::Ring(0, 1)), Some(Vec3::new(0.0, -2.0, 0.0)));
        assert_eq!(s.insert_after(Vid::Ring(0, 4)), Some(Vid::Ring(0, 5)));
        assert_eq!(s.vertex(Vid::Ring(0, 5)), Some(Vec3::new(-2.0, 0.0, 0.0)), "the closing edge");
        assert_eq!(s.insert_on_edge(0, 2, Vec3::new(2.0, -1.0, 0.0)), Some(Vid::Ring(0, 3)));
        assert_eq!(s.rings[0].len(), 7);
        assert!(s.delete(&[Vid::Ring(0, 1), Vid::Ring(0, 3)]));
        assert_eq!(s.rings[0].len(), 5);
        // (the outline keeps three)
        assert!(!s.delete(&[Vid::Ring(0, 0), Vid::Ring(0, 1), Vid::Ring(0, 2)]));
        assert_eq!(s.rings[0].len(), 5);
        // (a hole left with two goes)
        s.add_hole(square(Vec2::ZERO, 0.5));
        s.delete(&[Vid::Ring(1, 0), Vid::Ring(1, 1)]);
        assert_eq!(s.rings.len(), 1);
        let i = s.add_inner(Vec3::ZERO);
        assert!(s.delete(&[i]));
        assert!(s.inner.is_empty());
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
            let mut s = CustomShape::outline(vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(7.0, 1.0, 0.0), Vec3::new(5.0, 3.0, 0.0), Vec3::new(-1.0, 4.0, 0.0)]);
            s.uv.rotate = rotate;
            s.uv.mirror = mirror;
            let raw = s.raw_uvs();
            s.uv.fit(&raw);
            let m = s.mesh(None);
            let all: Vec<Vec2> = m.faces.iter().flat_map(|f| f.uvs.iter().copied()).collect();
            let lo = all.iter().fold(Vec2::splat(f32::MAX), |a, b| a.min(*b));
            let hi = all.iter().fold(Vec2::splat(f32::MIN), |a, b| a.max(*b));
            assert!(lo.length() < 1e-4 && (hi - Vec2::ONE).length() < 1e-4, "{rotate} {mirror:?}: {lo:?} {hi:?}");
        }
    }

    #[test]
    fn the_texture_runs_by_metres_seen_from_above_north_up() {
        let s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        let m = s.mesh(None);
        // (2 m a repeat: the square's 4 m are two repeats)
        let all: Vec<Vec2> = m.faces.iter().flat_map(|f| f.uvs.iter().copied()).collect();
        let lo = all.iter().fold(Vec2::splat(f32::MAX), |a, b| a.min(*b));
        let hi = all.iter().fold(Vec2::splat(f32::MIN), |a, b| a.max(*b));
        assert!((hi - lo - Vec2::splat(2.0)).length() < 1e-4);
        // (north is the top of the picture: V smaller)
        assert!(CustomShape::raw_uv(Vec3::new(0.0, 5.0, 0.0)).y < CustomShape::raw_uv(Vec3::ZERO).y);
    }

    #[test]
    fn a_fitted_shape_is_cut_finer_and_laid_on_the_surface() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        s.fit.step = 1.0;
        assert_eq!(s.cuts(&s.triangles()), 6, "the diagonal is 5.7 m");
        // (a surface that is not flat: a bump in the middle)
        let bump = |p: Vec3| Vec3::new(p.x, p.y, 1.0 - (p.x * p.x + p.y * p.y) * 0.05);
        let m = s.mesh(Some(&bump));
        assert_eq!(m.faces.len(), 2 * 36);
        for p in &m.positions {
            assert!((p.z - bump(*p).z).abs() < 1e-5);
        }
        // (one surface: the shared corners welded, no crack along the diagonal)
        assert_eq!(m.positions.len(), 7 * 7);
        let open = m.edge_faces().values().filter(|f| f.len() == 1).count();
        assert_eq!(open, 4 * 6, "only the outline is open");
        // (the texture does not move as it is laid)
        let flat = s.mesh(Some(&|p: Vec3| p));
        let uv = |m: &Mesh| m.faces.iter().flat_map(|f| f.uvs.iter().copied()).fold(Vec2::ZERO, |a, b| a + b);
        assert!((uv(&m) - uv(&flat)).length() < 1e-3);
        // (and not fitted, not cut)
        s.fit.on = false;
        assert_eq!(s.mesh(Some(&bump)).faces.len(), 2);
    }

    #[test]
    fn a_big_fitted_shape_is_not_cut_beyond_the_limit() {
        let mut s = CustomShape::outline(
            (0..40)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 40.0;
                    Vec3::new(200.0 * a.cos(), 200.0 * a.sin(), 0.0)
                })
                .collect(),
        );
        s.fit.step = 0.1;
        let tris = s.triangles();
        let n = s.cuts(&tris);
        assert!(tris.len() * n * n <= MAX_TRIANGLES);
    }

    #[test]
    fn two_sided_adds_the_back() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 1.0));
        s.two_sided = true;
        let m = s.mesh(None);
        assert_eq!(m.faces.len(), 4);
        assert!(area_up(&m).abs() < 1e-4);
    }

    #[test]
    fn a_shape_keeps_through_its_source() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 3.0));
        s.add_hole(square(Vec2::ZERO, 1.0));
        s.add_inner(Vec3::new(2.0, 2.0, 0.5));
        let t = s.add_texture("cobbles.dds");
        s.main = Some(t);
        s.textures[t].puddles = true;
        s.uv.rotate = 45.0;
        let text = serde_json::to_string(&s).unwrap();
        let back: CustomShape = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        // (a source from before a setting existed reads with its default)
        let old: CustomShape = serde_json::from_str(r#"{"rings":[[[0,0,0],[1,0,0],[0,1,0]]]}"#).unwrap();
        assert_eq!(old.fit, Fit::default());
        assert!(old.surface);
        assert_eq!(old.materials()[0].texture.as_deref(), Some(RAINBOW));
    }

    #[test]
    fn a_face_wears_its_own_texture_and_mapping() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        let tris = s.triangles();
        assert_eq!(tris.len(), 2);
        let (a, b) = (tris[0], tris[1]);
        let asphalt = s.add_texture("asphalt.dds");
        let cobbles = s.add_texture("cobbles.dds");
        assert_eq!(s.add_texture("ASPHALT.dds"), asphalt, "one texture once");
        s.main = Some(asphalt);
        let turned = UvMap { rotate: 90.0, ..Default::default() };
        s.set_face_tex(&[b], Some(cobbles));
        s.set_face_uv(&[b], &turned);
        assert_eq!(s.face_look(a), (1, &UvMap::default()));
        assert_eq!(s.face_look(b), (2, &turned));
        // (the materials: the look first, then the textures in order)
        let mats = s.materials();
        assert_eq!(mats.iter().map(|m| m.texture.clone().unwrap()).collect::<Vec<_>>(), vec![RAINBOW.to_string(), "asphalt.dds".into(), "cobbles.dds".into()]);
        let m = s.mesh(None);
        let mut used: Vec<u32> = m.faces.iter().map(|f| f.material).collect();
        used.sort_unstable();
        assert_eq!(used, vec![1, 2]);
        // (a face given back to the shape wears its main texture again)
        s.clear_faces(&[b]);
        assert_eq!(s.face_look(b).0, 1);
        // (with no texture at all, the look)
        s.main = None;
        assert_eq!(s.face_look(b).0, 0);
    }

    #[test]
    fn a_faces_style_follows_its_vertices_as_they_are_put_in_and_taken_away() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        s.add_hole(square(Vec2::new(0.0, 0.0), 0.5));
        let t = s.add_texture("grass.png");
        // (a face of the outline's corner 2 (2, 2))
        let corner = s.triangles().into_iter().find(|f| f.contains(&Vid::Ring(0, 2))).unwrap();
        s.set_face_tex(&[corner], Some(t));
        let centre = |s: &CustomShape, f: [Vid; 3]| f.iter().map(|v| s.vertex(*v).unwrap()).sum::<Vec3>() / 3.0;
        let at = centre(&s, corner);
        // (a vertex put in before it on the outline: its numbers move up, it keeps its texture)
        s.insert_on_edge(0, 0, Vec3::new(0.0, -2.0, 0.0));
        assert!(s.faces[0].verts.contains(&Vid::Ring(0, 3)));
        let now = s.triangles().into_iter().find(|f| (centre(&s, *f) - at).length() < 1e-4).expect("the same face");
        assert_eq!(s.face_look(now).0, t as u32 + 1);
        // (the hole it touched filled: it goes with the hole's vertices)
        assert!(now.iter().any(|v| matches!(v, Vid::Ring(1, _))));
        s.remove_hole(1);
        assert!(s.faces.is_empty());
        // (a vertex of a face taken away: its style goes; the others' numbers move down)
        let tris = s.triangles();
        s.set_face_tex(&[tris[0]], Some(t));
        s.set_face_tex(&[tris[1]], Some(t));
        assert!(s.delete(&[tris[0][0]]));
        assert!(s.faces.iter().all(|f| f.verts.iter().all(|v| s.vertex(*v).is_some())), "{:?}", s.faces);
    }

    #[test]
    fn a_texture_taken_out_of_the_strip_hands_its_faces_to_the_main_one() {
        let mut s = CustomShape::outline(square(Vec2::ZERO, 2.0));
        let tris = s.triangles();
        let (a, b, c) = (s.add_texture("a.png"), s.add_texture("b.png"), s.add_texture("c.png"));
        s.main = Some(c);
        s.set_face_tex(&[tris[0]], Some(b));
        s.set_face_tex(&[tris[1]], Some(a));
        s.remove_texture(b);
        assert_eq!(s.main, Some(1), "c moved down");
        assert_eq!(s.face_look(tris[0]).0, 2, "b's face wears the main one");
        assert_eq!(s.face_look(tris[1]).0, 1, "a kept");
    }

    #[test]
    fn a_new_shapes_bands_lie_across_its_length() {
        // (long and thin, running north-east, north, east and south-east)
        for deg in [45.0f32, 90.0, 0.0, -30.0, 120.0] {
            let d = Vec2::new(deg.to_radians().cos(), deg.to_radians().sin());
            let n = Vec2::new(-d.y, d.x);
            let pts: Vec<Vec3> = [(-10.0, -1.0), (10.0, -1.0), (10.0, 1.0), (-10.0, 1.0)].iter().map(|(a, b)| (d * *a + n * *b).extend(0.0)).collect();
            let mut s = CustomShape::outline(pts);
            s.turn_along();
            // (U changes along the length, not across it)
            let uv = |p: Vec2| s.uv.apply(CustomShape::raw_uv(p.extend(0.0)));
            let along = (uv(d * 10.0) - uv(-d * 10.0)).x.abs();
            let across = (uv(n) - uv(-n)).x.abs();
            assert!(along > 9.9 && across < 1e-3, "{deg}: {along} {across} (turned {})", s.uv.rotate);
        }
    }

    #[test]
    fn surface_is_set_and_taken_away_in_the_sco_lines() {
        let on = with_surface("[onlyeditor]\n", true);
        assert!(on.starts_with("[surface]") && on.contains("[onlyeditor]"));
        assert_eq!(with_surface(&on, true).matches("[surface]").count(), 1);
        let off = with_surface(&on, false);
        assert!(!off.contains("[surface]") && off.contains("[onlyeditor]"));
    }
}
