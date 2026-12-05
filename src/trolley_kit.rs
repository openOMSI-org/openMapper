//! What shows the trolleybus wire on the map: a **wire set** (a kit), a `.cfg` file naming the
//! map maker's own content, made in Blender or anywhere and put into the content folder: the
//! wire spline (`.sli`, its wires at their height in its profile), and the objects (`.sco`) of
//! a mast, a span wire across the road, a frog, a section insulator and a crossing piece, with
//! how far apart supports stand and how far a mast is from its wire. openMapper makes no
//! models of its own: it lays the files the set names.
//!
//! A kit is the map's (`<map>\trolley\<name>.cfg`) or shared by every map
//! (`<content>\openMapper\trolley\<name>.cfg`). A kit of openMapper 0.3.2, which made its files
//! itself from a `[style]`, names the files it made: it is read as a kit of those files (its
//! `[style]` is left out, and goes when it is saved again).
//!
//! Laying wire over a road puts a copy of each road piece of the kit's wire spline on the map,
//! moved sideways so the wire hangs over the lane, and its supports along it (`trolley_style::
//! supports`); wire over a junction's lanes (or drawn by hand) is laid as short straight
//! pieces. What a span laid is kept with it (`Span::laid`) and goes with it, and the road it
//! was laid over (`Span::road`), so it can be laid again when its set changes (`renew`); the
//! frogs, insulators and crossings are put again wherever the wire has them after every change
//! (`Wire::marks`). All of it with the wire's file in one undo step.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use glam::{DVec2, DVec3};
use omsi_map::{MapObject, MapSpline};

use crate::doc::{tile_of, tile_origin, Document};
use crate::editor::Editor;
use crate::history::History;
use crate::i18n::tr;
use crate::install::Roots;
use crate::trolley::{RoadLane, Span, Wire};
use crate::trolley_style::{Piece, Style, Suspension};

// ------------------------------------------------------------------------------ the kit

#[derive(Debug, Clone, PartialEq)]
pub struct KitDef {
    pub name: String,
    /// The wire spline (`Splines\…\x.sli`): laid along the wire.
    pub wire: String,
    /// The objects (`Sceneryobjects\…\x.sco`); empty: none put.
    pub mast: String,
    /// Across the road, holding every pair of wires over it (put instead of masts).
    pub span: String,
    pub frog: String,
    pub insulator: String,
    /// Put where two wires cross.
    pub crossing: String,
    /// Metres between supports along a road.
    pub step: f64,
    /// Metres from a mast's foot to the wire it holds, across the road.
    pub reach: f64,
    /// Degrees a mast is turned more (clockwise from above): 0 when its model's arm reaches
    /// along its -y, 90 along its -x, -90 along its +x.
    pub turn: f64,
    /// On a bend supports stand so close that a straight wire between two strays at most this
    /// far off its line (m).
    pub stray: f64,
}

impl Default for KitDef {
    fn default() -> KitDef {
        KitDef { name: String::new(), wire: String::new(), mast: String::new(), span: String::new(), frog: String::new(), insulator: String::new(), crossing: String::new(), step: 30.0, reach: 2.5, turn: 0.0, stray: 0.25 }
    }
}

fn f(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Where the objects stand, said in the kit's file for whoever writes it by hand.
const HELP: &str = "# A trolleybus wire kit of openMapper (Map > Trolleybus wire): your own content, laid where\n\
# the wire runs. Files are paths in the content (or OMSI 2) folder; leave one empty for none.\n\
# [wire]       the wire spline (.sli): its profile puts the wires at their height over the road\n\
# [mast]       an object (.sco): its origin at its foot, its arm reaching along its -y to the wire\n\
# [span]       an object across the road: its origin in the road's middle, y along the road;\n\
#              put instead of masts, one for all the wires over the road\n\
# [frog]       an object hung where the wire branches: its origin on the wire, y along it\n\
# [insulator]  an object hung where two sections meet: its origin on the wire, y along it\n\
# [crossing]   an object hung where two wires cross: its origin where they cross, y along one\n\
# [masts]      metres between supports, metres from a mast's foot to its wire, degrees the\n\
#              mast is turned (0: its arm along -y, 90: along -x, -90: along +x), and how far\n\
#              (m) a straight wire between two supports may stray off a bend\n\n";

/// The roles of a set's files: which, its name, whether it is a spline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Wire,
    Mast,
    Span,
    Frog,
    Insulator,
    Crossing,
}

impl Role {
    pub const ALL: [Role; 6] = [Role::Wire, Role::Mast, Role::Span, Role::Frog, Role::Insulator, Role::Crossing];

