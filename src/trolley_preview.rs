//! A wire set seen before it is laid: a few pieces of street (a straight, a bend, a frog, a
//! crossing, a junction) wired with it as the map would be: the set's own wire spline built
//! along the wire as the map lays it (`render::build_spline`), its own mast or span wire where
//! `trolley_style::supports` puts them, its frog, insulator and crossing piece where
//! `trolley_kit::marks` finds their places, each drawn from its model's meshes, coloured by
//! their pictures. Drawn here on the CPU, in an egui painter: a view turned with the mouse,
//! and small pictures for the picker. Models still being read are posts until they come.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::epaint::{Mesh as EMesh, Vertex};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use glam::{DVec2, DVec3, Mat4, Vec3};
use omsi_geometry::MeshData;
use omsi_map::MapSpline;

use crate::assets::{Assets, ObjectModel, SplineModel};
use crate::i18n::tr;
use crate::icons::Icon;
use crate::install::Roots;
use crate::theme::pal;
use crate::trolley::{Span, Wire};
use crate::trolley_kit::{KitDef, Role};
use crate::trolley_style::{Piece, Style};

/// A piece of street to see the wire set on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Scene {
    #[default]
    Straight,
    Curve,
    Frog,
    Crossing,
    Junction,
}

impl Scene {
    pub const ALL: [Scene; 5] = [Scene::Straight, Scene::Curve, Scene::Frog, Scene::Crossing, Scene::Junction];

    pub fn name(self) -> &'static str {
        match self {
            Scene::Straight => tr("Straight", "Прямая"),
            Scene::Curve => tr("Bend", "Поворот"),
            Scene::Frog => tr("Frog", "Стрелка"),
            Scene::Crossing => tr("Crossing", "Пересечение"),
            Scene::Junction => tr("Junction", "Перекрёсток"),
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Scene::Straight => tr("A two-way street wired both ways, a section insulator in one wire", "Двусторонняя улица с проводами в обе стороны, секционный изолятор в одном из них"),
            Scene::Curve => tr("A right-angle bend: the supports stand closer, so the wire keeps over the lane", "Поворот под прямым углом: опоры стоят чаще, чтобы провод держался над полосой"),
            Scene::Frog => tr("A branch leaving the line: a frog where the wire splits", "Ответвление от линии: стрелка там, где провод расходится"),
            Scene::Crossing => tr("Two wired streets crossing: a crossing piece where the wires cross", "Пересечение двух улиц с проводами: крестовина там, где провода пересекаются"),
            Scene::Junction => tr("A T junction: right turns in and out, a frog at each", "Т-образный перекрёсток: правые повороты туда и обратно, стрелка на каждом"),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Scene::Straight => Icon::Straighten,
            Scene::Curve => Icon::Arc,
            Scene::Frog => Icon::Split,
            Scene::Crossing => Icon::Shuffle,
            Scene::Junction => Icon::Junction,
        }
    }
}

/// What is drawn: the flat things on the ground in their order, then the rest sorted by
/// distance (triangles and lines; lines are wires thinner than a pixel at a distance).
#[derive(Default)]
pub struct Look {
    flat: Vec<Tri>,
    tris: Vec<Tri>,
    lines: Vec<Line3>,
    pub lo: Vec3,
    pub hi: Vec3,
    /// A wire and the road under it: the wire's height, drawn and labelled.
    pub height: Option<(Vec3, Vec3)>,
    /// How many supports, frogs, insulators and crossings it shows.
    pub counts: [usize; 4],
}

#[derive(Clone, Copy)]
struct Tri {
    p: [Vec3; 3],
    c: Color32,
}

#[derive(Clone, Copy)]
struct Line3 {
    a: Vec3,
    b: Vec3,
    w: f32,
    c: Color32,
}

const ASPHALT: Color32 = Color32::from_rgb(74, 76, 80);
const KERB: Color32 = Color32::from_rgb(170, 170, 162);
const PAINT: Color32 = Color32::from_rgb(225, 225, 215);
const GRASS: Color32 = Color32::from_rgb(96, 122, 78);
/// A model still being read, and the game's own wire where no wire spline shows it.
const WAITING: Color32 = Color32::from_rgb(150, 150, 150);
const GAME_WIRE: Color32 = Color32::from_rgb(90, 200, 235);
/// Half the width of a two-lane street (m), and where its lanes' middles are.
const HALF: f64 = 3.5;
const LANE: f64 = 1.75;

fn piece(x: f64, y: f64, heading: f64, length: f64, radius: f64) -> MapSpline {
    MapSpline { pos: [x, y, 0.0], heading, length, radius, ..Default::default() }
}

/// The end of a piece, where the next one starts, and its heading there.
fn after(p: &MapSpline, length: f64, radius: f64) -> MapSpline {
    let c = omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO);
    let e = c.point_at(p.length);
    piece(e.x, e.y, c.heading_at(p.length), length, radius)
}

