//! A trolleybus wire set openMapper makes itself, from a handful of numbers: the wire spline
//! (`.sli`, two thin strips high over its line, as OMSI 2's trolleybus maps draw their wire and
//! as openOMSI reads it back for the wire: `trolley::wire_profile`), and the objects that hold
//! it (`.sco` with `.x` meshes, read by OMSI 2 and openOMSI alike): a mast with an arm over the
//! wire, or a span wire across the road between two poles, a frog where the wire branches, a
//! section insulator where two sections meet, and a crossing piece where two wires cross.
//!
//! Where the supports stand along a road (`stations`, `supports`) is worked out here too, so
//! the previews and the map get the same.

use std::fmt::Write as _;

use glam::{DVec2, DVec3, Mat4, Quat, Vec3};
use openmapper_mesh::primitives::Primitive;
use openmapper_mesh::{Material, Mesh, Model, Part};

use crate::editable::Source;
use crate::i18n::tr;

/// How the wire is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suspension {
    /// A mast beside the road with an arm reaching over the wire.
    Bracket,
    /// A wire across the road between two poles, the wires hung from it.
    Span,
    /// Nothing: the wire alone (under a bridge, or with masts of the map's own).
    Wires,
}

impl Suspension {
    pub const ALL: [Suspension; 3] = [Suspension::Span, Suspension::Bracket, Suspension::Wires];

    fn key(self) -> &'static str {
        match self {
            Suspension::Bracket => "bracket",
            Suspension::Span => "span",
            Suspension::Wires => "none",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Suspension::Bracket => tr("Masts with arms", "Опоры с кронштейнами"),
            Suspension::Span => tr("Span wires", "Поперечины"),
            Suspension::Wires => tr("Wires only", "Только провода"),
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Suspension::Bracket => tr("A mast at the kerb beside each pair of wires, its arm reaching over them", "Опора у бордюра рядом с каждой парой проводов, её кронштейн тянется над ними"),
            Suspension::Span => tr("Two poles across the road with a wire between them; every pair of wires over the road hangs from it", "Две опоры через дорогу с тросом между ними; все пары проводов над дорогой подвешены к нему"),
            Suspension::Wires => tr("The wires alone, nothing holds them (under a bridge, or with masts already on the map)", "Только провода, без опор (под мостом или при опорах, уже стоящих на карте)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoleKind {
    /// A round steel tube, a little thinner at the top.
    Steel,
    /// A square concrete post.
    Concrete,
}

impl PoleKind {
    fn key(self) -> &'static str {
        match self {
            PoleKind::Steel => "steel",
            PoleKind::Concrete => "concrete",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PoleKind::Steel => tr("steel tube", "стальная труба"),
            PoleKind::Concrete => tr("concrete", "бетонная"),
        }
    }
}

/// What a wire set is made from.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// The wires over the road (m, their middle).
    pub height: f64,
    /// Between the two wires (m).
    pub spacing: f64,
    /// A wire's thickness (mm).
    pub gauge: f64,
    pub suspension: Suspension,
    /// Metres between supports on the straight.
    pub step: f64,
    /// On a bend the supports stand so close that a straight wire between two strays at most
    /// this far off its line (m).
    pub stray: f64,
    pub pole: PoleKind,
    pub pole_height: f64,
    /// From a pole's foot to the nearest pair of wires, across the road (m).
    pub reach: f64,
    /// Insulators on the arms, span wires and hangers.
    pub insulators: bool,
    /// The pieces put where the wire has them.
    pub frog: bool,
    pub section: bool,
    pub crossing: bool,
    pub wire_color: [u8; 3],
    pub pole_color: [u8; 3],
}

impl Default for Style {
    fn default() -> Style {
        Style { height: 5.6, spacing: 0.6, gauge: 12.0, suspension: Suspension::Span, step: 30.0, stray: 0.25, pole: PoleKind::Steel, pole_height: 9.0, reach: 2.5, insulators: true, frog: true, section: true, crossing: true, wire_color: [92, 70, 52], pole_color: [96, 104, 100] }
    }
}

/// The wire sets one starts from.
pub fn presets() -> Vec<(&'static str, &'static str, Style)> {
    vec![
        (tr("City span wires", "Городские поперечины"), tr("Poles either side of the street, a wire across it every 30 m; the usual city line", "Опоры по обе стороны улицы, трос поперёк через каждые 30 м; обычная городская линия"), Style::default()),
        (
            tr("Side masts with arms", "Опоры с кронштейнами"),
            tr("A green steel mast at the kerb, its arm over the wires; wide or quiet streets", "Зелёная стальная опора у бордюра с кронштейном над проводами; широкие или тихие улицы"),
            Style { suspension: Suspension::Bracket, step: 28.0, pole_height: 8.5, reach: 3.0, pole_color: [58, 92, 70], ..Style::default() },
        ),
        (
            tr("Concrete masts", "Бетонные опоры"),
            tr("Grey square concrete posts with arms, a little higher wire; suburbs and depots", "Серые квадратные бетонные опоры с кронштейнами, провод чуть выше; окраины и депо"),
            Style { suspension: Suspension::Bracket, pole: PoleKind::Concrete, height: 5.8, step: 32.0, pole_height: 9.5, reach: 2.8, pole_color: [150, 150, 146], ..Style::default() },
        ),
        (
            tr("Wires only", "Только провода"),
            tr("The wires with their frogs and insulators and nothing holding them: under bridges, or over masts the map has", "Провода со стрелками и изоляторами без опор: под мостами или при опорах, уже стоящих на карте"),
            Style { suspension: Suspension::Wires, ..Style::default() },
        ),
    ]
}

fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

impl Style {
    /// The `[style]` block of a kit's file (without its header).
    pub fn lines(&self) -> String {
        let c = |c: [u8; 3]| format!("{} {} {}", c[0], c[1], c[2]);
        let mut s = String::new();
        let _ = writeln!(s, "height {}\nspacing {}\ngauge {}\nsuspension {}\nstep {}\nstray {}", num(self.height), num(self.spacing), num(self.gauge), self.suspension.key(), num(self.step), num(self.stray));
        let _ = writeln!(s, "pole {}\npole_height {}\nreach {}", self.pole.key(), num(self.pole_height), num(self.reach));
        let _ = writeln!(s, "insulators {}\nfrog {}\nsection {}\ncrossing {}", self.insulators as u8, self.frog as u8, self.section as u8, self.crossing as u8);
        let _ = writeln!(s, "wire_color {}\npole_color {}", c(self.wire_color), c(self.pole_color));
        s
    }

    /// The style a `[style]` block's lines say (what they leave out as the default; the
    /// numbers kept in what the editor allows).
    pub fn parse(lines: &[&str]) -> Style {
        let mut st = Style::default();
        for l in lines {
            let mut w = l.split_whitespace();
            let (Some(key), rest) = (w.next(), w.collect::<Vec<_>>()) else { continue };
            let n = |d: f64| rest.first().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(d);
            let yes = || rest.first().is_none_or(|v| !matches!(*v, "0" | "false" | "no" | "off"));
            let col = |d: [u8; 3]| {
                let v: Vec<u8> = rest.iter().filter_map(|x| x.parse().ok()).collect();
                if v.len() >= 3 { [v[0], v[1], v[2]] } else { d }
            };
            match key.to_ascii_lowercase().as_str() {
                "height" => st.height = n(st.height),
                "spacing" => st.spacing = n(st.spacing),
                "gauge" => st.gauge = n(st.gauge),
                "suspension" => st.suspension = Suspension::ALL.into_iter().find(|s| rest.first().is_some_and(|v| v.eq_ignore_ascii_case(s.key()))).unwrap_or(st.suspension),
                "step" => st.step = n(st.step),
                "stray" => st.stray = n(st.stray),
                "pole" => st.pole = if rest.first().is_some_and(|v| v.eq_ignore_ascii_case("concrete")) { PoleKind::Concrete } else { PoleKind::Steel },
                "pole_height" => st.pole_height = n(st.pole_height),
                "reach" => st.reach = n(st.reach),
                "insulators" => st.insulators = yes(),
                "frog" => st.frog = yes(),
                "section" => st.section = yes(),
                "crossing" => st.crossing = yes(),
                "wire_color" => st.wire_color = col(st.wire_color),
                "pole_color" => st.pole_color = col(st.pole_color),
                _ => {}
            }
        }
        st.clamped()
    }

    /// The numbers kept where a wire set makes sense (and the game reads the wire: two thin
    /// strips 0.2 to 1.2 m apart, over 3 m high).
    pub fn clamped(mut self) -> Style {
        self.height = self.height.clamp(4.0, 8.0);
        self.spacing = self.spacing.clamp(0.3, 1.0);
        self.gauge = self.gauge.clamp(6.0, 30.0);
        self.step = self.step.clamp(10.0, 60.0);
        self.stray = self.stray.clamp(0.05, 1.0);
        self.reach = self.reach.clamp(0.5, 8.0);
        // (the arm or the span wire hangs a little over the wires, under the pole's top)
        self.pole_height = self.pole_height.clamp(self.attach() + 0.3, 14.0);
        self
    }

    /// Where an arm or a span wire meets its pole (m over the road).
    pub fn attach(&self) -> f64 {
        self.height + 1.0
    }

    /// One line saying what it is.
    pub fn summary(&self) -> String {
        let held = match self.suspension {
            Suspension::Wires => self.suspension.name().to_string(),
            s => format!("{}, {} {} m", s.name(), tr("every", "через"), num(self.step)),
        };
        format!("{} m {} · {} m {} · {held}", num(self.height), tr("high", "высота"), num(self.spacing), tr("apart", "между проводами"))
    }

