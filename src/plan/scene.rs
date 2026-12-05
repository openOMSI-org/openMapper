//! The plan laid out on its page: the map's shapes (`PlanData`) in the style's colours, cut
//! to the area chosen and put at its scale, with the labels, the legend, the scale bar, the
//! north arrow and the title. Page millimetres, y down. Written as SVG (`svg`), painted as a
//! picture (`raster`) and shown in the window's preview from the same scene.

use std::collections::HashMap;

use glam::DVec2;

use super::gather::PlanData;
use super::geom::{self, Class};
use super::style::{Background, Cover, Layer, Orientation, PlanStyle, Rgba};
use crate::doc::TileKey;
use crate::i18n::tr;

/// What part of the map goes on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Area {
    Whole,
    /// These tiles (the rest is left blank).
    Tiles(Vec<TileKey>),
    /// A rectangle (world metres, two corners).
    Rect(DVec2, DVec2),
}

/// How a shape is filled and outlined.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Paint {
    pub fill: Option<Rgba>,
    pub stroke: Option<Rgba>,
    pub width: f64,
    pub dash: Vec<f64>,
}

impl Paint {
    pub fn fill(c: Rgba) -> Paint {
        Paint { fill: c.visible().then_some(c), ..Default::default() }
    }

    pub fn line(c: Rgba, width: f64) -> Paint {
        Paint { stroke: (c.visible() && width > 0.0).then_some(c), width, ..Default::default() }
    }