/// Points of a wire `x` right of a piece's line, `height` over it, from `a` to `b` m along it
/// (backwards when `b` < `a`).
fn along(p: &MapSpline, x: f64, height: f64, a: f64, b: f64) -> Vec<DVec3> {
    let c = omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO);
    let turn = if p.radius != 0.0 { (p.length / p.radius).abs().to_degrees() } else { 0.0 };
    let n = (((b - a).abs() / 4.0).ceil() as usize).max((turn / 4.0).ceil() as usize).max(1);
    (0..=n).map(|i| c.offset_point(a + (b - a) * i as f64 / n as f64, x, height)).collect()
}

/// A stretch of a span: `x` right of a piece, from `a` to `b` m along it.
type Seg = (MapSpline, f64, f64, f64);

/// A span of a scene: its section and the stretches it runs along.
struct SpanDef {
    section: i32,
    segs: Vec<Seg>,
}

impl SpanDef {
    fn points(&self, height: f64) -> Vec<DVec3> {
        let mut pts: Vec<DVec3> = Vec::new();
        for (p, x, a, b) in &self.segs {
            let more = along(p, *x, height, *a, *b);
            let skip = usize::from(!pts.is_empty());
            pts.extend_from_slice(&more[skip..]);
        }
        pts
    }
}

/// The streets of a scene (pieces and the pairs of wires over each, across its way) and its
/// spans.
fn layout(scene: Scene) -> (Vec<(MapSpline, Vec<f64>)>, Vec<SpanDef>) {
    let span = |section: i32, segs: Vec<Seg>| SpanDef { section, segs };
    let both = vec![LANE, -LANE];
    match scene {
        Scene::Straight => {
            let p = piece(0.0, -35.0, 0.0, 70.0, 0.0);
            // (one way in two sections: an insulator where they meet)
            let spans = vec![span(1, vec![(p.clone(), LANE, 0.0, 35.0)]), span(2, vec![(p.clone(), LANE, 35.0, 70.0)]), span(1, vec![(p.clone(), -LANE, 70.0, 0.0)])];
            (vec![(p, both)], spans)
        }
        Scene::Curve => {
            let a = piece(-14.0, -34.0, 0.0, 18.0, 0.0);
            let b = after(&a, 25.0 * std::f64::consts::FRAC_PI_2, 25.0);
            let c = after(&b, 18.0, 0.0);
            let mut spans = Vec::new();
            for p in [&a, &b, &c] {
                spans.push(span(1, vec![(p.clone(), LANE, 0.0, p.length)]));
                spans.push(span(1, vec![(p.clone(), -LANE, p.length, 0.0)]));
            }
            (vec![(a, both.clone()), (b, both.clone()), (c, both)], spans)
        }
        Scene::Frog => {
            let main = piece(0.0, -34.0, 0.0, 64.0, 0.0);
            let b1 = piece(0.0, -6.0, 0.0, 14.0 * std::f64::consts::FRAC_PI_2, 14.0);
            let b2 = after(&b1, 18.0, 0.0);
            let spans = vec![
                span(1, vec![(main.clone(), LANE, 0.0, 28.0)]),
                span(1, vec![(main.clone(), LANE, 28.0, 64.0)]),
                span(1, vec![(main.clone(), -LANE, 64.0, 0.0)]),
                span(1, vec![(b1.clone(), LANE, 0.0, b1.length), (b2.clone(), LANE, 0.0, b2.length)]),
            ];
            (vec![(main, both), (b1, vec![LANE]), (b2, vec![LANE])], spans)
        }
        Scene::Crossing => {
            // (each street in two pieces meeting where they cross: no span wire stands in the
            // middle of the other street)
            let mut roads = Vec::new();
            let mut spans = Vec::new();
            for (x, y, hd) in [(0.0, -32.0, 0.0), (-32.0, 0.0, 90.0)] {
                let p1 = piece(x, y, hd, 32.0, 0.0);
                let p2 = after(&p1, 32.0, 0.0);
                spans.push(span(1, vec![(p1.clone(), LANE, 0.0, 32.0), (p2.clone(), LANE, 0.0, 32.0)]));
                spans.push(span(1, vec![(p2.clone(), -LANE, 32.0, 0.0), (p1.clone(), -LANE, 32.0, 0.0)]));
                roads.push((p1, both.clone()));
                roads.push((p2, both.clone()));
            }
            (roads, spans)
        }
        Scene::Junction => {
            // the main street east, the stem south from it; the right turns in and out leave
            // and join the eastbound wire with a frog each
            let m1 = piece(-40.0, 0.0, 90.0, 40.0, 0.0);
            let m2 = after(&m1, 40.0, 0.0);
            let stem = piece(0.0, -HALF, 180.0, 40.0, 0.0);
            let r = 8.0 - LANE;
            let turn_in = piece(-8.0, -LANE, 90.0, r * std::f64::consts::FRAC_PI_2, r);
            let turn_out = piece(LANE, -8.0, 0.0, r * std::f64::consts::FRAC_PI_2, r);
            let spans = vec![
                span(1, vec![(m1.clone(), LANE, 0.0, 32.0)]),
                span(1, vec![(m1.clone(), LANE, 32.0, 40.0), (m2.clone(), LANE, 0.0, 8.0)]),
                span(1, vec![(m2.clone(), LANE, 8.0, 40.0)]),
                span(1, vec![(m2.clone(), -LANE, 40.0, 0.0), (m1.clone(), -LANE, 40.0, 0.0)]),
                span(1, vec![(turn_in.clone(), 0.0, 0.0, turn_in.length)]),
                span(1, vec![(stem.clone(), LANE, 8.0 - HALF, 40.0)]),
                span(1, vec![(stem.clone(), -LANE, 40.0, 8.0 - HALF)]),
                span(1, vec![(turn_out.clone(), 0.0, 0.0, turn_out.length)]),
            ];
            (vec![(m1, both.clone()), (m2, both.clone()), (stem, both)], spans)
        }
    }
}