    /// The two wires across the spline's line (m, right positive) and their height: the
    /// middle of the wire spline's two strips.
    pub fn wires(&self) -> [(f64, f64); 2] {
        let h = self.spacing / 2.0;
        [(-h, self.height), (h, self.height)]
    }

    /// The wire spline as OMSI 2 reads it: one texture, two closed square strips a wire
    /// thick (`\n`; CR LF when written).
    pub fn sli(&self, name: &str) -> String {
        let g = self.gauge / 2000.0;
        let mut s = format!("File created with openMapper: a trolleybus wire\n\n[friendlyname]\n{}\n\n[texture]\nwire.bmp\n\n", name.trim());
        for (x, z) in self.wires() {
            s += "[profile]\n0\n\n";
            for (i, (dx, dz)) in [(-g, -g), (-g, g), (g, g), (g, -g), (-g, -g)].into_iter().enumerate() {
                let _ = write!(s, "[profilepnt]\n{}\n{}\n{}\n1\n\n", num4(x + dx), num4(z + dz), [0.0, 0.25, 0.5, 0.75, 1.0][i]);
            }
        }
        s
    }
}

fn num4(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

// ----------------------------------------------------------------------------- the pieces

/// A thin straight part: a cylinder in the files, a line in the previews (it is thinner than
/// a pixel there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rod {
    pub a: Vec3,
    pub b: Vec3,
    pub r: f32,
    pub material: u32,
}

/// A piece of the wire set in its own frame (x right, y forward, z up, metres): its
/// materials, solid parts and rods.
#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub materials: Vec<Material>,
    pub solids: Mesh,
    pub rods: Vec<Rod>,
}

/// The materials every piece has, in this order.
const POLE: u32 = 0;
const METAL: u32 = 1;
const INSULATOR: u32 = 2;

fn materials(st: &Style) -> Vec<Material> {
    let c = |c: [u8; 3]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
    vec![Material::colored("Pole", c(st.pole_color)), Material::colored("Metal", [0.24, 0.25, 0.26, 1.0]), Material::colored("Insulator", [0.12, 0.1, 0.09, 1.0])]
}

/// A shape built, moved into place and of one material.
fn solid(p: Primitive, m: Mat4, material: u32) -> Mesh {
    let mut mesh = p.build();
    mesh.transform(m);
    for f in &mut mesh.faces {
        f.material = material;
        f.smooth = p.round();
    }
    mesh
}

/// A box from `lo` to `hi`.
fn block(lo: Vec3, hi: Vec3, material: u32) -> Mesh {
    let size = hi - lo;
    solid(Primitive::Cube { size }, Mat4::from_translation(Vec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z)), material)
}

/// A cylinder from `a` to `b`.
fn cylinder(a: Vec3, b: Vec3, r0: f32, r1: f32, segments: u32, material: u32) -> Mesh {
    let d = b - a;
    let len = d.length().max(1e-4);
    let rot = Quat::from_rotation_arc(Vec3::Z, d / len);
    solid(Primitive::Cone { radius_bottom: r0, radius_top: r1, height: len, segments }, Mat4::from_rotation_translation(rot, a), material)
}

impl Shape {
    fn new(st: &Style) -> Shape {
        Shape { materials: materials(st), ..Default::default() }
    }

    fn rod(&mut self, a: Vec3, b: Vec3, r: f32, material: u32) {
        self.rods.push(Rod { a, b, r, material });
    }

    fn add(&mut self, m: Mesh) {
        self.solids.append(&m, 0);
    }

    /// A pole from under the ground (where the ground falls away from the road it still
    /// reaches down) to its top.
    fn pole(&mut self, st: &Style, at: Vec3) {
        let top = st.pole_height as f32;
        match st.pole {
            PoleKind::Steel => {
                self.add(cylinder(at - Vec3::Z * 1.5, at + Vec3::Z * top, 0.13, 0.085, 12, POLE));
                // (a ball on its top, a collar at its foot)
                self.add(solid(Primitive::UvSphere { radius: 0.1, segments: 10, rings: 6 }, Mat4::from_translation(at + Vec3::Z * top), POLE));
                self.add(cylinder(at, at + Vec3::Z * 0.5, 0.17, 0.15, 12, POLE));
            }
            PoleKind::Concrete => {
                let m = Mat4::from_translation(at - Vec3::Z * 1.5) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4);
                self.add(solid(Primitive::Cone { radius_bottom: 0.25, radius_top: 0.16, height: top + 1.5, segments: 4 }, m, POLE));
            }
        }
    }

    /// The hanger from `from` down to the top of a wire at `x` (and an insulator in it).
    fn hanger(&mut self, st: &Style, from: Vec3, wire: Vec3) {
        let top = wire + Vec3::Z * (st.gauge as f32 / 2000.0);
        self.rod(from, top, 0.008, METAL);
        // (the clamp holding the wire)
        self.add(block(top + Vec3::new(-0.02, -0.07, 0.0), top + Vec3::new(0.02, 0.07, 0.03), METAL));
        if st.insulators {
            let mid = from.lerp(top, 0.35);
            self.add(cylinder(mid - Vec3::Z * 0.12, mid + Vec3::Z * 0.12, 0.03, 0.03, 8, INSULATOR));
        }
    }

    /// Everything as one object: the rods made cylinders.
    pub fn source(&self, name: &str) -> Source {
        let mut mesh = self.solids.clone();
        for r in &self.rods {
            mesh.append(&cylinder(r.a, r.b, r.r, r.r, 6, r.material), 0);
        }
        Source { name: name.to_string(), model: Model { parts: vec![Part::new("Body", mesh)], materials: self.materials.clone() }, ..Default::default() }
    }

    #[cfg(test)]
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut b = self.solids.bounds();
        for r in &self.rods {
            let (lo, hi) = b.unwrap_or((r.a, r.a));
            b = Some((lo.min(r.a).min(r.b), hi.max(r.a).max(r.b)));
        }
        b
    }
}

