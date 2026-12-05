//! A wire set seen before it is laid: a few pieces of street (a straight, a bend, a frog, a
//! crossing, a junction) wired with it as the map would be, from the same geometry: the wires
//! where its wire spline has them, the supports where `trolley_style::supports` puts them, the
//! frogs, section insulators and crossings where `trolley_kit::marks` finds them, each of them
//! the very shape whose object is written. Drawn here on the CPU, in an egui painter: a view
//! turned with the mouse, and small pictures for the picker.

use std::collections::HashMap;

use egui::epaint::{Mesh as EMesh, Vertex};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use glam::{DVec2, DVec3, Mat4, Vec3};
use omsi_map::MapSpline;

use crate::i18n::tr;
use crate::icons::Icon;
use crate::theme::pal;
use crate::trolley::{Span, Wire};
use crate::trolley_kit::KitDef;
use crate::trolley_style::{Piece, Shape, Style};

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

/// The streets of a scene (pieces and the pairs of wires over each, across its way) and the
/// spans of its wire.
fn layout(st: &Style, scene: Scene) -> (Vec<(MapSpline, Vec<f64>)>, Vec<Span>) {
    let h = st.height;
    let span = |section: i32, points: Vec<DVec3>| Span { section, points, ..Default::default() };
    let both = vec![LANE, -LANE];
    match scene {
        Scene::Straight => {
            let p = piece(0.0, -35.0, 0.0, 70.0, 0.0);
            // (one way in two sections: an insulator where they meet)
            let spans = vec![span(1, along(&p, LANE, h, 0.0, 35.0)), span(2, along(&p, LANE, h, 35.0, 70.0)), span(1, along(&p, -LANE, h, 70.0, 0.0))];
            (vec![(p, both)], spans)
        }
        Scene::Curve => {
            let a = piece(-14.0, -34.0, 0.0, 18.0, 0.0);
            let b = after(&a, 25.0 * std::f64::consts::FRAC_PI_2, 25.0);
            let c = after(&b, 18.0, 0.0);
            let mut spans = Vec::new();
            for p in [&a, &b, &c] {
                spans.push(span(1, along(p, LANE, h, 0.0, p.length)));
                spans.push(span(1, along(p, -LANE, h, p.length, 0.0)));
            }
            (vec![(a, both.clone()), (b, both.clone()), (c, both)], spans)
        }
        Scene::Frog => {
            let main = piece(0.0, -34.0, 0.0, 64.0, 0.0);
            let b1 = piece(0.0, -6.0, 0.0, 14.0 * std::f64::consts::FRAC_PI_2, 14.0);
            let b2 = after(&b1, 18.0, 0.0);
            let spans = vec![
                span(1, along(&main, LANE, h, 0.0, 28.0)),
                span(1, along(&main, LANE, h, 28.0, 64.0)),
                span(1, along(&main, -LANE, h, 64.0, 0.0)),
                span(1, [along(&b1, LANE, h, 0.0, b1.length), along(&b2, LANE, h, 0.0, b2.length)[1..].to_vec()].concat()),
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
                spans.push(span(1, [along(&p1, LANE, h, 0.0, 32.0), along(&p2, LANE, h, 0.0, 32.0)[1..].to_vec()].concat()));
                spans.push(span(1, [along(&p2, -LANE, h, 32.0, 0.0), along(&p1, -LANE, h, 32.0, 0.0)[1..].to_vec()].concat()));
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
                span(1, along(&m1, LANE, h, 0.0, 32.0)),
                span(1, [along(&m1, LANE, h, 32.0, 40.0), along(&m2, LANE, h, 0.0, 8.0)[1..].to_vec()].concat()),
                span(1, along(&m2, LANE, h, 8.0, 40.0)),
                span(1, [along(&m2, -LANE, h, 40.0, 0.0), along(&m1, -LANE, h, 40.0, 0.0)[1..].to_vec()].concat()),
                span(1, along(&turn_in, 0.0, h, 0.0, turn_in.length)),
                span(1, along(&stem, LANE, h, 8.0 - HALF, 40.0)),
                span(1, along(&stem, -LANE, h, 40.0, 8.0 - HALF)),
                span(1, along(&turn_out, 0.0, h, 0.0, turn_out.length)),
            ];
            (vec![(m1, both.clone()), (m2, both.clone()), (stem, both)], spans)
        }
    }
}