fn v3(p: DVec3) -> Vec3 {
    p.as_vec3()
}

/// A face's colour lit from the upper left, both sides alike.
fn lit(c: [f32; 3], n: Vec3) -> Color32 {
    let l = Vec3::new(-0.45, -0.55, 0.7).normalize();
    let k = 0.42 + 0.58 * n.normalize_or_zero().dot(l).abs();
    let f = |v: f32| ((v * k).clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}

/// A wire set's own models, as far as they have been read: what the previews draw.
#[derive(Clone)]
pub struct Parts {
    pub kit: KitDef,
    pub style: Style,
    /// The wire spline's pair of wires: their middle across its line, spacing, height.
    pub profile: Option<(f64, f64, f64)>,
    pub wire: Option<Arc<SplineModel>>,
    pub objects: HashMap<Piece, Arc<ObjectModel>>,
    /// The average colour of each picture the models show.
    colors: HashMap<PathBuf, [f32; 3]>,
    /// A model or picture still being read (the parts are made again until all are there).
    pub waiting: bool,
    /// What they are: the kit and what of it is there (pictures are made again when it changes).
    pub key: String,
}

impl Parts {
    /// The parts of a kit with nothing of it read (the layout only: tests, no assets).
    pub fn bare(kit: &KitDef, profile: Option<(f64, f64, f64)>) -> Parts {
        Parts { style: kit.style(profile), profile, kit: kit.clone(), wire: None, objects: HashMap::new(), colors: HashMap::new(), waiting: false, key: kit.text() }
    }

    /// The colour of a material: its picture's average, tinted by its own colour.
    fn color(&self, m: Option<&crate::assets::Material>) -> [f32; 3] {
        let Some(m) = m else { return [0.6; 3] };
        let t = m.texture.as_ref().and_then(|p| self.colors.get(p)).copied().unwrap_or([1.0; 3]);
        [t[0] * m.color[0], t[1] * m.color[1], t[2] * m.color[2]]
    }
}

/// A wire spline's pair of wires: their middle across its line, spacing, height.
type Profile = (f64, f64, f64);

/// A set's parts read in as they come, kept while the set is the same.
#[derive(Default)]
pub struct Models {
    parts: Option<Parts>,
    /// The wire spline's profile, read once for each wire spline.
    profile: Option<(String, Option<Profile>)>,
    colors: HashMap<PathBuf, [f32; 3]>,
}

impl Models {
    /// The parts of `kit`: read again while some are still coming, or the set changed.
    pub fn get(&mut self, kit: &KitDef, roots: Option<&Roots>, assets: Option<&mut Assets>) -> &Parts {
        let fresh = self.parts.as_ref().is_some_and(|p| p.kit == *kit && !p.waiting);
        if !fresh {
            if self.profile.as_ref().is_none_or(|p| p.0 != kit.wire) {
                self.profile = Some((kit.wire.clone(), roots.and_then(|r| kit.profile(r))));
            }
            let profile = self.profile.as_ref().and_then(|p| p.1);
            let mut parts = Parts::bare(kit, profile);
            if let Some(a) = assets {
                read(&mut parts, a, &mut self.colors);
            }
            parts.colors = self.colors.clone();
            self.parts = Some(parts);
        }
        self.parts.as_ref().unwrap()
    }
}

/// The models of a kit and their pictures' colours, as far as they are there.
fn read(parts: &mut Parts, a: &mut Assets, colors: &mut HashMap<PathBuf, [f32; 3]>) {
    let mut there = String::new();
    let mut textures: Vec<PathBuf> = Vec::new();
    for r in Role::ALL {
        let f = parts.kit.file(r).to_string();
        if f.is_empty() {
            continue;
        }
        let (got, failed) = if r.spline() {
            let m = a.spline(&f);
            if let Some(m) = &m {
                textures.extend(m.materials.iter().filter_map(|t| t.texture.clone()));
                parts.wire = Some(m.clone());
            }
            (m.is_some(), a.spline_failed(&f))
        } else {
            let m = a.object(&f);
            if let (Some(m), Some(p)) = (&m, r.piece()) {
                textures.extend(m.parts.iter().flat_map(|q| q.materials.iter().filter_map(|t| t.texture.clone())));
                parts.objects.insert(p, m.clone());
            }
            (m.is_some(), a.object_failed(&f))
        };
        parts.waiting |= !got && !failed;
        there.push(if got { '1' } else { '0' });
    }
    for t in textures {
        if colors.contains_key(&t) {
            continue;
        }
        match a.texture(&t) {
            Some(img) => {
                colors.insert(t, average(&img.image));
            }
            None if a.texture_failed(&t) => {
                colors.insert(t, [0.7; 3]);
            }
            None => parts.waiting = true,
        }
    }
    parts.key = format!("{}{there}{}", parts.kit.text(), colors.len());
}

/// A picture's average colour (a few hundred of its pixels).
fn average(img: &omsi_texture::Image) -> [f32; 3] {
    let n = (img.width as usize * img.height as usize).max(1);
    let step = (n / 400).max(1);
    let mut sum = [0.0f32; 3];
    let mut k = 0.0;
    for i in (0..n).step_by(step) {
        let p = &img.rgba[i * 4..i * 4 + 4];
        // (a cut-out's holes are not its colour)
        if p[3] < 64 {
            continue;
        }
        for c in 0..3 {
            sum[c] += (p[c] as f32 / 255.0).powf(2.2);
        }
        k += 1.0;
    }
    if k == 0.0 {
        return [0.7; 3];
    }
    sum.map(|s| (s / k).powf(1.0 / 2.2))
}

impl Look {
    fn bound(&mut self, p: Vec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }

    /// A model's meshes with `m` placing them; nothing of them under `floor` (a pole's foot
    /// reaching down for the ground beside an embankment).
    fn meshes(&mut self, meshes: &[(&MeshData, &[crate::assets::Material])], parts: &Parts, m: Mat4, floor: Option<f32>) {
        let at = |p: Vec3| {
            let q = m.transform_point3(p);
            match floor {
                Some(f) => q.with_z(q.z.max(f)),
                None => q,
            }
        };
        for (mesh, mats) in meshes {
            for &(first, count, slot) in &mesh.ranges {
                let col = parts.color(mats.get(slot as usize));
                for t in mesh.indices[first as usize..(first + count) as usize].chunks(3) {
                    if t.len() < 3 {
                        continue;
                    }
                    let p = [at(mesh.positions[t[0] as usize]), at(mesh.positions[t[1] as usize]), at(mesh.positions[t[2] as usize])];
                    let n = (p[1] - p[0]).cross(p[2] - p[0]);
                    if n.length_squared() < 1e-14 {
                        continue;
                    }
                    self.tris.push(Tri { p, c: lit(col, n) });
                    for q in p {
                        self.bound(q);
                    }
                }
            }
        }
    }

    /// A piece of the set put with its origin at `pos`, its +y toward `heading`: its model, or
    /// a post while it is being read.
    fn place(&mut self, parts: &Parts, piece: Piece, pos: DVec3, heading: f64) {
        let turn = if piece == Piece::Mast { parts.kit.turn } else { 0.0 };
        let support = matches!(piece, Piece::Mast | Piece::Span);
        match parts.objects.get(&piece) {
            Some(model) => {
                let q = crate::gizmo::object_quat([heading + turn, 0.0, 0.0]).as_quat();
                let m = Mat4::from_rotation_translation(q, v3(pos));
                let meshes: Vec<(&MeshData, &[crate::assets::Material])> = model.parts.iter().filter(|p| p.visible.is_none()).map(|p| (&p.mesh, p.materials.as_slice())).collect();
                self.meshes(&meshes, parts, m, support.then_some(pos.z as f32));
            }
            None => {
                let top = if support { parts.style.height + 1.0 } else { 0.4 };
                self.lines.push(Line3 { a: v3(pos), b: v3(pos) + Vec3::Z * top as f32, w: 0.2, c: WAITING });
            }
        }
    }

    /// A stretch of the set's wire spline: laid as the map lays it, a copy of the piece moved
    /// over the lane.
    fn wire(&mut self, parts: &Parts, model: &SplineModel, (p, x, a, b): &Seg) {
        let (a, b) = (a.min(*b), a.max(*b));
        if b - a < 0.05 {
            return;
        }
        let c = omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO);
        let start = c.point_at(a);
        let cut = MapSpline { pos: [start.x, start.y, start.z], heading: c.heading_at(a), length: b - a, ..p.clone() };
        let mid = parts.profile.map(|q| q.0).unwrap_or(0.0);
        let Some((mut s, at)) = crate::trolley_kit::sideways(&cut, DVec2::ZERO, x - mid) else { return };
        s.pos = [at.x, at.y, s.pos[2]];
        let Some(mesh) = crate::render::build_spline(model, &s, DVec2::ZERO) else { return };
        self.meshes(&[(&mesh, model.materials.as_slice())], parts, Mat4::IDENTITY, None);
    }

    /// A street piece's surface, its kerbs and its middle line.
    fn street(&mut self, p: &MapSpline) {
        let c = omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO);
        let n = ((p.length / 2.0).ceil() as usize).max(2);
        let pt = |s: f64, x: f64| v3(c.offset_point(s, x, 0.0));
        for i in 0..n {
            let (a, b) = (p.length * i as f64 / n as f64, p.length * (i + 1) as f64 / n as f64);
            let q = [pt(a, -HALF), pt(a, HALF), pt(b, HALF), pt(b, -HALF)];
            self.flat.push(Tri { p: [q[0], q[1], q[2]], c: ASPHALT });
            self.flat.push(Tri { p: [q[0], q[2], q[3]], c: ASPHALT });
            for q in q {
                self.bound(q);
            }
        }
        for x in [-HALF, HALF] {
            let pts = along(p, x, 0.02, 0.0, p.length);
            for w in pts.windows(2) {
                self.lines.push(Line3 { a: v3(w[0]), b: v3(w[1]), w: 0.15, c: KERB });
            }
        }
        // (dashes along the middle)
        let mut s = 1.0;
        while s + 3.0 <= p.length {
            self.lines.push(Line3 { a: pt(s, 0.0) + Vec3::Z * 0.02, b: pt(s + 3.0, 0.0) + Vec3::Z * 0.02, w: 0.12, c: PAINT });
            s += 9.0;
        }
    }
}