/// A mast: its origin at its foot at the road's height, its arm reaching along its -y over
/// a pair of wires `reach` away.
pub fn mast(st: &Style) -> Shape {
    let mut s = Shape::new(st);
    s.pole(st, Vec3::ZERO);
    let (h, a) = (st.height as f32, st.attach() as f32);
    let reach = st.reach as f32;
    let half = st.spacing as f32 / 2.0;
    let end = -(reach + half + 0.4);
    // the arm, a stay from higher on the mast to its middle
    s.rod(Vec3::new(0.0, -0.1, a), Vec3::new(0.0, end, a), 0.035, METAL);
    s.rod(Vec3::new(0.0, -0.1, a + 1.1), Vec3::new(0.0, end * 0.6, a), 0.016, METAL);
    s.add(block(Vec3::new(-0.08, -0.2, a - 0.1), Vec3::new(0.08, 0.0, a + 0.1), METAL));
    if st.insulators {
        s.add(cylinder(Vec3::new(0.0, -0.45, a), Vec3::new(0.0, -0.75, a), 0.045, 0.045, 8, INSULATOR));
    }
    for x in [-half, half] {
        let y = -reach + x;
        s.hanger(st, Vec3::new(0.0, y, a), Vec3::new(0.0, y, h));
    }
    s
}

/// The height of a span wire `x` from the road's middle, poles `p` away either side: it sags
/// half a metre in the middle.
pub fn span_height(st: &Style, p: f64, x: f64) -> f64 {
    let t = (x / p.max(0.1)).clamp(-1.0, 1.0);
    st.attach() + 0.6 - 0.5 * (1.0 - t * t)
}

/// A span wire across a road: its origin at the road's middle at the road's height, the poles
/// `p` m either side (x), the pairs of wires hung from it at `pairs` across the road.
pub fn span(st: &Style, p: f64, pairs: &[f64]) -> Shape {
    let mut s = Shape::new(st);
    let pf = p as f32;
    for side in [-1.0f32, 1.0] {
        s.pole(st, Vec3::new(side * pf, 0.0, 0.0));
    }
    let z = |x: f64| span_height(st, p, x) as f32;
    let n = 16;
    for i in 0..n {
        let (x0, x1) = (-p + 2.0 * p * i as f64 / n as f64, -p + 2.0 * p * (i + 1) as f64 / n as f64);
        s.rod(Vec3::new(x0 as f32, 0.0, z(x0)), Vec3::new(x1 as f32, 0.0, z(x1)), 0.009, METAL);
    }
    for side in [-1.0f64, 1.0] {
        let at = side * (p - 0.15);
        s.add(block(Vec3::new(at as f32 - 0.12, -0.06, z(at) - 0.08), Vec3::new(at as f32 + 0.12, 0.06, z(at) + 0.08), METAL));
        if st.insulators {
            let (a, b) = (side * (p - 0.7), side * (p - 1.0));
            s.add(cylinder(Vec3::new(a as f32, 0.0, z(a)), Vec3::new(b as f32, 0.0, z(b)), 0.035, 0.035, 8, INSULATOR));
        }
    }
    let half = st.spacing / 2.0;
    for &c in pairs {
        for x in [c - half, c + half] {
            s.hanger(st, Vec3::new(x as f32, 0.0, z(x)), Vec3::new(x as f32, 0.0, st.height as f32));
        }
    }
    s
}