    fn both(fill: Rgba, stroke: Rgba, width: f64) -> Paint {
        Paint { fill: fill.visible().then_some(fill), stroke: (stroke.visible() && width > 0.0).then_some(stroke), width, dash: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Closed rings (an area, its holes wound the other way) or open lines.
    Path { rings: Vec<Vec<DVec2>>, closed: bool, paint: Option<Paint> },
    Circle { c: DVec2, r: f64, paint: Option<Paint> },
    /// `size` mm; `angle` degrees clockwise; the halo is drawn under the letters.
    Text { at: DVec2, size: f64, text: String, anchor: Anchor, angle: f64, bold: bool, fill: Rgba, halo: Option<(Rgba, f64)> },
}

/// One group of the picture (an Inkscape layer in the SVG).
#[derive(Clone, Debug, PartialEq)]
pub struct SLayer {
    pub id: &'static str,
    pub label: String,
    /// Cut at the map's frame.
    pub clipped: bool,
    pub paint: Paint,
    /// The same shapes drawn first in this paint (a road's edge under all the roads).
    pub under: Option<Paint>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Page size (mm).
    pub w: f64,
    pub h: f64,
    pub title: String,
    pub font: String,
    pub paper: Option<Rgba>,
    /// What the map is cut to: rectangles (x, y, w, h, mm).
    pub clip: Vec<[f64; 4]>,
    pub layers: Vec<SLayer>,
    /// The scale, 1:`scale`, and mm per metre.
    pub scale: f64,
    pub k: f64,
    /// The world rectangle the frame shows, and the frame on the page (mm).
    pub view: (DVec2, DVec2),
    pub frame: [f64; 4],
}

impl Scene {
    /// A world point on the page.
    pub fn to_page(&self, p: DVec2) -> DVec2 {
        DVec2::new(self.frame[0] + (p.x - self.view.0.x) * self.k, self.frame[1] + (self.view.1.y - p.y) * self.k)
    }

    /// A page point in the world.
    pub fn to_world(&self, q: DVec2) -> DVec2 {
        DVec2::new(self.view.0.x + (q.x - self.frame[0]) / self.k, self.view.1.y - (q.y - self.frame[1]) / self.k)
    }
}

/// Points to millimetres.
pub const PT: f64 = 25.4 / 72.0;

/// Roughly how wide a text is (mm) at `size` mm: for keeping labels apart and sizing the
/// legend, before any font is at hand.
pub fn text_width(text: &str, size: f64, bold: bool) -> f64 {
    text.chars().count() as f64 * size * if bold { 0.6 } else { 0.55 }
}

fn tile_rect(k: TileKey, ts: f64) -> (DVec2, DVec2) {
    let o = crate::doc::tile_origin(k);
    (o, o + DVec2::splat(ts))
}

/// The world rectangle of an area.
pub fn area_bounds(d: &PlanData, area: &Area) -> Option<(DVec2, DVec2)> {
    let tiles: &[TileKey] = match area {
        Area::Rect(a, b) => return ((b.x - a.x).abs() > 1.0 && (b.y - a.y).abs() > 1.0).then(|| (a.min(*b), a.max(*b))),
        Area::Tiles(t) if !t.is_empty() => t,
        _ => &d.tiles,
    };
    tiles.iter().map(|k| tile_rect(*k, d.ts)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

fn overlaps(a: (DVec2, DVec2), b: (DVec2, DVec2)) -> bool {
    a.0.x <= b.1.x && b.0.x <= a.1.x && a.0.y <= b.1.y && b.0.y <= a.1.y
}

/// Labels kept apart: the boxes taken so far.
struct Taken(Vec<[f64; 4]>, bool);

impl Taken {
    fn take(&mut self, b: [f64; 4]) -> bool {
        if self.1 && self.0.iter().any(|o| b[0] < o[2] && o[0] < b[2] && b[1] < o[3] && o[1] < b[3]) {
            return false;
        }
        self.0.push(b);
        true
    }
}

/// The plan of `d` in style `st`, showing `area`.
pub fn compose(d: &PlanData, st: &PlanStyle, area: &Area) -> Scene {
    let (lo, hi) = area_bounds(d, area).unwrap_or((DVec2::ZERO, DVec2::splat(d.ts.max(1.0))));
    let size = hi - lo;
    let margin = st.margin.max(0.0) as f64;
    let title_on = st.on(Layer::Title);
    let title_size = st.get(Layer::Title).size as f64 * PT;
    let header = if title_on { title_size * 1.9 } else { 0.0 };
    let footer = if title_on { 4.0 } else { 0.0 };
    // the page, the frame on it and the scale
    let (w, h, k, frame) = match st.page.size() {
        Some((pw, ph)) => {
            let landscape = match st.orientation {
                Orientation::Auto => size.x > size.y,
                Orientation::Landscape => true,
                Orientation::Portrait => false,
            };
            let (pw, ph) = if landscape { (ph, pw) } else { (pw, ph) };
            let frame = [margin, margin + header, (pw - 2.0 * margin).max(10.0), (ph - 2.0 * margin - header - footer).max(10.0)];
            let k = if st.scale == 0 { (frame[2] / size.x).min(frame[3] / size.y) } else { 1000.0 / st.scale as f64 };
            (pw, ph, k, frame)
        }
        None => {
            let k = if st.scale == 0 { 0.2 } else { 1000.0 / st.scale as f64 };
            let frame = [margin, margin + header, size.x * k, size.y * k];
            (frame[2] + 2.0 * margin, frame[3] + 2.0 * margin + header + footer, k, frame)
        }
    };
    let centre = (lo + hi) * 0.5;
    let half = DVec2::new(frame[2], frame[3]) / k * 0.5;
    let view = (centre - half, centre + half);
    let mut sc = Scene { w, h, title: if st.title.trim().is_empty() { d.name.clone() } else { st.title.trim().to_string() }, font: st.font.family().into(), paper: None, clip: vec![frame], layers: Vec::new(), scale: 1000.0 / k, k, view, frame };
    // (what lies outside the frame is not drawn: a little slack for wide lines)
    let pad = DVec2::splat(10.0 / k + 20.0);
    let seen = (view.0 - pad, view.1 + pad);
    // the tiles shown, and what the map is cut to
    let shown: Vec<TileKey> = match area {
        Area::Tiles(t) if !t.is_empty() => t.clone(),
        _ => d.tiles.clone(),
    };
    if let Area::Tiles(t) = area
        && !t.is_empty()
    {
        let f = |p: DVec2| sc.to_page(p);
        sc.clip = t.iter().map(|k| tile_rect(*k, d.ts)).map(|(a, b)| (f(DVec2::new(a.x, b.y)), f(DVec2::new(b.x, a.y)))).map(|(a, b)| [a.x, a.y, b.x - a.x, b.y - a.y]).collect();
    }
    let to_page = |p: DVec2| DVec2::new(frame[0] + (p.x - view.0.x) * k, frame[1] + (view.1.y - p.y) * k);
    // (points closer than a twentieth of a millimetre on paper are one)
    let tol = 0.05 / k;
    let page_line = |pts: &[DVec2]| -> Vec<DVec2> { geom::simplify_line(pts, tol).into_iter().map(to_page).collect() };
    let in_view = |pts: &[DVec2]| overlaps(geom::bounds(pts), seen);
    // the background
    match st.background {
        Background::None => {}
        Background::Solid | Background::TileFill => sc.paper = Some(st.paper),
    }
    if st.background == Background::TileFill {
        let tiles: Vec<TileKey> = match st.cover {
            Cover::Physical => shown.clone(),
            Cover::All => {
                let (a, b) = shown.iter().fold(((i32::MAX, i32::MAX), (i32::MIN, i32::MIN)), |(a, b), k| ((a.0.min(k.0), a.1.min(k.1)), (b.0.max(k.0), b.1.max(k.1))));
                (a.1..=b.1).flat_map(|y| (a.0..=b.0).map(move |x| (x, y))).collect()
            }
        };
        let items = tiles
            .iter()
            .map(|k| tile_rect(*k, d.ts))
            .filter(|r| overlaps(*r, seen))
            .map(|(a, b)| Item::Path { rings: vec![[a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)].map(to_page).to_vec()], closed: true, paint: None })
            .collect();
        sc.layers.push(SLayer { id: "tiles", label: tr("Tiles", "Тайлы").into(), clipped: true, paint: Paint::both(st.tile_fill, st.tile_edge, 0.1), under: None, items });
    }
    // the ground: each kind in its layer, the shapes kept together by tile (a group per tile
    // would be thousands; one path for the whole map is hard to edit)
    let mut by_class: HashMap<Class, Vec<(TileKey, Vec<DVec2>)>> = HashMap::new();
    for (c, r) in &d.areas {
        if r.len() < 3 || !in_view(r) {
            continue;
        }
        let p = page_line(r);
        if p.len() >= 3 {
            by_class.entry(*c).or_default().push((crate::doc::tile_of(r[0]), p));
        }
    }
    let grouped = |mut v: Vec<(TileKey, Vec<DVec2>)>| -> Vec<Item> {
        v.sort_by_key(|(t, _)| *t);
        let mut out: Vec<Item> = Vec::new();
        let mut last: Option<TileKey> = None;
        for (t, r) in v {
            match (out.last_mut(), last == Some(t)) {
                (Some(Item::Path { rings, .. }), true) => rings.push(r),
                _ => out.push(Item::Path { rings: vec![r], closed: true, paint: None }),
            }
            last = Some(t);
        }
        out
    };
    for (layer, class) in [(Layer::Ground, Class::Ground), (Layer::Water, Class::Water), (Layer::Green, Class::Green), (Layer::Areas, Class::Area), (Layer::Footways, Class::Foot), (Layer::Roads, Class::Road)] {
        let ls = st.get(layer);
        if !ls.on {
            continue;
        }
        let items = grouped(by_class.remove(&class).unwrap_or_default());
        let casing = layer == Layer::Roads && st.casing && ls.width > 0.0 && ls.stroke.visible();
        let (paint, under) = if casing {
            (Paint::fill(ls.fill), Some(Paint::both(ls.stroke, ls.stroke, ls.width as f64 * 2.0)))
        } else {
            (Paint::both(ls.fill, ls.stroke, ls.width as f64), None)
        };
        sc.layers.push(SLayer { id: layer.id(), label: layer.name().into(), clipped: true, paint, under, items });
        if layer == Layer::Roads {
            push_rails(&mut sc, d, st, &page_line, &in_view);
        }
    }
    if !st.on(Layer::Roads) {
        push_rails(&mut sc, d, st, &page_line, &in_view);
    }
    let ls = st.get(Layer::Buildings);
    if ls.on {
        let v: Vec<(TileKey, Vec<DVec2>)> = d.buildings.iter().filter(|r| in_view(r)).map(|r| (crate::doc::tile_of(r[0]), page_line(r))).filter(|(_, r)| r.len() >= 3).collect();
        sc.layers.push(SLayer { id: Layer::Buildings.id(), label: Layer::Buildings.name().into(), clipped: true, paint: Paint::both(ls.fill, ls.stroke, ls.width as f64), under: None, items: grouped(v) });
    }
    let ls = st.get(Layer::Trees);
    if ls.on {
        let items = d.trees.iter().filter(|(p, _)| overlaps((*p, *p), seen)).map(|(p, r)| Item::Circle { c: to_page(*p), r: (r * k).max(ls.size as f64 * 0.5), paint: None }).collect();
        sc.layers.push(SLayer { id: Layer::Trees.id(), label: Layer::Trees.name().into(), clipped: true, paint: Paint::both(ls.fill, ls.stroke, ls.width as f64), under: None, items });
    }
    let ls = st.get(Layer::Wires);
    if ls.on {
        let items = d.wires.iter().filter(|p| p.len() >= 2 && in_view(p)).map(|p| Item::Path { rings: vec![page_line(p)], closed: false, paint: None }).collect();
        sc.layers.push(SLayer { id: Layer::Wires.id(), label: Layer::Wires.name().into(), clipped: true, paint: Paint { dash: vec![1.2, 0.6], ..Paint::line(ls.stroke, ls.width as f64) }, under: None, items });
    }
    // the lines' ways, each in its colour
    let ls = st.get(Layer::Lines);
    let mut key: Vec<(String, Rgba)> = Vec::new();
    if ls.on {
        let mut items = Vec::new();
        for (i, (name, ways)) in d.lines.iter().enumerate() {
            let c = st.line_colour(i);
            let rings: Vec<Vec<DVec2>> = ways.iter().filter(|w| w.len() >= 2 && in_view(w)).map(|w| page_line(w)).collect();
            if !rings.is_empty() {
                key.push((name.clone(), c));
                items.push(Item::Path { rings, closed: false, paint: Some(Paint::line(c, ls.width as f64)) });
            }
        }
        sc.layers.push(SLayer { id: Layer::Lines.id(), label: Layer::Lines.name().into(), clipped: true, paint: Paint::line(Rgba::rgb(0), ls.width as f64), under: None, items });
    }
    let ls = st.get(Layer::Grid);
    if ls.on {
        let mut rings = Vec::new();
        for k in &d.tiles {
            let (a, b) = tile_rect(*k, d.ts);
            if overlaps((a, b), seen) {
                rings.push([DVec2::new(a.x, b.y), a, DVec2::new(b.x, a.y)].map(to_page).to_vec());
                rings.push([DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)].map(to_page).to_vec());
            }
        }
        sc.layers.push(SLayer { id: Layer::Grid.id(), label: Layer::Grid.name().into(), clipped: true, paint: Paint::line(ls.stroke, ls.width as f64), under: None, items: vec![Item::Path { rings, closed: false, paint: None }] });
    }
    // the stops, their names (once for the stops of both sides), the streets' names
    let halo = st.halo();
    let mut taken = Taken(Vec::new(), st.declutter);
    let stop_ls = st.get(Layer::Stops);
    let stops: Vec<&(String, DVec2)> = d.stops.iter().filter(|(_, p)| overlaps((*p, *p), seen)).collect();
    let r = stop_ls.size as f64 * 0.5;
    if stop_ls.on {
        let items: Vec<Item> = stops.iter().map(|(_, p)| Item::Circle { c: to_page(*p), r, paint: None }).collect();
        for it in &items {
            if let Item::Circle { c, .. } = it {
                taken.0.push([c.x - r, c.y - r, c.x + r, c.y + r]);
            }
        }
        sc.layers.push(SLayer { id: Layer::Stops.id(), label: Layer::Stops.name().into(), clipped: true, paint: Paint::both(stop_ls.fill, stop_ls.stroke, stop_ls.width as f64), under: None, items });
    }
    let ls = st.get(Layer::StopNames);
    if ls.on {
        let mut groups: Vec<(String, Vec<DVec2>)> = Vec::new();
        for (name, p) in &stops {
            match groups.iter_mut().find(|g| g.0 == *name && g.1.iter().any(|q| (*q - *p).length() < 80.0)) {
                Some(g) => g.1.push(*p),
                None => groups.push((name.clone(), vec![*p])),
            }
        }
        let size = ls.size as f64 * PT;
        let mut items = Vec::new();
        for (name, ps) in groups {
            let c = to_page(ps.iter().copied().sum::<DVec2>() / ps.len() as f64);
            let tw = text_width(&name, size, st.bold_names);
            let top = ps.iter().map(|p| to_page(*p).y).fold(f64::MAX, f64::min) - r.max(0.3);
            // (above the stops, else below, else to the right)
            let tries = [(DVec2::new(c.x, top - size * 0.35), Anchor::Middle), (DVec2::new(c.x, top + 2.0 * r + size * 1.1), Anchor::Middle), (DVec2::new(c.x + r + size * 0.4, c.y + size * 0.35), Anchor::Start)];
            for (at, anchor) in tries {
                let x0 = match anchor {
                    Anchor::Middle => at.x - tw * 0.5,
                    _ => at.x,
                };
                if taken.take([x0, at.y - size * 0.8, x0 + tw, at.y + size * 0.2]) {
                    items.push(Item::Text { at, size, text: name.clone(), anchor, angle: 0.0, bold: st.bold_names, fill: ls.fill, halo: Some((halo, size * 0.22)) });
                    break;
                }
            }
        }
        sc.layers.push(SLayer { id: Layer::StopNames.id(), label: Layer::StopNames.name().into(), clipped: true, paint: Paint::default(), under: None, items });
    }
    let ls = st.get(Layer::StreetNames);
    if ls.on {
        let size = ls.size as f64 * PT;
        let mut items = Vec::new();
        for (name, p, dir) in d.streets.iter().filter(|(_, p, _)| overlaps((*p, *p), seen)) {
            let at = to_page(*p);
            // (along the street, never upside down)
            let mut a = -dir.to_degrees();
            while a > 90.0 {
                a -= 180.0;
            }
            while a <= -90.0 {
                a += 180.0;
            }
            let tw = text_width(name, size, false);
            let (c, s) = (a.to_radians().cos().abs(), a.to_radians().sin().abs());
            let (bw, bh) = (tw * c + size * s, tw * s + size * c);
            if taken.take([at.x - bw * 0.5, at.y - bh * 0.5, at.x + bw * 0.5, at.y + bh * 0.5]) {
                items.push(Item::Text { at: DVec2::new(at.x, at.y), size, text: name.clone(), anchor: Anchor::Middle, angle: a, bold: false, fill: ls.fill, halo: Some((halo, size * 0.2)) });
            }
        }
        sc.layers.push(SLayer { id: Layer::StreetNames.id(), label: Layer::StreetNames.name().into(), clipped: true, paint: Paint::default(), under: None, items });
    }
    furniture(&mut sc, st, &key, title_size, header);
    sc
}

fn push_rails(sc: &mut Scene, d: &PlanData, st: &PlanStyle, page_line: &dyn Fn(&[DVec2]) -> Vec<DVec2>, in_view: &dyn Fn(&[DVec2]) -> bool) {
    let ls = st.get(Layer::Rails);
    if !ls.on || sc.layers.iter().any(|l| l.id == Layer::Rails.id()) {
        return;
    }
    let items = d.rails.iter().filter(|p| p.len() >= 2 && in_view(p)).map(|p| Item::Path { rings: vec![page_line(p)], closed: false, paint: None }).collect();
    sc.layers.push(SLayer { id: Layer::Rails.id(), label: Layer::Rails.name().into(), clipped: true, paint: Paint::line(ls.stroke, ls.width as f64), under: None, items });
}

/// The legend, the scale bar, the north arrow and the title, around and on the frame.
fn furniture(sc: &mut Scene, st: &PlanStyle, key: &[(String, Rgba)], title_size: f64, header: f64) {
    let f = sc.frame;
    let pad = 2.5;
    let ls = st.get(Layer::Legend);
    if ls.on {
        let size = ls.size as f64 * PT;
        let row = size * 1.6;
        let mut entries: Vec<(String, Item)> = Vec::new();
        let swatch = |paint: Paint| Item::Path { rings: vec![vec![DVec2::ZERO, DVec2::new(size * 2.2, 0.0), DVec2::new(size * 2.2, size), DVec2::new(0.0, size)]], closed: true, paint: Some(paint) };
        for l in [Layer::Roads, Layer::Footways, Layer::Areas, Layer::Ground, Layer::Green, Layer::Water, Layer::Buildings, Layer::Trees, Layer::Rails, Layer::Wires, Layer::Stops] {
            let s = st.get(l);
            if !s.on || !sc.layers.iter().any(|x| x.id == l.id() && !x.items.is_empty()) {
                continue;
            }
            let item = match l {
                Layer::Rails | Layer::Wires => Item::Path { rings: vec![vec![DVec2::new(0.0, size * 0.5), DVec2::new(size * 2.2, size * 0.5)]], closed: false, paint: Some(Paint { dash: if l == Layer::Wires { vec![1.2, 0.6] } else { Vec::new() }, ..Paint::line(s.stroke, (s.width as f64).max(0.2)) }) },
                Layer::Trees | Layer::Stops => Item::Circle { c: DVec2::new(size * 1.1, size * 0.5), r: size * 0.4, paint: Some(Paint::both(s.fill, s.stroke, (s.width as f64).max(0.15))) },
                _ => swatch(Paint::both(s.fill, s.stroke, (s.width as f64).max(0.1))),
            };
            entries.push((l.name().into(), item));
        }
        for (name, c) in key {
            entries.push((format!("{} {name}", tr("Line", "Линия")), Item::Path { rings: vec![vec![DVec2::new(0.0, size * 0.5), DVec2::new(size * 2.2, size * 0.5)]], closed: false, paint: Some(Paint::line(*c, size * 0.45)) }));
        }
        if !entries.is_empty() {
            // (in columns of at most 14 rows, in the frame's lower left corner)
            let per = 14usize.min(((f[3] * 0.8 - 2.0 * pad) / row).floor().max(1.0) as usize);
            let cols = entries.len().div_ceil(per);
            let rows = entries.len().min(per);
            let col_w = entries.iter().map(|(n, _)| text_width(n, size, false)).fold(0.0, f64::max) + size * 3.2 + pad;
            let (bw, bh) = (cols as f64 * col_w + pad, rows as f64 * row + 2.0 * pad);
            let (x0, y0) = (f[0] + pad, f[1] + f[3] - pad - bh);
            let mut items = vec![Item::Path { rings: vec![vec![DVec2::new(x0, y0), DVec2::new(x0 + bw, y0), DVec2::new(x0 + bw, y0 + bh), DVec2::new(x0, y0 + bh)]], closed: true, paint: Some(Paint::both(ls.fill.with_alpha(ls.fill.0[3].min(235)), ls.stroke, ls.width as f64)) }];
            for (i, (name, sym)) in entries.into_iter().enumerate() {
                let o = DVec2::new(x0 + pad + (i / per) as f64 * col_w, y0 + pad + (i % per) as f64 * row + (row - size) * 0.5);
                items.push(shifted(sym, o));
                items.push(Item::Text { at: DVec2::new(o.x + size * 3.0, o.y + size * 0.85), size, text: name, anchor: Anchor::Start, angle: 0.0, bold: false, fill: ls.stroke, halo: None });
            }
            sc.layers.push(SLayer { id: Layer::Legend.id(), label: Layer::Legend.name().into(), clipped: false, paint: Paint::default(), under: None, items });
        }
    }
    let ls = st.get(Layer::Scale);
    if ls.on {
        let size = ls.size as f64 * PT;
        let metres = geom::round_length(f[2] * 0.25 / sc.k);
        let len = metres * sc.k;
        let (x1, y) = (f[0] + f[2] - pad - size, f[1] + f[3] - pad - size * 0.6);
        let x0 = x1 - len;
        let hgt = (size * 0.45).max(0.8);
        let mut items = vec![Item::Path { rings: vec![vec![DVec2::new(x0 - size * 0.6, y - hgt - size * 1.7), DVec2::new(x1 + size * 0.6 + size, y - hgt - size * 1.7), DVec2::new(x1 + size * 0.6 + size, y + size * 0.6), DVec2::new(x0 - size * 0.6, y + size * 0.6)]], closed: true, paint: Some(Paint::fill(st.halo().with_alpha(220))) }];
        // (four pieces, dark and light in turn)
        for i in 0..4 {
            let (a, b) = (x0 + len * i as f64 / 4.0, x0 + len * (i + 1) as f64 / 4.0);
            let fill = if i % 2 == 0 { ls.fill } else { st.halo() };
            items.push(Item::Path { rings: vec![vec![DVec2::new(a, y - hgt), DVec2::new(b, y - hgt), DVec2::new(b, y), DVec2::new(a, y)]], closed: true, paint: Some(Paint::both(fill, ls.stroke, ls.width as f64 * 0.5)) });
        }
        let label = if metres >= 1000.0 { format!("{} km", metres / 1000.0) } else { format!("{metres} m") };
        items.push(Item::Text { at: DVec2::new(x0, y - hgt - size * 0.4), size, text: "0".into(), anchor: Anchor::Middle, angle: 0.0, bold: false, fill: ls.fill, halo: None });
        items.push(Item::Text { at: DVec2::new(x1, y - hgt - size * 0.4), size, text: label, anchor: Anchor::Middle, angle: 0.0, bold: false, fill: ls.fill, halo: None });
        items.push(Item::Text { at: DVec2::new(x0 + len * 0.5, y - hgt - size * 0.4), size: size * 0.85, text: format!("1:{}", nice_scale(sc.scale)), anchor: Anchor::Middle, angle: 0.0, bold: false, fill: ls.fill, halo: None });
        sc.layers.push(SLayer { id: Layer::Scale.id(), label: Layer::Scale.name().into(), clipped: false, paint: Paint::default(), under: None, items });
    }
    let ls = st.get(Layer::North);
    if ls.on {
        let size = ls.size as f64 * PT;
        let (cx, top) = (f[0] + f[2] - pad - size, f[1] + pad + size * 1.2);
        let a = size * 1.6;
        let items = vec![
            Item::Circle { c: DVec2::new(cx, top + a * 0.55), r: a * 0.62, paint: Some(Paint::both(st.halo().with_alpha(220), ls.stroke, ls.width as f64)) },
            Item::Path { rings: vec![vec![DVec2::new(cx, top), DVec2::new(cx + a * 0.32, top + a), DVec2::new(cx, top + a * 0.78)]], closed: true, paint: Some(Paint::fill(ls.fill)) },
            Item::Path { rings: vec![vec![DVec2::new(cx, top), DVec2::new(cx, top + a * 0.78), DVec2::new(cx - a * 0.32, top + a)]], closed: true, paint: Some(Paint::both(st.halo(), ls.fill, ls.width as f64)) },
            Item::Text { at: DVec2::new(cx, top - size * 0.25), size, text: tr("N", "С").into(), anchor: Anchor::Middle, angle: 0.0, bold: true, fill: ls.fill, halo: Some((st.halo(), size * 0.2)) },
        ];
        sc.layers.push(SLayer { id: Layer::North.id(), label: Layer::North.name().into(), clipped: false, paint: Paint::default(), under: None, items });
    }
    let ls = st.get(Layer::Title);
    if ls.on {
        let items = vec![
            Item::Text { at: DVec2::new(f[0], f[1] - header * 0.32), size: title_size, text: sc.title.clone(), anchor: Anchor::Start, angle: 0.0, bold: true, fill: ls.fill, halo: None },
            Item::Text { at: DVec2::new(f[0] + f[2], f[1] - header * 0.32), size: title_size * 0.45, text: format!("1:{}", nice_scale(sc.scale)), anchor: Anchor::End, angle: 0.0, bold: false, fill: ls.fill, halo: None },
            Item::Text { at: DVec2::new(f[0], f[1] + f[3] + 3.0), size: 2.2, text: tr("Made with openMapper", "Сделано в openMapper").into(), anchor: Anchor::Start, angle: 0.0, bold: false, fill: ls.fill.with_alpha(140), halo: None },
        ];
        sc.layers.push(SLayer { id: Layer::Title.id(), label: Layer::Title.name().into(), clipped: false, paint: Paint::default(), under: None, items });
    }
}

/// A scale as it is written: a fitted one rounded to three figures.
pub fn nice_scale(s: f64) -> u64 {
    let s = s.round().max(1.0);
    let p = 10f64.powi((s.log10().floor() as i32 - 2).max(0));
    ((s / p).round() * p) as u64
}

fn shifted(it: Item, o: DVec2) -> Item {
    match it {
        Item::Path { rings, closed, paint } => Item::Path { rings: rings.into_iter().map(|r| r.into_iter().map(|p| p + o).collect()).collect(), closed, paint },
        Item::Circle { c, r, paint } => Item::Circle { c: c + o, r, paint },
        Item::Text { at, size, text, anchor, angle, bold, fill, halo } => Item::Text { at: at + o, size, text, anchor, angle, bold, fill, halo },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::plan::style::{self, Paper};

    /// Two tiles, a road strip along the first, a house, two stops of one name, a line.
    pub fn sample() -> PlanData {
        let ts = crate::doc::tile_size();
        let ring = |a: DVec2, b: DVec2| vec![a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)];
        PlanData {
            name: "Town & Country".into(),
            ts,
            tiles: vec![(0, 0), (1, 0)],
            areas: vec![(Class::Road, ring(DVec2::new(10.0, 100.0), DVec2::new(290.0, 110.0))), (Class::Water, ring(DVec2::new(ts + 10.0, 10.0), DVec2::new(ts + 60.0, 60.0)))],
            buildings: vec![ring(DVec2::new(50.0, 130.0), DVec2::new(70.0, 150.0))],
            stops: vec![("Rathaus <Mitte>".into(), DVec2::new(100.0, 98.0)), ("Rathaus <Mitte>".into(), DVec2::new(104.0, 112.0))],
            lines: vec![("5".into(), vec![vec![DVec2::new(10.0, 105.0), DVec2::new(290.0, 105.0)]])],
            streets: vec![("Hauptstraße".into(), DVec2::new(200.0, 120.0), 0.0)],
            ..Default::default()
        }
    }

    fn layer<'a>(sc: &'a Scene, id: &str) -> Option<&'a SLayer> {
        sc.layers.iter().find(|l| l.id == id)
    }