/// A scene wired with a wire set's own models, as it will be laid.
pub fn look(parts: &Parts, scene: Scene) -> Look {
    let st = &parts.style;
    let mut l = Look { lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN), ..Default::default() };
    let (roads, defs) = layout(scene);
    for (p, _) in &roads {
        l.street(p);
    }
    let mut w = Wire { spacing: st.spacing, ..Wire::default() };
    w.spans = defs.iter().map(|d| Span { section: d.section, points: d.points(st.height), ..Default::default() }).collect();
    // the wire: the set's wire spline along every stretch, and a line a wire thick where each of
    // its wires is (thinner than a pixel at a distance); without a wire spline, the game's wire
    // alone, light
    if let Some(model) = &parts.wire {
        for d in &defs {
            for seg in &d.segs {
                l.wire(parts, model, seg);
            }
        }
    }
    let line_colour = match (&parts.wire, parts.kit.wire.trim().is_empty()) {
        (Some(m), _) => lit(parts.color(m.materials.first()), Vec3::Z),
        (None, true) => GAME_WIRE,
        (None, false) => WAITING,
    };
    for x in [-st.spacing / 2.0, st.spacing / 2.0] {
        for sp in &w.spans {
            for s in sp.points.windows(2) {
                let d = (s[1] - s[0]).truncate().normalize_or_zero();
                let side = DVec3::new(d.y, -d.x, 0.0) * x;
                l.lines.push(Line3 { a: v3(s[0] + side), b: v3(s[1] + side), w: 0.012, c: line_colour });
            }
        }
    }
    for (p, pairs) in &roads {
        let c = omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO);
        let at = |s: f64| (c.point_at(s), c.heading_at(s));
        for s in crate::trolley_style::supports(st, &at, p.length, p.radius, pairs) {
            l.place(parts, s.piece, s.pos, s.heading);
            l.counts[0] += 1;
        }
    }
    // the frogs, insulators and crossings where the kit's would go
    for (file, at, heading) in crate::trolley_kit::marks(&w, &parts.kit) {
        let (piece, n) = if file == parts.kit.frog.trim() {
            (Piece::Frog, 1)
        } else if file == parts.kit.insulator.trim() {
            (Piece::Insulator, 2)
        } else {
            (Piece::Crossing, 3)
        };
        l.place(parts, piece, at, heading);
        l.counts[n] += 1;
    }
    for ln in &l.lines.clone() {
        l.bound(ln.a);
        l.bound(ln.b);
    }
    // (the wire's height, by the first wire's start)
    if let Some(p) = w.spans.first().and_then(|s| s.points.first()) {
        l.height = Some((v3(*p), v3(*p).with_z(0.0)));
    }
    l
}