    fn key(self) -> &'static str {
        match self {
            Role::Wire => "wire",
            Role::Mast => "mast",
            Role::Span => "span",
            Role::Frog => "frog",
            Role::Insulator => "insulator",
            Role::Crossing => "crossing",
        }
    }

    pub fn spline(self) -> bool {
        self == Role::Wire
    }

    pub fn piece(self) -> Option<Piece> {
        match self {
            Role::Wire => None,
            Role::Mast => Some(Piece::Mast),
            Role::Span => Some(Piece::Span),
            Role::Frog => Some(Piece::Frog),
            Role::Insulator => Some(Piece::Insulator),
            Role::Crossing => Some(Piece::Crossing),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Wire => tr("Wire spline", "Сплайн провода"),
            Role::Mast => tr("Mast", "Опора"),
            Role::Span => tr("Span wire", "Поперечина"),
            Role::Frog => tr("Frog", "Стрелка"),
            Role::Insulator => tr("Insulator", "Изолятор"),
            Role::Crossing => tr("Crossing", "Крестовина"),
        }
    }

    /// What its file has to be.
    pub fn help(self) -> &'static str {
        match self {
            Role::Wire => tr("A .sli whose profile puts the wires at their height over the road; it is laid along every span", ".sli, профиль которого ставит провода на их высоту над дорогой; кладётся вдоль каждого пролёта"),
            Role::Mast => tr("A .sco: its origin at its foot, its arm reaching along its -y to the wire", ".sco: начало координат у основания, кронштейн тянется вдоль -y к проводу"),
            Role::Span => tr("A .sco across the road: its origin in the road's middle, y along the road; put instead of masts, one for all the wires over the road", ".sco поперёк дороги: начало координат посередине дороги, y вдоль неё; ставится вместо опор, одна на все провода над дорогой"),
            Role::Frog => tr("A .sco hung where the wire branches: its origin on the wire, y along it", ".sco, висящий там, где провод ветвится: начало координат на проводе, y вдоль него"),
            Role::Insulator => tr("A .sco hung where two sections meet: its origin on the wire, y along it", ".sco на стыке двух секций: начало координат на проводе, y вдоль него"),
            Role::Crossing => tr("A .sco hung where two wires cross: its origin where they cross, y along one of them", ".sco там, где пересекаются два провода: начало координат в точке пересечения, y вдоль одного из них"),
        }
    }

    /// What is missing without it.
    pub fn without(self) -> &'static str {
        match self {
            Role::Wire => tr("No wire spline: nothing of the wire is shown on the map (openOMSI still runs on trolley.txt)", "Нет сплайна провода: сам провод на карте не показан (openOMSI всё равно ездит по trolley.txt)"),
            Role::Mast | Role::Span => tr("No mast and no span wire: nothing holds the wire", "Нет ни опоры, ни поперечины: провод ничем не держится"),
            Role::Frog => tr("No frog: nothing is hung where the wire branches", "Нет стрелки: там, где провод ветвится, ничего не висит"),
            Role::Insulator => tr("No insulator: nothing is hung where two sections meet", "Нет изолятора: на стыке секций ничего не висит"),
            Role::Crossing => tr("No crossing piece: nothing is hung where two wires cross", "Нет крестовины: там, где пересекаются провода, ничего не висит"),
        }
    }
}

impl KitDef {
    pub fn file(&self, r: Role) -> &str {
        match r {
            Role::Wire => &self.wire,
            Role::Mast => &self.mast,
            Role::Span => &self.span,
            Role::Frog => &self.frog,
            Role::Insulator => &self.insulator,
            Role::Crossing => &self.crossing,
        }
        .trim()
    }

    pub fn file_mut(&mut self, r: Role) -> &mut String {
        match r {
            Role::Wire => &mut self.wire,
            Role::Mast => &mut self.mast,
            Role::Span => &mut self.span,
            Role::Frog => &mut self.frog,
            Role::Insulator => &mut self.insulator,
            Role::Crossing => &mut self.crossing,
        }
    }

    /// The kit as its `.cfg` file.
    pub fn text(&self) -> String {
        let mut s = String::from(HELP);
        let _ = writeln!(s, "[name]\n{}\n", self.name.replace(['\r', '\n'], " "));
        for r in Role::ALL {
            let _ = writeln!(s, "[{}]\n{}\n", r.key(), self.file(r));
        }
        let _ = writeln!(s, "[masts]\n{}\n{}\n{}\n{}", f(self.step), f(self.reach), f(self.turn), f(self.stray));
        s
    }

    /// A kit read from its `.cfg` (what it does not understand is left out, a `[style]` of
    /// openMapper 0.3.2 too; a block with no line after it is empty).
    pub fn parse(text: &str) -> KitDef {
        let mut k = KitDef::default();
        let lines: Vec<&str> = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).collect();
        // the lines of a block up to the next block or blank line
        let body = |i: usize| -> Vec<&str> { lines[i + 1..].iter().take_while(|l| !l.is_empty() && !l.starts_with('[')).copied().collect() };
        for (i, line) in lines.iter().enumerate() {
            let key = line.to_ascii_lowercase();
            let b = body(i);
            let first = b.first().map(|x| x.to_string()).unwrap_or_default();
            let num = |n: usize, d: f64| b.get(n).and_then(|l| l.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(d);
            match key.as_str() {
                "[name]" => k.name = first,
                "[masts]" => (k.step, k.reach, k.turn, k.stray) = (num(0, 30.0), num(1, 2.5), num(2, 0.0), num(3, 0.25)),
                _ => {
                    if let Some(r) = Role::ALL.into_iter().find(|r| key == format!("[{}]", r.key())) {
                        *k.file_mut(r) = first;
                    }
                }
            }
        }
        k
    }

    /// The wire spline's wires: their middle across it, how far apart, how high (None: the
    /// file is not there, or its profile is no pair of wires).
    pub fn profile(&self, roots: &Roots) -> Option<(f64, f64, f64)> {
        let def = omsi_scenery::sli::Spline::load(&roots.resolve(self.wire.trim())).ok()?;
        crate::trolley::wire_profile(&def)
    }

    /// How its pieces are laid out (the wire's height and spacing as `profile` says them).
    pub fn style(&self, profile: Option<(f64, f64, f64)>) -> Style {
        let (_, spacing, height) = profile.unwrap_or((0.0, 0.6, 5.6));
        let suspension = if !self.span.trim().is_empty() {
            Suspension::Span
        } else if !self.mast.trim().is_empty() {
            Suspension::Bracket
        } else {
            Suspension::Wires
        };
        Style { height, spacing, suspension, step: self.step.max(3.0), stray: self.stray.max(0.01), reach: self.reach }
    }