/// A frog where one wire becomes two: its origin where the spans meet, on the wires, y along
/// the single way.
pub fn frog(st: &Style) -> Shape {
    let mut s = Shape::new(st);
    let w = st.spacing as f32 / 2.0 + 0.1;
    let g = st.gauge as f32 / 2000.0;
    s.add(block(Vec3::new(-w, -0.7, g), Vec3::new(w, 0.7, g + 0.05), METAL));
    for x in [-1.0f32, 1.0] {
        let x = x * st.spacing as f32 / 2.0;
        // the runners the shoe passes along, and the tongue's box over them
        s.add(block(Vec3::new(x - 0.03, -0.9, g * 0.2), Vec3::new(x + 0.03, 0.9, g + 0.01), INSULATOR));
        s.add(block(Vec3::new(x - 0.07, -0.25, g + 0.05), Vec3::new(x + 0.07, 0.25, g + 0.16), METAL));
    }
    s
}

/// A section insulator: dead runners over both wires, its origin on the wires, y along them.
pub fn section_insulator(st: &Style) -> Shape {
    let mut s = Shape::new(st);
    let g = st.gauge as f32 / 2000.0;
    let len = crate::trolley::DEFAULT_INSULATOR as f32 / 2.0;
    for x in [-1.0f32, 1.0] {
        let x = x * st.spacing as f32 / 2.0;
        s.add(block(Vec3::new(x - 0.025, -len, g * 0.2), Vec3::new(x + 0.025, len, g + 0.02), INSULATOR));
        for y in [-len - 0.05, len + 0.05] {
            s.add(block(Vec3::new(x - 0.04, y - 0.05, g), Vec3::new(x + 0.04, y + 0.05, g + 0.05), METAL));
        }
    }
    let w = st.spacing as f32 / 2.0 + 0.06;
    s.rod(Vec3::new(-w, -len, g + 0.06), Vec3::new(w, -len, g + 0.06), 0.012, INSULATOR);
    s.rod(Vec3::new(-w, len, g + 0.06), Vec3::new(w, len, g + 0.06), 0.012, INSULATOR);
    s
}

/// Where two wires cross: insulated pieces at the four points the wires cross, held in a
/// frame; its origin where the middles cross, y along the first wire.
pub fn crossing(st: &Style) -> Shape {
    let mut s = Shape::new(st);
    let g = st.gauge as f32 / 2000.0;
    let h = st.spacing as f32 / 2.0;
    let w = h + 0.25;
    for (a, b) in [(Vec3::new(-w, -w, 0.0), Vec3::new(w, -w, 0.0)), (Vec3::new(w, -w, 0.0), Vec3::new(w, w, 0.0)), (Vec3::new(w, w, 0.0), Vec3::new(-w, w, 0.0)), (Vec3::new(-w, w, 0.0), Vec3::new(-w, -w, 0.0))] {
        s.rod(a + Vec3::Z * (g + 0.08), b + Vec3::Z * (g + 0.08), 0.014, METAL);
    }
    for x in [-h, h] {
        for y in [-h, h] {
            s.add(block(Vec3::new(x - 0.09, y - 0.09, g * 0.2), Vec3::new(x + 0.09, y + 0.09, g + 0.08), INSULATOR));
        }
    }
    s
}

// --------------------------------------------------------------------------- along a road

/// Where supports stand along a road piece `length` m long bending at `radius` (0: straight):
/// evenly, half a step from each end (so pieces joined end to end keep the step across the
/// joint), as many as the step on the straight and the stray on a bend ask for.
pub fn stations(st: &Style, length: f64, radius: f64) -> Vec<f64> {
    if length <= 0.0 {
        return Vec::new();
    }
    let step = max_step(st, radius);
    let n = (length / step).ceil().max(1.0) as usize;
    (0..n).map(|i| length * (i as f64 + 0.5) / n as f64).collect()
}

/// The longest step between supports on a bend of `radius`: a straight wire between two
/// strays from the arc by its chord squared over 8 r.
pub fn max_step(st: &Style, radius: f64) -> f64 {
    if radius == 0.0 {
        return st.step;
    }
    st.step.min((8.0 * radius.abs() * st.stray).sqrt()).max(3.0)
}

/// A piece put somewhere: which, where its origin is (world), which way its +y faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Put {
    pub piece: Piece,
    pub pos: DVec3,
    pub heading: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Mast,
    /// A span wire with its poles that far either side and pairs hung at those places.
    Span { poles: f64, pairs: Vec<f64> },
    Frog,
    Insulator,
    Crossing,
}

/// The supports of the pairs of wires `pairs` (m across the road, right of its way positive)
/// over a road whose middle at `s` m is `at(s)` (its point and heading), `length` long and
/// bending at `radius`.
pub fn supports(st: &Style, at: &dyn Fn(f64) -> (DVec3, f64), length: f64, radius: f64, pairs: &[f64]) -> Vec<Put> {
    if pairs.is_empty() || st.suspension == Suspension::Wires {
        return Vec::new();
    }
    let mut out = Vec::new();
    for s in stations(st, length, radius) {
        let (c, h) = at(s);
        let right = crate::roads::right(h);
        let across = |x: f64| c + DVec3::new(right.x, right.y, 0.0) * x;
        match st.suspension {
            Suspension::Bracket => {
                for &x in pairs {
                    let side = if x < 0.0 { -1.0 } else { 1.0 };
                    let foot = across(x + side * st.reach);
                    // (its -y reaches over the wires)
                    let heading = crate::roads::heading_of(DVec2::new(-right.x, -right.y) * -side);
                    out.push(Put { piece: Piece::Mast, pos: foot, heading });
                }
            }
            Suspension::Span => {
                let far = pairs.iter().fold(0.0f64, |m, x| m.max(x.abs()));
                out.push(Put { piece: Piece::Span { poles: round_cm(far + st.reach), pairs: pairs.iter().map(|x| round_cm(*x)).collect() }, pos: c, heading: h });
            }
            Suspension::Wires => {}
        }
    }
    out
}