/// How the view is turned: round the scene (yaw), up from the street (pitch), how near.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for Orbit {
    fn default() -> Orbit {
        Orbit { yaw: 0.65, pitch: 0.42, zoom: 1.0 }
    }
}

/// The camera of a view: its eye and axes, and how a point lands on the screen.
struct Cam {
    eye: Vec3,
    fwd: Vec3,
    right: Vec3,
    up: Vec3,
    focal: f32,
    centre: Pos2,
}

const NEAR: f32 = 0.1;

impl Cam {
    fn new(look: &Look, o: &Orbit, rect: Rect) -> Cam {
        let (lo, hi) = if look.lo.x <= look.hi.x { (look.lo, look.hi) } else { (Vec3::ZERO, Vec3::ONE) };
        let c = (lo + hi) * 0.5;
        let radius = ((hi - lo).length() * 0.5).max(1.0);
        let fov = 38f32.to_radians();
        let aspect = (rect.width() / rect.height().max(1.0)).clamp(0.5, 2.5);
        // (far enough that the scene fills the narrower side)
        let d = radius / (fov * 0.5).sin() / aspect.clamp(0.75, 1.0) * 0.7 * o.zoom;
        let dir = Vec3::new(o.pitch.cos() * o.yaw.sin(), -o.pitch.cos() * o.yaw.cos(), o.pitch.sin());
        let eye = c + dir * d;
        let fwd = (c - eye).normalize();
        let right = fwd.cross(Vec3::Z).normalize_or(Vec3::X);
        let up = right.cross(fwd);
        Cam { eye, fwd, right, up, focal: rect.height() * 0.5 / (fov * 0.5).tan(), centre: rect.center() }
    }