fn v3(p: DVec3) -> Vec3 {
    p.as_vec3()
}

fn rgb(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]]
}

/// A face's colour lit from the upper left, both sides alike.
fn lit(c: [f32; 3], n: Vec3) -> Color32 {
    let l = Vec3::new(-0.45, -0.55, 0.7).normalize();
    let k = 0.42 + 0.58 * n.normalize_or_zero().dot(l).abs();
    let f = |v: f32| ((v * k).clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}

impl Look {
    fn bound(&mut self, p: Vec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }

    /// A shape put with its origin at `pos`, its +y toward `heading`; nothing of it under the
    /// road (its pole's foot reaches down for the ground beside an embankment).
    fn place(&mut self, s: &Shape, pos: DVec3, heading: f64) {
        let m = Mat4::from_translation(v3(pos)) * Mat4::from_rotation_z(-(heading.to_radians() as f32));
        let floor = pos.z as f32;
        let at = |p: Vec3| {
            let q = m.transform_point3(p);
            q.with_z(q.z.max(floor))
        };
        let t = s.solids.triangles(30.0);
        for (i, c) in t.indices.chunks(3).enumerate() {
            let p = [at(t.positions[c[0] as usize]), at(t.positions[c[1] as usize]), at(t.positions[c[2] as usize])];
            let n = (p[1] - p[0]).cross(p[2] - p[0]);
            if n.length_squared() < 1e-12 {
                continue;
            }
            let col = s.materials.get(t.tri_material[i] as usize).map(|m| rgb(m.color)).unwrap_or([0.5; 3]);
            self.tris.push(Tri { p, c: lit(col, n) });
            for q in p {
                self.bound(q);
            }
        }
        for r in &s.rods {
            let col = s.materials.get(r.material as usize).map(|m| rgb(m.color)).unwrap_or([0.5; 3]);
            let (a, b) = (at(r.a), at(r.b));
            self.lines.push(Line3 { a, b, w: r.r * 2.0, c: lit(col, Vec3::Z) });
        }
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

/// A scene wired with a wire set, as it will be laid.
pub fn look(st: &Style, scene: Scene) -> Look {
    let mut l = Look { lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN), ..Default::default() };
    let (roads, spans) = layout(st, scene);
    for (p, _) in &roads {
        l.street(p);
    }
    let mut w = Wire { spacing: st.spacing, ..Wire::default() };
    w.spans = spans;
    // the wires: a line a wire thick each side of every span's middle
    let wire = lit([st.wire_color[0] as f32 / 255.0, st.wire_color[1] as f32 / 255.0, st.wire_color[2] as f32 / 255.0], Vec3::Z);
    for (x, _) in st.wires() {
        for sp in &w.spans {
            for s in sp.points.windows(2) {
                let d = (s[1] - s[0]).truncate().normalize_or_zero();
                let side = DVec3::new(d.y, -d.x, 0.0) * x;
                l.lines.push(Line3 { a: v3(s[0] + side), b: v3(s[1] + side), w: st.gauge as f32 / 1000.0, c: wire });
            }
        }
    }
    let mut shapes: HashMap<String, Shape> = HashMap::new();
    let mut put = |l: &mut Look, piece: &Piece, pos: DVec3, heading: f64| {
        let s = shapes.entry(piece.stem()).or_insert_with(|| piece.shape(st));
        l.place(s, pos, heading);
    };
    for (p, pairs) in &roads {
        let c = omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO);
        let at = |s: f64| (c.point_at(s), c.heading_at(s));
        for s in crate::trolley_style::supports(st, &at, p.length, p.radius, pairs) {
            put(&mut l, &s.piece, s.pos, s.heading);
            l.counts[0] += 1;
        }
    }
    // the frogs, insulators and crossings where the kit's would go
    let names = |on: bool, p: Piece| if on { p.stem() } else { String::new() };
    let kit = KitDef { frog: names(st.frog, Piece::Frog), insulator: names(st.section, Piece::Insulator), crossing: names(st.crossing, Piece::Crossing), ..KitDef::default() };
    for (file, at, heading) in crate::trolley_kit::marks(&w, &kit) {
        let (piece, n) = match file.as_str() {
            "frog" => (Piece::Frog, 1),
            "insulator" => (Piece::Insulator, 2),
            _ => (Piece::Crossing, 3),
        };
        put(&mut l, &piece, at, heading);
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

/// The pictures of the picker, made again only when the wire set changes.
#[derive(Default)]
pub struct Thumbs {
    key: String,
    looks: HashMap<Scene, Look>,
    meshes: HashMap<(Scene, u32, u32), EMesh>,
}

impl Thumbs {
    fn refresh(&mut self, st: &Style) {
        let key = st.lines();
        if key != self.key {
            self.key = key;
            self.looks.clear();
            self.meshes.clear();
        }
    }

    /// A small picture of the scene, `size` big; its response (hover, click).
    pub fn picture(&mut self, ui: &mut egui::Ui, st: &Style, scene: Scene, size: Vec2, selected: bool) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        self.refresh(st);
        let k = (scene, size.x as u32, size.y as u32);
        if !self.meshes.contains_key(&k) {
            let look = self.looks.entry(scene).or_insert_with(|| look(st, scene));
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
    use crate::trolley_style::Suspension;

    /// Every scene has its street, its wires and what it is there to show: supports on the
    /// straight, more of them on the bend, a frog, crossing pieces, frogs at a junction.
    #[test]
    fn every_scene_shows_what_it_is_for() {
        let st = Style::default();
        for s in Scene::ALL {
            let l = look(&st, s);
            assert!(!l.flat.is_empty() && !l.tris.is_empty() && !l.lines.is_empty(), "{s:?}");
            // (the wires are as high as the set says, and nothing is under the street)
            assert!(l.lo.z > -0.01 && l.hi.z >= st.height as f32, "{s:?}: {:?} {:?}", l.lo, l.hi);
            let (top, foot) = l.height.unwrap();
            assert!((top.z - foot.z - st.height as f32).abs() < 1e-4);
        }
        let c = |s: Scene| look(&st, s).counts;
        assert_eq!(c(Scene::Straight), [3, 0, 1, 0]);
        assert_eq!(c(Scene::Frog)[1], 1);
        assert_eq!(c(Scene::Crossing)[3], 4);
        assert_eq!(c(Scene::Junction)[1], 2);
        // (the bend's 39 m of arc need more than the 30 m step: its stray is 0.25 m)
        assert!(c(Scene::Curve)[0] > 5, "{:?}", c(Scene::Curve));
        // without supports, pieces it does not make are not shown
        let bare = Style { suspension: Suspension::Wires, frog: false, crossing: false, section: false, ..st };
        assert_eq!(c_of(&bare, Scene::Crossing), [0, 0, 0, 0]);
    }

    fn c_of(st: &Style, s: Scene) -> [usize; 4] {
        look(st, s).counts
    }

    /// The scenes' wires join as the map's would: a frog's three spans meet in one point, a
    /// junction's turns run from the main wire to the stem's.
    #[test]
    fn the_scenes_wires_join_end_to_end() {
        let st = Style::default();
        for s in Scene::ALL {
            let (_, spans) = layout(&st, s);
            let w = Wire { spans, ..Wire::default() };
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
        let mut st = Style::default();
        let run = |th: &mut Thumbs, st: &Style| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), ..Default::default() }, |ui| {
                for s in Scene::ALL {
                    th.picture(ui, st, s, Vec2::new(96.0, 64.0), false);
                }
            });
        };
        run(&mut th, &st);
        assert_eq!(th.made(), 5);
        let first = th.meshes[&(Scene::Straight, 96, 64)].vertices.len();
        run(&mut th, &st);
        assert_eq!(th.made(), 5);
        st.suspension = Suspension::Bracket;
        run(&mut th, &st);
        assert_eq!(th.made(), 5);
        assert_ne!(th.meshes[&(Scene::Straight, 96, 64)].vertices.len(), first, "made again for the new set");
        let m = &th.meshes[&(Scene::Junction, 96, 64)];
        let inside = m.vertices.iter().filter(|v| v.pos.x >= 0.0 && v.pos.x <= 96.0 && v.pos.y >= 0.0 && v.pos.y <= 64.0).count();
        assert!(inside * 10 >= m.vertices.len() * 6, "{inside} of {} on the picture", m.vertices.len());
    }
}