fn round_cm(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Piece {
    /// The file stem of its object in the wire set's folder.
    pub fn stem(&self) -> String {
        match self {
            Piece::Mast => "mast".into(),
            Piece::Frog => "frog".into(),
            Piece::Insulator => "insulator".into(),
            Piece::Crossing => "crossing".into(),
            Piece::Span { poles, pairs } => {
                let cm = |v: f64| {
                    let c = (v * 100.0).round() as i64;
                    if c < 0 { format!("m{}", -c) } else { c.to_string() }
                };
                let mut s = format!("span_{}", cm(*poles));
                for p in pairs.iter().take(6) {
                    s += "_";
                    s += &cm(*p);
                }
                s
            }
        }
    }

    /// A span wire's piece read back from its stem.
    pub fn of_stem(stem: &str) -> Option<Piece> {
        let rest = stem.strip_prefix("span_")?;
        let v: Vec<f64> = rest.split('_').map(|x| x.strip_prefix('m').map(|n| n.parse::<f64>().map(|n| -n)).unwrap_or_else(|| x.parse::<f64>()).ok().map(|c| c / 100.0)).collect::<Option<Vec<_>>>()?;
        let (poles, pairs) = v.split_first()?;
        Some(Piece::Span { poles: *poles, pairs: pairs.to_vec() })
    }

    pub fn shape(&self, st: &Style) -> Shape {
        match self {
            Piece::Mast => mast(st),
            Piece::Span { poles, pairs } => span(st, *poles, pairs),
            Piece::Frog => frog(st),
            Piece::Insulator => section_insulator(st),
            Piece::Crossing => crossing(st),
        }
    }
}

// ------------------------------------------------------------------------------ the files

/// Where a wire set's files go: `Splines\openMapper\trolley\<key>\wire.sli` and
/// `Sceneryobjects\openMapper\trolley\<key>\<piece>.sco`.
pub fn wire_rel(key: &str) -> String {
    format!("Splines\\openMapper\\trolley\\{key}\\wire.sli")
}

pub fn piece_rel(key: &str, piece: &Piece) -> String {
    format!("Sceneryobjects\\openMapper\\trolley\\{key}\\{}.sco", piece.stem())
}

/// The span wires already made for a wire set (they are made as roads need them).
pub fn made_spans(content: &std::path::Path, key: &str) -> Vec<Piece> {
    let dir = omsi_cfg::resolve_path(content, &format!("Sceneryobjects\\openMapper\\trolley\\{key}"));
    let mut v: Vec<Piece> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        Piece::of_stem(n.strip_suffix(".sco")?)
    }).collect();
    v.sort_by_key(|p| p.stem());
    v
}

/// One piece's object written (or written anew).
pub fn write_piece(roots: &crate::install::Roots, key: &str, st: &Style, piece: &Piece) -> anyhow::Result<String> {
    let rel = piece_rel(key, piece);
    crate::editable::save(roots, &rel, &piece.shape(st).source(&format!("Trolleybus {}", piece.stem())))?;
    Ok(rel)
}