    #[test]
    fn a_fitted_page_is_the_area_at_its_scale_and_north_is_up() {
        let d = sample();
        let mut st = style::detailed();
        st.scale = 1000;
        let sc = compose(&d, &st, &Area::Whole);
        // (1:1000: a metre is a millimetre)
        assert!((sc.k - 1.0).abs() < 1e-9);
        assert!((sc.frame[2] - 2.0 * d.ts).abs() < 1e-6 && (sc.frame[3] - d.ts).abs() < 1e-6);
        // a point further north is higher on the page, one further east further right
        let (a, b) = (sc.to_page(DVec2::new(0.0, 0.0)), sc.to_page(DVec2::new(10.0, 10.0)));
        assert!(b.x > a.x && b.y < a.y);
        assert!((sc.to_world(sc.to_page(DVec2::new(33.0, 44.0))) - DVec2::new(33.0, 44.0)).length() < 1e-9);
    }

    #[test]
    fn a_paper_size_fits_the_area_and_keeps_its_margins() {
        let d = sample();
        let mut st = style::detailed();
        st.page = Paper::A4;
        let sc = compose(&d, &st, &Area::Whole);
        // (two tiles side by side: landscape)
        assert_eq!((sc.w, sc.h), (297.0, 210.0));
        let (lo, hi) = (sc.to_page(DVec2::ZERO), sc.to_page(DVec2::new(2.0 * d.ts, d.ts)));
        assert!(lo.x >= sc.frame[0] - 1e-6 && hi.x <= sc.frame[0] + sc.frame[2] + 1e-6);
        assert!(hi.y >= sc.frame[1] - 1e-6 && lo.y <= sc.frame[1] + sc.frame[3] + 1e-6);
    }