    /// What is wrong with it: files named that are not there, a wire spline that is no pair of
    /// wires.
    pub fn problems(&self, roots: &Roots) -> Vec<String> {
        let mut out = Vec::new();
        for r in Role::ALL {
            let v = self.file(r);
            if !v.is_empty() && !roots.resolve(v).is_file() {
                out.push(format!("{}: {v} {}", r.name(), tr("is not there", "не найден")));
            }
        }
        if !self.wire.trim().is_empty() && roots.resolve(self.wire.trim()).is_file() && self.profile(roots).is_none() {
            out.push(tr("the wire spline's profile is no pair of thin wires over 3 m: it is laid as it is, and openOMSI will not take it for the wire without trolley.txt", "профиль сплайна провода: не пара тонких проводов выше 3 м: он кладётся как есть, и openOMSI без trolley.txt не примет его за провод").into());
        }
        out
    }
}

/// Where a kit is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// In the map's folder: this map only.
    Map,
    /// In the content folder: every map.
    Shared,
}

/// A kit on disk: `map:<stem>` or `shared:<stem>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitRef {
    pub scope: Scope,
    pub stem: String,
}

impl KitRef {
    pub fn id(&self) -> String {
        format!("{}:{}", if self.scope == Scope::Map { "map" } else { "shared" }, self.stem)
    }

    pub fn of_id(id: &str) -> Option<KitRef> {
        let (s, stem) = id.split_once(':')?;
        let scope = match s {
            "map" => Scope::Map,
            "shared" => Scope::Shared,
            _ => return None,
        };
        Some(KitRef { scope, stem: stem.to_string() })
    }

    fn dir(scope: Scope, roots: &Roots, map_dir: &Path) -> PathBuf {
        match scope {
            Scope::Map => map_dir.join("trolley"),
            Scope::Shared => roots.content.join("openMapper").join("trolley"),
        }
    }

    pub fn path(&self, roots: &Roots, map_dir: &Path) -> PathBuf {
        KitRef::dir(self.scope, roots, map_dir).join(format!("{}.cfg", self.stem))
    }
}

/// A file name for a kit's name.
pub fn stem_of(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.trim_matches('_').is_empty() { "kit".into() } else { s }
}

/// Every kit the map can use: its own, then the shared ones.
pub fn list(roots: &Roots, map_dir: &Path) -> Vec<(KitRef, KitDef)> {
    let mut out = Vec::new();
    for scope in [Scope::Map, Scope::Shared] {
        let mut here: Vec<(KitRef, KitDef)> = std::fs::read_dir(KitRef::dir(scope, roots, map_dir))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                (p.extension()? == "cfg").then_some(())?;
                let stem = p.file_stem()?.to_string_lossy().to_string();
                let text = omsi_cfg::decode_text(&std::fs::read(&p).ok()?);
                Some((KitRef { scope, stem }, KitDef::parse(&text)))
            })
            .collect();
        here.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()));
        out.extend(here);
    }
    out
}

pub fn load(roots: &Roots, map_dir: &Path, id: &str) -> Option<KitDef> {
    let r = KitRef::of_id(id)?;
    Some(KitDef::parse(&omsi_cfg::decode_text(&std::fs::read(r.path(roots, map_dir)).ok()?)))
}

/// The kit written; the kit as written.
pub fn save(roots: &Roots, map_dir: &Path, r: &KitRef, k: &KitDef) -> anyhow::Result<KitDef> {
    let p = r.path(roots, map_dir);
    std::fs::create_dir_all(p.parent().unwrap_or(map_dir))?;
    crate::doc::safe::write_atomic(&p, k.text().replace('\n', "\r\n").as_bytes())?;
    crate::hot::own_change();
    Ok(k.clone())
}

/// A kit moved between the map and every map (its file: the map's wire names it again).
pub fn move_to(roots: &Roots, map_dir: &Path, r: &KitRef, to: Scope) -> anyhow::Result<KitRef> {
    let new = KitRef { scope: to, stem: r.stem.clone() };
    let (a, b) = (r.path(roots, map_dir), new.path(roots, map_dir));
    anyhow::ensure!(!b.exists(), "{}", tr("a kit of that name is there already", "комплект с таким именем уже есть"));
    std::fs::create_dir_all(b.parent().unwrap_or(map_dir))?;
    std::fs::rename(&a, &b).or_else(|_| std::fs::copy(&a, &b).and_then(|_| std::fs::remove_file(&a)))?;
    Ok(new)
}

// ------------------------------------------------------------------------- on the map

fn put_object(doc: &mut Document, hist: &mut History, file: &str, at: DVec3, heading: f64) -> i64 {
    let id = doc.new_id();
    let k = tile_of(at.truncate());
    if !doc.tiles.contains_key(&k) {
        return id;
    }
    hist.touch_tile(doc, k);
    let local = at.truncate() - tile_origin(k);
    let above = at.z - doc.ground(at.truncate());
    let t = doc.tiles.get_mut(&k).unwrap();
    t.tile.objects.push(MapObject { file: file.to_string(), id, pos: [local.x, local.y, above], rot: [crate::roads::norm_deg(heading), 0.0, 0.0], ..Default::default() });
    t.touch_content();
    id
}

fn put_spline(doc: &mut Document, hist: &mut History, s: MapSpline, at: DVec2) -> i64 {
    let k = tile_of(at);
    if !doc.tiles.contains_key(&k) {
        return s.id;
    }
    hist.touch_tile(doc, k);
    let id = s.id;
    let t = doc.tiles.get_mut(&k).unwrap();
    t.tile.splines.push(s);
    t.touch_content();
    id
}