    fn depth(&self, p: Vec3) -> f32 {
        (p - self.eye).dot(self.fwd)
    }

    fn project(&self, p: Vec3) -> Option<Pos2> {
        let r = p - self.eye;
        let z = r.dot(self.fwd);
        (z > NEAR).then(|| Pos2::new(self.centre.x + r.dot(self.right) * self.focal / z, self.centre.y - r.dot(self.up) * self.focal / z))
    }
}

/// The scene drawn into `rect` as a mesh (wires never thinner than `min_px`).
fn mesh(look: &Look, o: &Orbit, rect: Rect, min_px: f32) -> EMesh {
    let cam = Cam::new(look, o, rect);
    let mut m = EMesh::default();
    let tri = |m: &mut EMesh, p: [Pos2; 3], c: Color32| {
        let i = m.vertices.len() as u32;
        for q in p {
            m.vertices.push(Vertex { pos: q, uv: egui::epaint::WHITE_UV, color: c });
        }
        m.indices.extend([i, i + 1, i + 2]);
    };
    // the ground round it, in squares (those behind the eye left out)
    let (lo, hi) = (look.lo - Vec3::splat(25.0), look.hi + Vec3::splat(25.0));
    let n = 12;
    for i in 0..n {
        for j in 0..n {
            let x = |k: usize| lo.x + (hi.x - lo.x) * k as f32 / n as f32;
            let y = |k: usize| lo.y + (hi.y - lo.y) * k as f32 / n as f32;
            let q = [Vec3::new(x(i), y(j), 0.0), Vec3::new(x(i + 1), y(j), 0.0), Vec3::new(x(i + 1), y(j + 1), 0.0), Vec3::new(x(i), y(j + 1), 0.0)];
            if let [Some(a), Some(b), Some(c), Some(d)] = q.map(|p| cam.project(p)) {
                tri(&mut m, [a, b, c], GRASS);
                tri(&mut m, [a, c, d], GRASS);
            }
        }
    }
    for t in &look.flat {
        if let [Some(a), Some(b), Some(c)] = t.p.map(|p| cam.project(p)) {
            tri(&mut m, [a, b, c], t.c);
        }
    }
    // the rest, farthest first
    enum Item {
        T(usize),
        L(usize),
    }
    let mut items: Vec<(f32, Item)> = Vec::with_capacity(look.tris.len() + look.lines.len());
    for (i, t) in look.tris.iter().enumerate() {
        items.push((cam.depth((t.p[0] + t.p[1] + t.p[2]) / 3.0), Item::T(i)));
    }
    for (i, l) in look.lines.iter().enumerate() {
        // (a line on the ground goes under what stands on it)
        let lift = if l.a.z < 0.1 && l.b.z < 0.1 { 1000.0 } else { 0.0 };
        items.push((cam.depth((l.a + l.b) * 0.5) + lift, Item::L(i)));
    }
    items.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, it) in items {
        match it {
            Item::T(i) => {
                let t = &look.tris[i];
                if let [Some(a), Some(b), Some(c)] = t.p.map(|p| cam.project(p)) {
                    tri(&mut m, [a, b, c], t.c);
                }
            }
            Item::L(i) => {
                let l = &look.lines[i];
                let (Some(a), Some(b)) = (cam.project(l.a), cam.project(l.b)) else { continue };
                let z = cam.depth((l.a + l.b) * 0.5).max(NEAR);
                let px = l.w * cam.focal / z;
                let w = px.max(min_px);
                // (thinner than the least width: fainter)
                let alpha = (px / min_px).clamp(0.45, 1.0);
                let d = b - a;
                if d.length_sq() < 1e-6 {
                    continue;
                }
                let n = Vec2::new(-d.y, d.x).normalized() * (w * 0.5);
                let c = l.c.gamma_multiply(alpha);
                tri(&mut m, [a - n, a + n, b + n], c);
                tri(&mut m, [a - n, b + n, b - n], c);
            }
        }
    }
    m
}

/// The scene drawn in `rect` of a painter.
pub fn paint(p: &egui::Painter, rect: Rect, look: &Look, o: &Orbit, min_px: f32) {
    p.rect_filled(rect, 4.0, Color32::from_rgb(176, 196, 214));
    p.add(egui::Shape::mesh(mesh(look, o, rect, min_px)));
}