    #[test]
    fn layers_turned_off_are_left_out_and_the_tile_fill_is_a_choice() {
        let d = sample();
        let mut st = style::detailed();
        assert!(layer(&compose(&d, &st, &Area::Whole), "tiles").is_some());
        st.background = Background::Solid;
        let sc = compose(&d, &st, &Area::Whole);
        assert!(layer(&sc, "tiles").is_none() && sc.paper.is_some());
        st.background = Background::None;
        st.get_mut(Layer::Buildings).on = false;
        let sc = compose(&d, &st, &Area::Whole);
        assert!(sc.paper.is_none() && layer(&sc, "buildings").is_none() && layer(&sc, "roads").is_some());
        // (covering all of the rectangle: a gap between tiles is filled too)
        let mut d3 = sample();
        d3.tiles = vec![(0, 0), (2, 1)];
        let mut st = style::detailed();
        st.cover = Cover::All;
        let n = |sc: &Scene| layer(sc, "tiles").unwrap().items.len();
        assert_eq!(n(&compose(&d3, &st, &Area::Whole)), 6);
        st.cover = Cover::Physical;
        assert_eq!(n(&compose(&d3, &st, &Area::Whole)), 2);
    }

    #[test]
    fn a_pair_of_stops_is_named_once_and_a_rectangle_leaves_the_rest_out() {
        let d = sample();
        let st = style::detailed();
        let sc = compose(&d, &st, &Area::Whole);
        assert_eq!(layer(&sc, "stops").unwrap().items.len(), 2);
        assert_eq!(layer(&sc, "stop-names").unwrap().items.len(), 1);
        // a rectangle over the water's tile only: the stops on the other are not drawn
        let sc = compose(&d, &st, &Area::Rect(DVec2::new(d.ts, 0.0), DVec2::new(2.0 * d.ts, d.ts)));
        assert!(layer(&sc, "stops").unwrap().items.is_empty());
        assert_eq!(layer(&sc, "water").unwrap().items.len(), 1);
        // only one tile picked: what is drawn is cut to it
        let sc = compose(&d, &st, &Area::Tiles(vec![(1, 0)]));
        assert_eq!(sc.clip.len(), 1);
    }

    #[test]
    fn labels_that_would_cover_each_other_are_left_out_unless_asked() {
        let mut d = sample();
        d.stops = (0..6).map(|i| (format!("Stop number {i}"), DVec2::new(100.0 + i as f64 * 2.0, 100.0))).collect();
        let mut st = style::detailed();
        let n = |st: &PlanStyle| layer(&compose(&d, st, &Area::Whole), "stop-names").unwrap().items.len();
        assert!(n(&st) < 6);
        st.declutter = false;
        assert_eq!(n(&st), 6);
    }

    #[test]
    fn scales_are_written_round() {
        assert_eq!(nice_scale(4987.3), 4990);
        assert_eq!(nice_scale(1000.0), 1000);
        assert_eq!(nice_scale(123456.0), 123000);
    }
}