/// The wire set's files written: the wire spline with its texture, the mast, frog, insulator
/// and crossing it uses, and again every span wire made for it before. The wire spline's and
/// those objects' paths (empty for a piece it does not use).
pub fn write(roots: &crate::install::Roots, key: &str, name: &str, st: &Style) -> anyhow::Result<Written> {
    let wire = wire_rel(key);
    let path = omsi_cfg::resolve_path(&roots.content, &wire);
    let dir = path.parent().unwrap_or(&roots.content).to_path_buf();
    std::fs::create_dir_all(dir.join("texture"))?;
    image::RgbImage::from_pixel(8, 8, image::Rgb(st.wire_color)).save(dir.join("texture").join("wire.bmp"))?;
    crate::doc::safe::write_atomic(&path, &omsi_cfg::encode_text(&st.sli(name).replace('\n', "\r\n")))?;
    let mut out = Written { wire, ..Default::default() };
    if st.suspension == Suspension::Bracket {
        out.mast = write_piece(roots, key, st, &Piece::Mast)?;
    }
    if st.frog {
        out.frog = write_piece(roots, key, st, &Piece::Frog)?;
    }
    if st.section {
        out.insulator = write_piece(roots, key, st, &Piece::Insulator)?;
    }
    if st.crossing {
        out.crossing = write_piece(roots, key, st, &Piece::Crossing)?;
    }
    for p in made_spans(&roots.content, key) {
        write_piece(roots, key, st, &p)?;
    }
    crate::hot::own_change();
    Ok(out)
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Written {
    pub wire: String,
    pub mast: String,
    pub frog: String,
    pub insulator: String,
    pub crossing: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tris_z(s: &Shape) -> (f32, f32) {
        let b = s.bounds().unwrap();
        (b.0.z, b.1.z)
    }

    /// The wire spline is two thin strips at the wire's height and spacing, as openOMSI (and
    /// openMapper's own reading of maps) takes a spline for the wire.
    #[test]
    fn the_wire_spline_reads_back_as_a_pair_of_wires() {
        for st in presets().into_iter().map(|p| p.2).chain([Style { height: 6.2, spacing: 0.75, gauge: 20.0, ..Style::default() }]) {
            let text = st.sli("Test");
            let def = omsi_scenery::sli::Spline::parse(&omsi_cfg::CfgFile::from_str("wire.sli", &text));
            assert_eq!(def.profiles.len(), 2, "{text}");
            let (mid, spacing, h) = crate::trolley::wire_profile(&def).expect("a pair of wires");
            assert!(mid.abs() < 1e-4 && (spacing - st.spacing).abs() < 1e-4 && (h - st.height).abs() < 1e-4, "{mid} {spacing} {h}");
            // (closed strips a wire thick)
            for p in &def.profiles {
                let (x0, x1) = p.points.iter().fold((f32::MAX, f32::MIN), |a, q| (a.0.min(q.x), a.1.max(q.x)));
                assert!(((x1 - x0) as f64 - st.gauge / 1000.0).abs() < 1e-3);
                assert_eq!(p.points.first().map(|q| (q.x, q.z)), p.points.last().map(|q| (q.x, q.z)));
            }
        }
    }

    #[test]
    fn a_style_reads_back_as_it_was_written() {
        for (_, _, st) in presets() {
            let lines = st.lines();
            let v: Vec<&str> = lines.lines().collect();
            assert_eq!(Style::parse(&v), st, "{lines}");
        }
        // what makes no sense is kept where it does: the pole stands over its arm
        let odd = Style::parse(&["height 7.5", "pole_height 3", "spacing 5", "suspension bracket"]);
        assert_eq!((odd.spacing, odd.suspension), (1.0, Suspension::Bracket));
        assert!(odd.pole_height >= odd.attach() + 0.3);
    }

    /// The mast's hangers end on the wires: a reach away along -y, half the spacing either
    /// side, at the wire's height; its pole stands on its origin and reaches under the road.
    #[test]
    fn a_mast_holds_its_wires_where_the_wire_spline_has_them() {
        let st = Style { suspension: Suspension::Bracket, reach: 3.0, ..Style::default() };
        let m = mast(&st);
        let top = st.height as f32 + st.gauge as f32 / 2000.0;
        let ends: Vec<Vec3> = m.rods.iter().map(|r| r.b).filter(|b| (b.z - top).abs() < 1e-4).collect();
        assert_eq!(ends.len(), 2, "{:?}", m.rods);
        for (e, x) in ends.iter().zip([-0.3f32, 0.3]) {
            assert!((e.y - (-3.0 + x)).abs() < 1e-4 && e.x.abs() < 1e-6, "{e:?}");
        }
        let (lo, hi) = tris_z(&m);
        assert!(lo < -1.0 && (hi - st.pole_height as f32).abs() < 0.2, "{lo} {hi}");
        // as one object, the rods are solid cylinders
        assert_eq!(m.source("x").model.parts.len(), 1);
    }

    /// A span wire: its poles either side, sagging between them but always over the wires,
    /// a hanger down to each wire of each pair.
    #[test]
    fn a_span_wire_hangs_every_pair_from_it() {
        let st = Style::default();
        let s = span(&st, 6.0, &[-2.5, 2.5]);
        let top = st.height as f32 + st.gauge as f32 / 2000.0;
        let mut ends: Vec<f32> = s.rods.iter().map(|r| r.b).filter(|b| (b.z - top).abs() < 1e-4).map(|b| b.x).collect();
        ends.sort_by(f32::total_cmp);
        let want = [-2.8, -2.2, 2.2, 2.8];
        assert_eq!(ends.len(), 4);
        for (a, b) in ends.iter().zip(want) {
            assert!((a - b).abs() < 1e-4, "{ends:?}");
        }
        for x in [-6.0, -3.0, 0.0, 3.0, 6.0] {
            assert!(span_height(&st, 6.0, x) > st.height + 0.5, "the span wire at {x} comes down to the wires");
        }
        assert!(span_height(&st, 6.0, 0.0) < span_height(&st, 6.0, 6.0));
        let b = s.bounds().unwrap();
        assert!((b.0.x + 6.15).abs() < 0.1 && (b.1.x - 6.15).abs() < 0.1, "{b:?}");
    }

    /// Supports stand a step apart on the straight, closer on a bend (a straight wire between
    /// two never strays more than allowed), and across a joint of two pieces the step holds.
    #[test]
    fn supports_keep_the_step_and_the_stray() {
        let st = Style::default();
        let s = stations(&st, 100.0, 0.0);
        assert_eq!(s.len(), 4);
        assert!(s.windows(2).all(|w| (w[1] - w[0] - 25.0).abs() < 1e-9));
        assert!((s[0] - 12.5).abs() < 1e-9);
        // a bend of 20 m: the chord between two supports strays at most 0.25 m
        let r = 20.0;
        let b = stations(&st, 60.0, r);
        let chord = b[1] - b[0];
        assert!(chord <= max_step(&st, r) + 1e-9 && chord * chord / (8.0 * r) <= st.stray + 1e-9, "{chord}");
        assert!(b.len() > stations(&st, 60.0, 0.0).len());
        // two pieces end to end: from the last support of one to the first of the next
        for (a, c) in [(40.0, 70.0), (12.0, 95.0), (31.0, 31.0)] {
            let (sa, sc) = (stations(&st, a, 0.0), stations(&st, c, 0.0));
            let gap = (a - sa.last().unwrap()) + sc[0];
            assert!(gap <= st.step + 1e-9, "{a} {c}: {gap}");
        }
    }

    /// A mast faces its wires, wherever the road runs; a span wire runs across the road with
    /// its poles past the outermost pair.
    #[test]
    fn supports_face_the_road() {
        for h in [0.0, 90.0, 215.0] {
            let at = |s: f64| {
                let d = crate::roads::dir(h);
                (DVec3::new(d.x * s, d.y * s, 2.0), h)
            };
            let st = Style { suspension: Suspension::Bracket, ..Style::default() };
            let puts = supports(&st, &at, 30.0, 0.0, &[2.0, -2.0]);
            assert_eq!(puts.len(), 2);
            for p in &puts {
                // the arm (-y of the mast) points from its foot to the road's middle
                let d = crate::roads::dir(p.heading);
                let to_mid = (at(15.0).0 - p.pos).truncate().normalize();
                assert!((-d).dot(to_mid) > 0.999, "{h}: {p:?}");
                assert!(((at(15.0).0 - p.pos).truncate().length() - 4.5).abs() < 1e-9);
                assert_eq!(p.pos.z, 2.0);
            }
            let sp = supports(&Style::default(), &at, 30.0, 0.0, &[2.0, -1.5]);
            assert_eq!(sp, vec![Put { piece: Piece::Span { poles: 4.5, pairs: vec![2.0, -1.5] }, pos: at(15.0).0, heading: h }]);
        }
    }

    #[test]
    fn span_pieces_are_named_by_their_layout() {
        let p = Piece::Span { poles: 6.25, pairs: vec![-3.0, 2.85] };
        assert_eq!(p.stem(), "span_625_m300_285");
        assert_eq!(Piece::of_stem(&p.stem()), Some(p));
        assert!(Piece::of_stem("mast").is_none());
        assert!(crate::omsi_name::readable(&piece_rel("Map_net", &Piece::Span { poles: 6.0, pairs: vec![-3.0] })));
    }

    /// The files of a wire set: what OMSI 2 opens, the pieces it uses; a span wire made for a
    /// road is made again with the set.
    #[test]
    fn a_wire_set_writes_its_files() {
        let roots = crate::doc::tests::scratch("trolley_style_files");
        let st = Style { suspension: Suspension::Bracket, section: false, ..Style::default() };
        let w = write(&roots, "Net", "Net", &st).unwrap();
        assert_eq!(w.insulator, "");
        for rel in [&w.wire, &w.mast, &w.frog, &w.crossing] {
            assert!(roots.resolve(rel).is_file(), "{rel}");
        }
        assert!(roots.resolve("Splines\\openMapper\\trolley\\Net\\texture\\wire.bmp").is_file());
        let sco = std::fs::read_to_string(roots.resolve(&w.mast)).unwrap();
        assert!(sco.contains("[mesh]"), "{sco}");
        let sp = Piece::Span { poles: 6.0, pairs: vec![3.0] };
        write_piece(&roots, "Net", &st, &sp).unwrap();
        assert_eq!(made_spans(&roots.content, "Net"), vec![sp.clone()]);
        let before = std::fs::read(roots.resolve(&piece_rel("Net", &sp))).unwrap();
        write(&roots, "Net", "Net", &Style { height: 6.0, ..st }).unwrap();
        assert!(roots.resolve(&piece_rel("Net", &sp)).is_file());
        assert!(!before.is_empty());
    }
}