/// The big view: turned by dragging, nearer by scrolling, back as it was by a double click;
/// the wire's height drawn and written.
pub fn view(ui: &mut egui::Ui, size: Vec2, look: &Look, o: &mut Orbit) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if resp.dragged() {
        let d = resp.drag_delta();
        o.yaw -= d.x * 0.01;
        o.pitch = (o.pitch + d.y * 0.008).clamp(0.08, 1.45);
    }
    if resp.hovered() {
        let s = ui.input(|i| i.smooth_scroll_delta.y);
        if s.abs() > 0.1 {
            o.zoom = (o.zoom * (-s * 0.003).exp()).clamp(0.2, 3.0);
        }
    }
    if resp.double_clicked() {
        *o = Orbit::default();
    }
    let p = ui.painter_at(rect);
    paint(&p, rect, look, o, 1.2);
    let cam = Cam::new(look, o, rect);
    if let Some((top, foot)) = look.height {
        // (beside the wire, half a metre out)
        let off = Vec3::new(-0.8, 0.0, 0.0);
        if let (Some(a), Some(b)) = (cam.project(top + off), cam.project(foot + off)) {
            let col = Color32::from_rgb(255, 214, 90);
            p.line_segment([a, b], Stroke::new(1.5, col));
            for q in [a, b] {
                p.line_segment([q - Vec2::new(5.0, 0.0), q + Vec2::new(5.0, 0.0)], Stroke::new(1.5, col));
            }
            let t = format!("{:.2} m", top.z - foot.z);
            let g = p.layout_no_wrap(t, egui::FontId::proportional(12.0), Color32::BLACK);
            // (beside the line, on whichever side has room)
            let mid = a.lerp(b, 0.5);
            let left = mid.x - g.size().x - 8.0 > rect.left() + 4.0;
            let at = if left { mid - Vec2::new(g.size().x + 8.0, g.size().y / 2.0) } else { mid + Vec2::new(8.0, -g.size().y / 2.0) };
            p.rect_filled(Rect::from_min_size(at - Vec2::new(2.0, 1.0), g.size() + Vec2::new(4.0, 2.0)), 3.0, col);
            p.galley(at, g, Color32::BLACK);
        }
    }
    p.text(rect.left_bottom() + Vec2::new(8.0, -6.0), egui::Align2::LEFT_BOTTOM, tr("Drag: turn · scroll: nearer · double-click: back", "Тяните: повернуть · колесо: ближе · двойной клик: как было"), egui::FontId::proportional(11.0), Color32::from_rgb(30, 34, 40));
    resp
}

/// The pictures of the picker, made again only when the wire set (or what of it is read)
/// changes.
#[derive(Default)]
pub struct Thumbs {
    key: String,
    looks: HashMap<Scene, Look>,
    meshes: HashMap<(Scene, u32, u32), EMesh>,
}

impl Thumbs {
    fn refresh(&mut self, parts: &Parts) {
        if parts.key != self.key {
            self.key = parts.key.clone();
            self.looks.clear();
            self.meshes.clear();
        }
    }