/// The points of a line without those that lie on the straight between their neighbours.
fn simplified(pts: &[DVec3], tol: f64) -> Vec<DVec3> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let ab = b - a;
    let far = (1..pts.len() - 1)
        .map(|i| {
            let t = if ab.length_squared() > 1e-9 { ((pts[i] - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            (i, (a + ab * t).distance(pts[i]))
        })
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .unwrap();
    if far.1 <= tol {
        return vec![a, b];
    }
    let mut left = simplified(&pts[..=far.0], tol);
    left.pop();
    left.extend(simplified(&pts[far.0..], tol));
    left
}

/// A copy of a road piece `off` metres to its right (an arc keeps its centre, as
/// `parallel::copy` makes them): its tile, the copy, where it starts. None where the bend is
/// too tight for it.
pub(crate) fn sideways(s: &MapSpline, org: DVec2, off: f64) -> Option<(MapSpline, DVec2)> {
    let h = s.heading.to_radians();
    let right = DVec2::new(h.cos(), -h.sin());
    let start = org + DVec2::new(s.pos[0], s.pos[1]) + right * off;
    let (radius, length) = if s.radius == 0.0 {
        (0.0, s.length)
    } else {
        let r = s.radius - off;
        if r == 0.0 || r.signum() != s.radius.signum() {
            return None;
        }
        (r, s.length * r / s.radius)
    };
    let scale = s.length / length.max(0.01);
    let no = tile_origin(tile_of(start));
    let c = MapSpline { pos: [start.x - no.x, start.y - no.y, s.pos[2]], radius, length, grad_start: s.grad_start * scale, grad_end: s.grad_end * scale, ..s.clone() };
    Some((c, start))
}

/// How new wire is shown with a kit: its wire splines, its supports.
#[derive(Clone, Copy)]
pub struct Use<'a> {
    pub kit: &'a KitDef,
    pub wires: bool,
    pub masts: bool,
}

/// The style supports are put with: the kit's own, or for the map maker's masts one that puts
/// them as the kit says (every `step` m, `reach` from the wire). None: nothing to put.
fn support_style(k: &KitDef) -> Option<Style> {
    let st = k.style(None);
    (st.suspension != Suspension::Wires).then_some(st)
}

/// The wire splines of a span: a copy of the road piece it runs over, moved over its lane, or
/// straight pieces along its points; their IDCodes kept in it.
fn lay_wire(doc: &mut Document, hist: &mut History, roots: &Roots, span: &mut Span, road: Option<RoadLane>, k: &KitDef) {
    let wire = k.wire.trim().to_string();
    if wire.is_empty() {
        return;
    }
    // (the wire spline's wires hang `mid` right of its line and `height` over it)
    let (mid, _, height) = k.profile(roots).unwrap_or((0.0, 0.0, 0.0));
    match road {
        Some(r) => {
            let Some(sp) = doc.spline(r.tile, r.id).cloned() else { return };
            // (a copy of the road piece: the wire follows its bends, gradients and cant)
            let base = MapSpline { file: wire.clone(), id: doc.new_id(), prev_id: 0, next_id: 0, mirror: false, terrain_align: None, terrain_align_flag: false, rules: Vec::new(), ..sp.clone() };
            if let Some((w, at)) = sideways(&base, tile_origin(r.tile), r.x - mid) {
                span.laid.push(put_spline(doc, hist, w, at));
            }
        }
        None => {
            let pts = simplified(&span.points, 0.05);
            for w in pts.windows(2) {
                let (a, b) = (w[0], w[1]);
                let flat = (b - a).truncate().length();
                if flat < 0.05 {
                    continue;
                }
                let h = crate::roads::heading_of((b - a).truncate());
                let hr = h.to_radians();
                // (the spline's line where its wires hang over the span's points)
                let start = a.truncate() - DVec2::new(hr.cos(), -hr.sin()) * mid;
                let t = tile_of(start);
                let local = start - tile_origin(t);
                let grad = (b.z - a.z) / flat * 100.0;
                let s = MapSpline { file: wire.clone(), id: doc.new_id(), pos: [local.x, local.y, a.z - height], heading: h, length: flat, grad_start: grad, grad_end: grad, ..Default::default() };
                span.laid.push(put_spline(doc, hist, s, start));
            }
        }
    }
}

/// The supports of the pairs of wires `pairs` across the road piece `road` (masts, or span
/// wires made for the road as it needs them): their IDCodes.
fn lay_supports(doc: &mut Document, hist: &mut History, k: &KitDef, road: RoadLane, pairs: &[f64]) -> Vec<i64> {
    let Some(st) = support_style(k) else { return Vec::new() };
    let Some(sp) = doc.spline(road.tile, road.id).cloned() else { return Vec::new() };
    let curve = omsi_geometry::SplineCurve::from_map(&sp, tile_origin(road.tile));
    let at = |s: f64| (curve.point_at(s), curve.heading_at(s));
    let mut ids = Vec::new();
    for put in crate::trolley_style::supports(&st, &at, sp.length, sp.radius, pairs) {
        // (a mast turned as its model needs; a span wire as it is, along the road)
        let (file, turn) = match put.piece {
            Piece::Span => (k.span.trim(), 0.0),
            Piece::Mast => (k.mast.trim(), k.turn),
            _ => continue,
        };
        ids.push(put_object(doc, hist, file, put.pos, put.heading + turn));
    }
    ids
}

/// The wire splines and supports of new spans (their places in `w`, and the road lane each runs
/// over): a span wire holds every pair over its road, a mast one.
fn lay(doc: &mut Document, hist: &mut History, roots: &Roots, w: &mut Wire, new: &[(usize, Option<RoadLane>)], u: Use) {
    let k = u.kit;
    let mut by_road: Vec<(RoadLane, Vec<usize>)> = Vec::new();
    for &(i, road) in new {
        let Some(span) = w.spans.get_mut(i) else { continue };
        if u.wires {
            lay_wire(doc, hist, roots, span, road, k);
        }
        if let Some(r) = road {
            match by_road.iter_mut().find(|g| g.0.tile == r.tile && g.0.id == r.id) {
                Some(g) => g.1.push(i),
                None => by_road.push((r, vec![i])),
            }
        }
    }
    if !u.masts {
        return;
    }
    let shared = support_style(k).is_some_and(|st| st.suspension == Suspension::Span);
    for (r, spans) in by_road {
        let groups: Vec<Vec<usize>> = if shared { vec![spans] } else { spans.into_iter().map(|i| vec![i]).collect() };
        for g in groups {
            let pairs: Vec<f64> = g.iter().filter_map(|i| w.spans[*i].road.map(|x| x.x)).collect();
            let pairs = if pairs.len() == g.len() { pairs } else { vec![r.x] };
            let ids = lay_supports(doc, hist, k, r, &pairs);
            for i in g {
                w.spans[i].laid.extend(ids.iter().copied());
            }
        }
    }
}

/// Where the supports of new spans would stand, shown before they are laid: each pole from its
/// foot to its top.
pub fn ghost_supports(doc: &Document, k: &KitDef, spans: &[(Span, Option<RoadLane>)]) -> Vec<(DVec3, DVec3)> {
    let Some(st) = support_style(k) else { return Vec::new() };
    let mut by_road: Vec<(RoadLane, Vec<f64>)> = Vec::new();
    for r in spans.iter().filter_map(|s| s.1) {
        match by_road.iter_mut().find(|g| g.0.tile == r.tile && g.0.id == r.id && st.suspension == Suspension::Span) {
            Some(g) => g.1.push(r.x),
            None => by_road.push((r, vec![r.x])),
        }
    }
    let top = DVec3::Z * (st.height + 1.5);
    let mut out = Vec::new();
    for (r, pairs) in by_road {
        let Some(sp) = doc.spline(r.tile, r.id) else { continue };
        let curve = omsi_geometry::SplineCurve::from_map(sp, tile_origin(r.tile));
        let at = |s: f64| (curve.point_at(s), curve.heading_at(s));
        for p in crate::trolley_style::supports(&st, &at, sp.length, sp.radius, &pairs) {
            match p.piece {
                Piece::Span => {
                    // (its poles shown past the outermost pair: where a span wire's stand)
                    let poles = pairs.iter().fold(0.0f64, |m, x| m.max(x.abs())) + st.reach;
                    let right = crate::roads::right(p.heading);
                    for side in [-1.0, 1.0] {
                        let foot = p.pos + DVec3::new(right.x, right.y, 0.0) * poles * side;
                        out.push((foot, foot + top));
                    }
                }
                _ => out.push((p.pos, p.pos + top)),
            }
        }
    }
    out
}

/// Take away objects and splines by IDCode (what a span laid, the marks put).
fn remove(doc: &mut Document, hist: &mut History, ids: &[i64]) {
    for id in ids {
        if let Some((k, _)) = doc.find_spline(*id) {
            hist.touch_tile(doc, k);
            doc.delete_spline(k, *id);
            continue;
        }
        let k = doc.tiles.iter().find(|(_, t)| t.tile.objects.iter().any(|o| o.id == *id)).map(|(k, _)| *k);
        if let Some(k) = k {
            hist.touch_tile(doc, k);
            doc.delete_object(k, *id);
        }
    }
}

/// The frogs, insulators and crossings put again where the wire has them now, as its kit
/// names them; their IDCodes kept in the wire.
fn put_marks(doc: &mut Document, hist: &mut History, roots: Option<&Roots>) {
    let Some(mut w) = doc.traffic.trolley.clone() else { return };
    remove(doc, hist, &w.marks);
    w.marks.clear();
    if let Some(kit) = roots.and_then(|r| w.kit.as_deref().and_then(|id| load(r, &doc.dir, id))) {
        let mut ids = Vec::new();
        for (file, at, heading) in marks(&w, &kit) {
            ids.push(put_object(doc, hist, &file, at, heading));
        }
        w.marks = ids;
    }
    doc.traffic.trolley = Some(w);
}

/// Where a kit's frogs, insulators and crossings go on a wire: (file, where, heading).
pub fn marks(w: &Wire, kit: &KitDef) -> Vec<(String, DVec3, f64)> {
    let js = crate::trolley::joints(w);
    // (the way the wire runs through a joint: along its first span there)
    let heading = |j: &crate::trolley::Joint| {
        let (i, far) = j.ends[0];
        let p = &w.spans[i].points;
        let d = if far { p[p.len() - 1] - p[p.len() - 2] } else { p[1] - p[0] };
        crate::roads::heading_of(d.truncate())
    };
    let mut out = Vec::new();
    if !kit.frog.trim().is_empty() {
        for j in js.iter().filter(|j| j.ends.len() == 3) {
            out.push((kit.frog.trim().to_string(), j.pos, heading(j)));
        }
    }
    if !kit.insulator.trim().is_empty() {
        for (p, _, _) in crate::trolley::section_breaks(w, &js) {
            if let Some(j) = js.iter().find(|j| j.pos.distance(p) < 0.01) {
                out.push((kit.insulator.trim().to_string(), p, heading(j)));
            }
        }
    }
    if !kit.crossing.trim().is_empty() {
        for (p, h) in crate::trolley::crossings(w) {
            out.push((kit.crossing.trim().to_string(), p, h));
        }
    }
    out
}

/// The map's wire made `after` in one undo step, with what shows it: the new spans (their
/// places in `after`, and the road lane each runs over) get the kit's wire splines and
/// supports, what spans no longer there had laid goes, the frogs, insulators and crossings
/// stand where the wire's are.
pub fn apply(ed: &mut Editor, roots: Option<&Roots>, mut after: Option<Wire>, new: Vec<(usize, Option<RoadLane>)>, u: Option<Use>) {
    let Some(doc) = ed.doc.as_mut() else { return };
    let hist = &mut ed.history;
    hist.begin(tr("Trolleybus wire", "Контактная сеть"));
    hist.touch_traffic(doc);
    hist.touch_global(doc);
    let kept: std::collections::HashSet<i64> = after.iter().flat_map(|w| w.spans.iter().flat_map(|s| s.laid.iter().copied())).collect();
    let gone: Vec<i64> = doc.traffic.trolley.iter().flat_map(|w| w.spans.iter().flat_map(|s| s.laid.iter().copied())).filter(|id| !kept.contains(id)).collect();
    remove(doc, hist, &gone);
    // (the marks put last time go with the wire they stood on)
    if let (Some(a), Some(b)) = (after.as_mut(), doc.traffic.trolley.as_ref()) {
        a.marks = b.marks.clone();
    } else if after.is_none() {
        let old = doc.traffic.trolley.as_ref().map(|w| w.marks.clone()).unwrap_or_default();
        remove(doc, hist, &old);
    }
    if let (Some(w), Some(roots), Some(u)) = (after.as_mut(), roots, u) {
        lay(doc, hist, roots, w, &new, u);
    }
    doc.traffic.trolley = after;
    put_marks(doc, hist, roots);
    doc.traffic.touch(crate::traffic::File::Trolley);
    hist.commit();
}

/// The map's wire laid again with its kit as it is now (`new`; it was `old`): what every span
/// laid goes and is laid again where it was (its wire splines if it had them, its supports if
/// it had them), the wire moved up or down as much as the set's height changed, the frogs,
/// insulators and crossings put again. One undo step; how many spans were laid again.
pub fn renew(ed: &mut Editor, roots: &Roots, old: &KitDef, new: &KitDef) -> usize {
    let Some(doc) = ed.doc.as_mut() else { return 0 };
    let Some(mut w) = doc.traffic.trolley.clone() else { return 0 };
    let hist = &mut ed.history;
    hist.begin(tr("Lay the wire again with its wire set", "Переложить провод по комплекту"));
    hist.touch_traffic(doc);
    hist.touch_global(doc);
    // (another wire spline hangs its wires higher or lower: the game's wire with them)
    let dh = match (old.profile(roots), new.profile(roots)) {
        (Some(a), Some(b)) => b.2 - a.2,
        _ => 0.0,
    };
    let mut wires = Vec::new();
    let mut supports = Vec::new();
    for (i, sp) in w.spans.iter_mut().enumerate() {
        if sp.laid.is_empty() {
            continue;
        }
        if sp.laid.iter().any(|id| doc.find_spline(*id).is_some()) {
            wires.push((i, sp.road));
        }
        if sp.road.is_some() && sp.laid.iter().any(|id| doc.find_spline(*id).is_none()) {
            supports.push((i, sp.road));
        }
        let ids = std::mem::take(&mut sp.laid);
        remove(doc, hist, &ids);
        if dh != 0.0 {
            for p in sp.points.iter_mut() {
                p.z += dh;
            }
            if let Some(r) = sp.road.as_mut() {
                r.height += dh;
            }
        }
    }
    if dh != 0.0 {
        for s in w.switches.iter_mut() {
            s.pos.z += dh;
        }
        for i in w.insulators.iter_mut() {
            i.pos.z += dh;
        }
    }
    let n = wires.len().max(supports.len());
    lay(doc, hist, roots, &mut w, &wires, Use { kit: new, wires: true, masts: false });
    lay(doc, hist, roots, &mut w, &supports, Use { kit: new, wires: false, masts: true });
    doc.traffic.trolley = Some(w);
    put_marks(doc, hist, Some(roots));
    doc.traffic.touch(crate::traffic::File::Trolley);
    hist.commit();
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_map::MapObject;

    fn kit() -> KitDef {
        KitDef { name: "Test net".into(), wire: "Splines\\Net\\wire.sli".into(), mast: "Sceneryobjects\\Net\\mast.sco".into(), frog: "Sceneryobjects\\Net\\frog.sco".into(), step: 30.0, reach: 2.5, turn: -90.0, ..Default::default() }
    }

    /// The map maker's own wire spline: a pair of wires 0.6 m apart, 5.6 m up, `mid` across.
    fn content(roots: &Roots, mid: f64) {
        wire_spline(roots, "wire.sli", mid, 5.6);
        let obj = roots.content.join("Sceneryobjects").join("Net");
        std::fs::create_dir_all(&obj).unwrap();
        for o in ["mast.sco", "frog.sco", "span.sco", "crossing.sco"] {
            std::fs::write(obj.join(o), "[mesh]\r\nx.o3d\r\n").unwrap();
        }
    }

    /// A wire spline `Splines\Net\<file>` of two thin strips, `mid` across its line, `h` high.
    pub(crate) fn wire_spline(roots: &Roots, file: &str, mid: f64, h: f64) {
        let dir = roots.content.join("Splines").join("Net");
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = String::from("[texture]\r\nw.tga\r\n\r\n");
        for c in [mid - 0.3, mid + 0.3] {
            s += "[profile]\r\n0\r\n\r\n";
            for (dx, z) in [(-0.006, h), (0.006, h)] {
                s += &format!("[profilepnt]\r\n{:.3}\r\n{z}\r\n0\r\n1\r\n\r\n", c + dx);
            }
        }
        std::fs::write(dir.join(file), s).unwrap();
    }

    #[test]
    fn a_kit_reads_back_as_it_was_written_and_as_written_by_hand() {
        let k = kit();
        let text = k.text();
        assert_eq!(KitDef::parse(&text), k, "{text}");
        let hand = "[name]\nMy net\n\n[wire]\nSplines\\A\\w.sli  # mine\n\n[mast]\nSceneryobjects\\A\\m.sco\n\n[frog]\n\n[masts]\n40\n3\n";
        let h = KitDef::parse(hand);
        assert_eq!((h.name.as_str(), h.wire.as_str(), h.frog.as_str(), h.insulator.as_str(), h.step, h.reach, h.turn, h.stray), ("My net", "Splines\\A\\w.sli", "", "", 40.0, 3.0, 0.0, 0.25));
        let spanned = KitDef { span: "Sceneryobjects\\A\\span.sco".into(), stray: 0.4, ..kit() };
        assert_eq!(KitDef::parse(&spanned.text()), spanned);
        assert_eq!(spanned.style(None).suspension, Suspension::Span, "a span wire is put instead of masts");
        // a set openMapper 0.3.2 made itself: read as a set of the files it made, its style left out
        let old = "[name]\nCity\n\n[wire]\nSplines\\openMapper\\trolley\\M_City\\wire.sli\n\n[mast]\n\n[frog]\nSceneryobjects\\openMapper\\trolley\\M_City\\frog.sco\n\n[insulator]\n\n[crossing]\n\n[masts]\n30\n2.5\n0\n\n[style]\nheight 5.6\nsuspension span\npole steel\n";
        let o = KitDef::parse(old);
        assert_eq!((o.wire.as_str(), o.frog.as_str(), o.span.as_str()), ("Splines\\openMapper\\trolley\\M_City\\wire.sli", "Sceneryobjects\\openMapper\\trolley\\M_City\\frog.sco", ""));
        assert!(!o.text().contains("[style]"));
    }

    #[test]
    fn a_line_keeps_only_its_corners() {
        let pts: Vec<DVec3> = [(0.0, 0.0), (5.0, 0.01), (10.0, 0.0), (10.0, 10.0)].iter().map(|p| DVec3::new(p.0, p.1, 6.0)).collect();
        assert_eq!(simplified(&pts, 0.05), vec![pts[0], pts[2], pts[3]]);
    }

    #[test]
    fn kits_are_the_maps_or_every_maps() {
        let roots = crate::doc::tests::scratch("trolley_kits");
        let map = roots.content.join("maps").join("M");
        let r = KitRef { scope: Scope::Map, stem: stem_of("Test net") };
        save(&roots, &map, &r, &kit()).unwrap();
        assert_eq!(list(&roots, &map).len(), 1);
        let shared = move_to(&roots, &map, &r, Scope::Shared).unwrap();
        assert_eq!(shared.id(), "shared:Test_net");
        assert!(roots.content.join("openMapper/trolley/Test_net.cfg").is_file());
        assert_eq!(load(&roots, &map, &shared.id()), Some(kit()));
        assert_eq!(list(&roots, &roots.content.join("maps").join("Other"))[0].0, shared);
        // (files named that are not there are named)
        assert_eq!(kit().problems(&roots).len(), 3);
    }

    /// Laid over a road: the map maker's wire spline moved over the lane and their masts
    /// beside it, their frog where three spans meet (the kit names no insulator: none), all
    /// gone again with one undo; a kit changed renews what is laid.
    #[test]
    fn the_wire_is_shown_with_the_kits_files_and_undone_in_one_step() {
        let roots = crate::doc::tests::scratch("trolley_kit_lay");
        content(&roots, 0.4);
        let mut ed = Editor::default();
        let mut doc = crate::selection::tests::flat_map(1);
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.push(MapSpline { file: "Splines\\road.sli".into(), id: 500, pos: [10.0, 50.0, 0.0], heading: 90.0, length: 100.0, ..Default::default() });
        let k = kit();
        assert!(k.problems(&roots).is_empty(), "{:?}", k.problems(&roots));
        assert_eq!(k.profile(&roots).map(|p| (p.0 * 10.0).round() / 10.0), Some(0.4));
        let r = KitRef { scope: Scope::Map, stem: stem_of(&k.name) };
        save(&roots, &doc.dir, &r, &k).unwrap();
        ed.doc = Some(doc);
        let at = |x: f64, y: f64| DVec3::new(x, y, 5.6);
        let spans = vec![
            (Span { section: 1, points: vec![at(10.0, 48.4), at(110.0, 48.4)], road: Some(RoadLane { tile: (0, 0), id: 500, x: 1.6, height: 5.6 }), ..Default::default() }, Some(RoadLane { tile: (0, 0), id: 500, x: 1.6, height: 5.6 })),
            (Span { section: 1, points: vec![at(110.0, 48.4), at(150.0, 48.4)], ..Default::default() }, None),
            (Span { section: 2, points: vec![at(110.0, 48.4), at(130.0, 80.0)], ..Default::default() }, None),
        ];
        let mut w = crate::trolley::or_new(None);
        w.kit = Some(r.id());
        let added = crate::trolley::add_spans(&mut w, spans);
        apply(&mut ed, Some(&roots), Some(w), added, Some(Use { kit: &k, wires: true, masts: true }));
        let doc = ed.doc.as_ref().unwrap();
        let t = &doc.tiles[&(0, 0)].tile;
        let count = |f: &str| t.objects.iter().filter(|o| o.file == f).count();
        let wires: Vec<&MapSpline> = t.splines.iter().filter(|s| s.file == k.wire).collect();
        // (masts evenly along the 100 m road, none more than 30 m apart)
        assert_eq!((wires.len(), count(&k.mast), count(&k.frog)), (3, 4, 1));
        // (the road's copy moved right by the lane's 1.6 m less the spline's own 0.4 m:
        // heading 90 is east, its right is south)
        assert!((wires[0].pos[1] - 48.8).abs() < 1e-6 && (wires[0].pos[0] - 10.0).abs() < 1e-6, "{:?}", wires[0].pos);
        let w = doc.traffic.trolley.as_ref().unwrap();
        assert_eq!(w.marks.len(), 1);
        let back = crate::trolley::parse(&crate::trolley::text(w));
        assert_eq!((back.kit.clone(), back.marks.clone()), (w.kit.clone(), w.marks.clone()));
        // a span deleted takes what it laid; the frog goes with the branch
        let mut less = w.clone();
        less.spans.remove(2);
        crate::trolley::set(&mut ed, Some(&roots), Some(less));
        let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
        assert_eq!(t.objects.iter().filter(|o| o.file == k.frog).count(), 0);
        ed.undo();
        // a kit changed: the wire is laid again, its masts the kit's new mast
        let mut k2 = k.clone();
        k2.mast = "Sceneryobjects\\Net\\frog.sco".into();
        assert_eq!(renew(&mut ed, &roots, &k, &k2), 3);
        let t = &ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile;
        assert_eq!((t.objects.iter().filter(|o| o.file == k.mast).count(), t.objects.iter().filter(|o| o.file == k.frog).count()), (0, 5));
        assert_eq!(t.splines.iter().filter(|s| s.file == k.wire).count(), 3);
        ed.undo();
        ed.undo();
        let doc = ed.doc.as_ref().unwrap();
        assert!(doc.traffic.trolley.is_none());
        let t = &doc.tiles[&(0, 0)].tile;
        assert!(t.objects.is_empty() && t.splines.len() == 1, "{:?}", t.objects);
    }

    /// A set with a span wire: one across the road holds both ways' wires, a crossing piece
    /// where another wire crosses; given a higher wire spline, the set lays the wire again,
    /// the game's wire moved up with it, all of it one undo step.
    #[test]
    fn a_span_wire_set_is_laid_and_laid_again_when_it_changes() {
        let roots = crate::doc::tests::scratch("trolley_kit_span");
        content(&roots, 0.0);
        wire_spline(&roots, "higher.sli", 0.0, 6.0);
        let mut ed = Editor::default();
        let mut doc = crate::selection::tests::flat_map(1);
        doc.tiles.get_mut(&(0, 0)).unwrap().tile.splines.push(MapSpline { file: "Splines\\road.sli".into(), id: 500, pos: [20.0, 150.0, 0.0], heading: 90.0, length: 120.0, ..Default::default() });
        let k = KitDef { name: "City".into(), wire: "Splines\\Net\\wire.sli".into(), span: "Sceneryobjects\\Net\\span.sco".into(), crossing: "Sceneryobjects\\Net\\crossing.sco".into(), ..Default::default() };
        assert!(k.problems(&roots).is_empty(), "{:?}", k.problems(&roots));
        let r = KitRef { scope: Scope::Map, stem: "Span_city".into() };
        save(&roots, &doc.dir, &r, &k).unwrap();
        assert_eq!(load(&roots, &doc.dir, &r.id()), Some(k.clone()));
        ed.doc = Some(doc);
        // the road east, its kerb lanes 1.75 m either side (heading 90: right is south)
        let h = 5.6;
        let east = RoadLane { tile: (0, 0), id: 500, x: 1.75, height: h };
        let west = RoadLane { x: -1.75, ..east };
        let spans = vec![
            (Span { section: 1, points: vec![DVec3::new(20.0, 148.25, h), DVec3::new(140.0, 148.25, h)], road: Some(east), ..Default::default() }, Some(east)),
            (Span { section: 1, points: vec![DVec3::new(140.0, 151.75, h), DVec3::new(20.0, 151.75, h)], road: Some(west), ..Default::default() }, Some(west)),
            // (a wire crossing the road, drawn by hand)
            (Span { section: 1, points: vec![DVec3::new(80.0, 100.0, h), DVec3::new(80.0, 200.0, h)], ..Default::default() }, None),
        ];
        let mut w = crate::trolley::or_new(None);
        w.kit = Some(r.id());
        let added = crate::trolley::add_spans(&mut w, spans);
        apply(&mut ed, Some(&roots), Some(w), added, Some(Use { kit: &k, wires: true, masts: true }));
        let objects = |ed: &Editor| ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.objects.clone();
        let o = objects(&ed);
        let spans_put: Vec<&MapObject> = o.iter().filter(|o| o.file == k.span).collect();
        // (120 m of road, a span wire at most 30 m apart: four in the road's middle, each
        // holding both pairs, along the road)
        assert_eq!(spans_put.len(), 4, "{:?}", o.iter().map(|o| &o.file).collect::<Vec<_>>());
        for (i, sp) in spans_put.iter().enumerate() {
            assert!((sp.pos[0] - (20.0 + 15.0 + 30.0 * i as f64)).abs() < 1e-6 && (sp.pos[1] - 150.0).abs() < 1e-6, "{:?}", sp.pos);
            assert!((sp.rot[0] - 90.0).abs() < 1e-9);
        }
        // (two wires crossing the third: a crossing piece where the middles cross)
        assert_eq!(o.iter().filter(|o| o.file == k.crossing).count(), 2);
        let w = ed.doc.as_ref().unwrap().traffic.trolley.clone().unwrap();
        assert_eq!(w.spans[0].laid.iter().filter(|id| o.iter().any(|x| x.id == **id)).count(), 4);
        // a higher wire spline: laid again, the game's wire with it
        let higher = KitDef { wire: "Splines\\Net\\higher.sli".into(), ..k.clone() };
        assert_eq!(renew(&mut ed, &roots, &k, &higher), 3);
        let w2 = ed.doc.as_ref().unwrap().traffic.trolley.clone().unwrap();
        assert!(w2.spans.iter().all(|s| s.points.iter().all(|p| (p.z - 6.0).abs() < 1e-6)));
        assert_eq!(w2.spans[0].road.map(|r| (r.height * 1e6).round() / 1e6), Some(6.0));
        assert_eq!(objects(&ed).iter().filter(|o| o.file == k.span).count(), 4);
        let wire_splines = ed.doc.as_ref().unwrap().tiles[&(0, 0)].tile.splines.iter().filter(|s| s.file == higher.wire).count();
        assert_eq!(wire_splines, 2 + 1);
        ed.undo();
        assert_eq!(ed.doc.as_ref().unwrap().traffic.trolley.as_ref(), Some(&w));
        ed.undo();
        assert!(objects(&ed).is_empty());
    }
}