    /// A small picture of the scene, `size` big; its response (hover, click).
    pub fn picture(&mut self, ui: &mut egui::Ui, parts: &Parts, scene: Scene, size: Vec2, selected: bool) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        self.refresh(parts);
        let k = (scene, size.x as u32, size.y as u32);
        if !self.meshes.contains_key(&k) {
            let look = self.looks.entry(scene).or_insert_with(|| look(parts, scene));
            let local = Rect::from_min_size(Pos2::ZERO, size);
            self.meshes.insert(k, mesh(look, &Orbit::default(), local, 0.7));
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 4.0, Color32::from_rgb(176, 196, 214));
        let mut m = self.meshes[&k].clone();
        m.translate(rect.min.to_vec2());
        p.add(egui::Shape::mesh(m));
        let stroke = if selected { Stroke::new(2.0, pal().accent) } else if resp.hovered() { Stroke::new(1.0, pal().text) } else { Stroke::new(1.0, pal().border) };
        p.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
        resp
    }

    /// Pictures made so far (tests).
    #[cfg(test)]
    pub fn made(&self) -> usize {
        self.meshes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit() -> KitDef {
        KitDef { wire: "Splines\\Net\\wire.sli".into(), mast: "Sceneryobjects\\Net\\mast.sco".into(), frog: "Sceneryobjects\\Net\\frog.sco".into(), insulator: "Sceneryobjects\\Net\\ins.sco".into(), crossing: "Sceneryobjects\\Net\\cross.sco".into(), ..KitDef::default() }
    }

    /// A unit box from (0, 0, 0) to (1, 1, h): a model's one mesh.
    fn boxed(h: f32) -> MeshData {
        let mut m = MeshData::default();
        let c = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        m.positions = vec![c(0.0, 0.0, 0.0), c(1.0, 0.0, 0.0), c(1.0, 1.0, 0.0), c(0.0, 1.0, 0.0), c(0.0, 0.0, h), c(1.0, 0.0, h), c(1.0, 1.0, h), c(0.0, 1.0, h)];
        m.indices = vec![0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7, 4, 5, 6, 4, 6, 7];
        m.ranges = vec![(0, 30, 0)];
        m
    }

    /// Every scene has its street, its wires and what it is there to show: supports on the
    /// straight, more of them on the bend, a frog, crossing pieces, frogs at a junction; the
    /// pieces of a set that has none are not shown.
    #[test]
    fn every_scene_shows_what_it_is_for() {
        let parts = Parts::bare(&kit(), Some((0.0, 0.6, 5.6)));
        for s in Scene::ALL {
            let l = look(&parts, s);
            assert!(!l.flat.is_empty() && !l.lines.is_empty(), "{s:?}");
            assert!(l.lo.z > -0.01 && l.hi.z >= 5.6, "{s:?}: {:?} {:?}", l.lo, l.hi);
            let (top, foot) = l.height.unwrap();
            assert!((top.z - foot.z - 5.6).abs() < 1e-4);
        }
        let c = |p: &Parts, s: Scene| look(p, s).counts;
        // (a mast beside each of the two wires, at three places along 70 m)
        assert_eq!(c(&parts, Scene::Straight), [6, 0, 1, 0]);
        assert_eq!(c(&parts, Scene::Frog)[1], 1);
        assert_eq!(c(&parts, Scene::Crossing)[3], 4);
        assert_eq!(c(&parts, Scene::Junction)[1], 2);
        assert!(c(&parts, Scene::Curve)[0] > 10, "{:?}", c(&parts, Scene::Curve));
        let bare = Parts::bare(&KitDef { wire: "Splines\\Net\\wire.sli".into(), ..KitDef::default() }, None);
        assert_eq!(c(&bare, Scene::Crossing), [0, 0, 0, 0]);
    }

    /// A model read is drawn where its piece stands, turned as the map turns it; one not read
    /// yet is a post.
    #[test]
    fn the_sets_own_models_are_drawn_where_they_stand() {
        let mut parts = Parts::bare(&KitDef { span: "Sceneryobjects\\Net\\span.sco".into(), ..kit() }, Some((0.0, 0.6, 5.6)));
        let material = crate::assets::Material { texture: None, color: [0.2, 0.4, 0.6, 1.0], alpha: crate::assets::Alpha::Opaque, glow: None };
        let model = ObjectModel { parts: vec![crate::assets::Part { mesh: boxed(7.0), materials: vec![material], texts: vec![], freetex: vec![], visible: None, faded: None }], ..Default::default() };
        let before = look(&parts, Scene::Straight);
        assert!(before.tris.is_empty(), "nothing read: posts only");
        assert_eq!(before.counts[0], 3, "a span wire for both wires, at three places");
        parts.objects.insert(Piece::Span, Arc::new(model));
        let l = look(&parts, Scene::Straight);
        // (ten triangles of the box at each of the three span wires, its colour lit)
        assert_eq!(l.tris.len(), 30);
        assert!(l.hi.z >= 7.0 - 1e-4);
        // the street runs north: the box's +x (across) lies east, its +y north
        let mid = l.tris.iter().flat_map(|t| t.p).filter(|p| p.y > -5.0 && p.y < 5.0).fold(Vec3::splat(f32::MAX), |a, p| a.min(p));
        assert!((mid.x - 0.0).abs() < 1e-4, "{mid:?}");
    }

    /// The scenes' wires join as the map's would: a frog's three spans meet in one point, a
    /// junction's turns run from the main wire to the stem's.
    #[test]
    fn the_scenes_wires_join_end_to_end() {
        for s in Scene::ALL {
            let (_, defs) = layout(s);
            let w = Wire { spans: defs.iter().map(|d| Span { section: d.section, points: d.points(5.6), ..Default::default() }).collect(), ..Wire::default() };
            assert!(crate::trolley::problems(&w).is_empty(), "{s:?}");
            let js = crate::trolley::joints(&w);
            let frogs = js.iter().filter(|j| j.ends.len() == 3).count();
            let want = match s {
                Scene::Frog => 1,
                Scene::Junction => 2,
                _ => 0,
            };
            assert_eq!(frogs, want, "{s:?}");
            // (no wire ends in the middle of the street: every end is a joint or the scene's edge)
            for j in js.iter().filter(|j| j.ends.len() == 1) {
                let p = j.pos.truncate();
                assert!(p.x.abs() > 20.0 || p.y.abs() > 20.0, "{s:?}: a wire ends at {p:?}");
            }
        }
    }

    /// The pictures are drawn once and again only when the wire set changes; the view is
    /// framed so the scene is on it.
    #[test]
    fn pictures_follow_the_wire_set() {
        let ctx = egui::Context::default();
        let mut th = Thumbs::default();
        let run = |th: &mut Thumbs, p: &Parts| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), ..Default::default() }, |ui| {
                for s in Scene::ALL {
                    th.picture(ui, p, s, Vec2::new(96.0, 64.0), false);
                }
            });
        };
        let p = Parts::bare(&kit(), None);
        run(&mut th, &p);
        assert_eq!(th.made(), 5);
        let first = th.meshes[&(Scene::Straight, 96, 64)].vertices.len();
        run(&mut th, &p);
        assert_eq!(th.made(), 5);
        let p = Parts::bare(&KitDef { mast: String::new(), span: "Sceneryobjects\\Net\\span.sco".into(), ..kit() }, None);
        run(&mut th, &p);
        assert_eq!(th.made(), 5);
        assert_ne!(th.meshes[&(Scene::Straight, 96, 64)].vertices.len(), first, "made again for the new set");
        let m = &th.meshes[&(Scene::Junction, 96, 64)];
        let inside = m.vertices.iter().filter(|v| v.pos.x >= 0.0 && v.pos.x <= 96.0 && v.pos.y >= 0.0 && v.pos.y <= 64.0).count();
        assert!(inside * 10 >= m.vertices.len() * 6, "{inside} of {} on the picture", m.vertices.len());
    }
}
