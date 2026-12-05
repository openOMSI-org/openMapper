//! Editing a spline's cross-section as one mesh: what is picked (corners, faces, lanes,
//! height profiles), what moves with it (the corners of other strips that touch it, the
//! lanes and height profiles standing on it), and the edits (move, turn, scale, mirror,
//! duplicate, delete, split, textures and their mapping).
//!
//! A `[profile]` is a strip of faces with one texture, so a corner where two strips meet is
//! a point in each: they are kept together ("joined") unless the user lets them go.

use std::collections::BTreeSet;

use super::{El, Height, Path, Pnt, Profile, Sli, Texture};

/// Points closer than this are one corner (a millimetre).
pub const JOIN: f64 = 1e-3;

/// A value as edits leave it: to a hundredth of a millimetre, so that sums of steps do not
/// write 0.30000000000000004 into the file.
pub fn tidy(v: f64) -> f64 {
    let r = (v * 1e5).round() / 1e5;
    if r == 0.0 { 0.0 } else { r }
}

/// Something picked in the views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    /// A profile's point (profile, point): a corner of the cross-section, an edge along the
    /// spline in 3D.
    Vert(usize, usize),
    /// A face: points `i` and `i + 1` of a profile.
    Face(usize, usize),
    /// A lane (`[path]`).
    Path(usize),
    /// A `[heightprofile]`.
    Height(usize),
}

pub type Selection = BTreeSet<Item>;

/// Something that has a place in the cross-section and moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Handle {
    Pt(usize, usize),
    Path(usize),
    /// A height profile's start (false) or end (true).
    HeightEnd(usize, bool),
}

pub fn pos(s: &Sli, h: Handle) -> Option<(f64, f64)> {
    match h {
        Handle::Pt(p, i) => s.profiles.get(p)?.pts.get(i).map(|q| (q.x, q.h)),
        Handle::Path(k) => s.paths.get(k).map(|q| (q.x, q.h)),
        Handle::HeightEnd(k, end) => s.heights.get(k).map(|q| if end { (q.x1, q.h1) } else { (q.x0, q.h0) }),
    }
}

pub fn set_pos(s: &mut Sli, h: Handle, x: f64, z: f64) {
    let (x, z) = (tidy(x), tidy(z));
    match h {
        Handle::Pt(p, i) => {
            if let Some(q) = s.profiles.get_mut(p).and_then(|p| p.v.pts.get_mut(i)) {
                q.x = x;
                q.h = z;
            }
        }
        Handle::Path(k) => {
            if let Some(q) = s.paths.get_mut(k) {
                q.x = x;
                q.h = z;
            }
        }
        Handle::HeightEnd(k, end) => {
            if let Some(q) = s.heights.get_mut(k) {
                if end {
                    q.x1 = x;
                    q.h1 = z;
                } else {
                    q.x0 = x;
                    q.h0 = z;
                }
            }
        }
    }
}

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < JOIN && (a.1 - b.1).abs() < JOIN
}

/// Every point of every profile.
pub fn all_points(s: &Sli) -> impl Iterator<Item = (usize, usize, &Pnt)> {
    s.profiles.iter().enumerate().flat_map(|(p, pr)| pr.pts.iter().enumerate().map(move |(i, q)| (p, i, q)))
}

/// The points at the same place as profile `p`'s point `i` (itself included).
pub fn joined(s: &Sli, p: usize, i: usize) -> Vec<(usize, usize)> {
    let Some(at) = pos(s, Handle::Pt(p, i)) else { return Vec::new() };
    all_points(s).filter(|(_, _, q)| near((q.x, q.h), at)).map(|(p, i, _)| (p, i)).collect()
}

/// The faces in the selection, faces picked and faces both of whose corners are picked.
pub fn faces(s: &Sli, sel: &Selection) -> BTreeSet<(usize, usize)> {
    let mut f = BTreeSet::new();
    for it in sel {
        match *it {
            Item::Face(p, i) if s.profiles.get(p).is_some_and(|pr| i + 1 < pr.pts.len()) => {
                f.insert((p, i));
            }
            Item::Vert(p, i) if sel.contains(&Item::Vert(p, i + 1)) && s.profiles.get(p).is_some_and(|pr| i + 1 < pr.pts.len()) => {
                f.insert((p, i));
            }
            _ => {}
        }
    }
    f
}

/// What moves when the selection moves. With `join`, the points of other strips at the
/// moved corners go too, and so do the height profiles whose ends sit there and the lanes
/// standing on a moved face (a raised lane keeps its traffic on it).
pub fn handles(s: &Sli, sel: &Selection, join: bool) -> Vec<Handle> {
    let mut out: BTreeSet<Handle> = BTreeSet::new();
    for it in sel {
        match *it {
            Item::Vert(p, i) => {
                out.insert(Handle::Pt(p, i));
            }
            Item::Face(p, i) => {
                out.insert(Handle::Pt(p, i));
                out.insert(Handle::Pt(p, i + 1));
            }
            Item::Path(k) => {
                out.insert(Handle::Path(k));
            }
            Item::Height(k) => {
                out.insert(Handle::HeightEnd(k, false));
                out.insert(Handle::HeightEnd(k, true));
            }
        }
    }
    out.retain(|h| pos(s, *h).is_some());
    if join {
        let corners: Vec<(f64, f64)> = out.iter().filter(|h| matches!(h, Handle::Pt(..))).filter_map(|h| pos(s, *h)).collect();
        for (p, i, q) in all_points(s) {
            if corners.iter().any(|c| near(*c, (q.x, q.h))) {
                out.insert(Handle::Pt(p, i));
            }
        }
        for (k, hp) in s.heights.iter().enumerate() {
            for end in [false, true] {
                let at = if end { (hp.x1, hp.h1) } else { (hp.x0, hp.h0) };
                if corners.iter().any(|c| near(*c, at)) {
                    out.insert(Handle::HeightEnd(k, end));
                }
            }
        }
        // (a lane on a moved face: inside it across, on its surface within 5 cm)
        for (p, i) in faces(s, sel) {
            let (a, b) = (s.profiles[p].pts[i], s.profiles[p].pts[i + 1]);
            let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
            if hi - lo < 0.05 {
                continue;
            }
            for (k, l) in s.paths.iter().enumerate() {
                if l.x > lo + JOIN && l.x < hi - JOIN {
                    let t = (l.x - a.x) / (b.x - a.x);
                    if (a.h + (b.h - a.h) * t - l.h).abs() < 0.05 {
                        out.insert(Handle::Path(k));
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The middle of what moves (the box round it), where it turns and scales about.
pub fn centre(s: &Sli, hs: &[Handle]) -> Option<(f64, f64)> {
    let ps: Vec<(f64, f64)> = hs.iter().filter_map(|h| pos(s, *h)).collect();
    if ps.is_empty() {
        return None;
    }
    let (x0, x1) = ps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.0), a.1.max(p.0)));
    let (h0, h1) = ps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    Some(((x0 + x1) * 0.5, (h0 + h1) * 0.5))
}

/// Move every handle through `f`.
pub fn transform(s: &mut Sli, hs: &[Handle], f: impl Fn(f64, f64) -> (f64, f64)) {
    for h in hs {
        if let Some((x, z)) = pos(s, *h) {
            let (x, z) = f(x, z);
            set_pos(s, *h, x, z);
        }
    }
}

pub fn move_by(s: &mut Sli, hs: &[Handle], dx: f64, dh: f64) {
    transform(s, hs, |x, z| (x + dx, z + dh));
}

/// Turn about `pivot` by `angle` radians, anticlockwise as seen with the right to the right.
pub fn rotate(s: &mut Sli, hs: &[Handle], pivot: (f64, f64), angle: f64) {
    let (sn, cs) = angle.sin_cos();
    transform(s, hs, |x, z| {
        let (dx, dz) = (x - pivot.0, z - pivot.1);
        (pivot.0 + dx * cs - dz * sn, pivot.1 + dx * sn + dz * cs)
    });
}

pub fn scale(s: &mut Sli, hs: &[Handle], pivot: (f64, f64), sx: f64, sh: f64) {
    transform(s, hs, |x, z| (pivot.0 + (x - pivot.0) * sx, pivot.1 + (z - pivot.1) * sh));
}

/// The profiles every point of which moves (they are turned round when mirrored, so that
/// their faces still face up).
fn whole_profiles(s: &Sli, hs: &[Handle]) -> Vec<usize> {
    (0..s.profiles.len()).filter(|p| !s.profiles[*p].pts.is_empty() && (0..s.profiles[*p].pts.len()).all(|i| hs.contains(&Handle::Pt(*p, i)))).collect()
}

/// Mirror across the vertical line at `x`. Whole strips are turned round so that their faces
/// face the same way as before (a road mirrored stays visible from above); with `lanes`
/// (mirrored across the spline's middle), lanes one way become lanes the other way.
pub fn mirror(s: &mut Sli, hs: &[Handle], x: f64, lanes: bool) {
    transform(s, hs, |px, z| (2.0 * x - px, z));
    for p in whole_profiles(s, hs) {
        s.profiles[p].pts.reverse();
    }
    for h in hs {
        match *h {
            Handle::Path(k) if lanes => {
                let d = &mut s.paths[k].dir;
                *d = match *d {
                    0 => 1,
                    1 => 0,
                    d => d,
                };
            }
            Handle::HeightEnd(k, false) => {
                // (a height profile runs left to right)
                let hp = &mut s.heights[k].v;
                if hp.x0 > hp.x1 {
                    *hp = Height { x0: hp.x1, x1: hp.x0, h0: hp.h1, h1: hp.h0 };
                }
            }
            _ => {}
        }
    }
}

/// Snap a value to a grid of `step` (none for 0).
pub fn snap(v: f64, step: f64) -> f64 {
    if step > 0.0 { tidy((v / step).round() * step) } else { v }
}

/// Runs of neighbouring faces of one profile: (profile, first point, last point).
pub fn runs(faces: &BTreeSet<(usize, usize)>) -> Vec<(usize, usize, usize)> {
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for &(p, i) in faces {
        match out.last_mut() {
            Some(r) if r.0 == p && r.2 == i => r.2 = i + 1,
            _ => out.push((p, i, i + 1)),
        }
    }
    out
}

/// Copy the selection: the selected faces as new strips (with their textures), lanes and
/// height profiles as new ones, moved by `dx` (or mirrored across the spline's middle with
/// `mirrored`). Lanes are added at the end, so that the numbers maps know them by stay.
/// Returns what was made, selected.
pub fn duplicate(s: &mut Sli, sel: &Selection, dx: f64, mirrored: bool) -> Selection {
    let mut new = Selection::new();
    let f = |x: f64| tidy(if mirrored { -x } else { x + dx });
    for (p, a, b) in runs(&faces(s, sel)) {
        let src = &s.profiles[p];
        let mut pts: Vec<Pnt> = src.pts[a..=b].iter().map(|q| Pnt { x: f(q.x), ..*q }).collect();
        if mirrored {
            pts.reverse();
        }
        let n = pts.len();
        s.profiles.push(El::new(Profile { tex: src.tex, pts }));
        let np = s.profiles.len() - 1;
        for i in 0..n - 1 {
            new.insert(Item::Face(np, i));
        }
    }
    for it in sel.clone() {
        match it {
            Item::Path(k) => {
                let mut l = s.paths[k].v.clone();
                l.x = f(l.x);
                if mirrored {
                    l.dir = match l.dir {
                        0 => 1,
                        1 => 0,
                        d => d,
                    };
                }
                s.paths.push(El::new(l));
                new.insert(Item::Path(s.paths.len() - 1));
            }
            Item::Height(k) => {
                let h = s.heights[k].v;
                let (x0, x1) = (f(h.x0), f(h.x1));
                let h = if x0 <= x1 { Height { x0, x1, ..h } } else { Height { x0: x1, x1: x0, h0: h.h1, h1: h.h0 } };
                s.heights.push(El::new(h));
                new.insert(Item::Height(s.heights.len() - 1));
            }
            _ => {}
        }
    }
    new
}

/// How far a copy goes so that it lies beside the original: the selection's width (at least
/// a metre).
pub fn width_of(s: &Sli, sel: &Selection) -> f64 {
    let hs = handles(s, sel, false);
    let xs: Vec<f64> = hs.iter().filter_map(|h| pos(s, *h)).map(|p| p.0).collect();
    let (a, b) = xs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(*x), a.1.max(*x)));
    if b > a + 0.05 { tidy(b - a) } else { 1.0 }
}

/// Take away what is selected: faces (a strip cut in two where a face in its middle goes),
/// corners (the faces either side become one; with `join`, every strip's point at that
/// corner), lanes and height profiles. A strip left with fewer than two points goes.
pub fn delete(s: &mut Sli, sel: &Selection, join: bool) {
    let mut cut: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut gone: BTreeSet<(usize, usize)> = BTreeSet::new();
    for it in sel {
        match *it {
            Item::Face(p, i) => {
                cut.insert((p, i));
            }
            Item::Vert(p, i) => {
                if join {
                    gone.extend(joined(s, p, i));
                } else {
                    gone.insert((p, i));
                }
            }
            _ => {}
        }
    }
    let old = std::mem::take(&mut s.profiles);
    for (p, mut pr) in old.into_iter().enumerate() {
        let n = pr.pts.len();
        if !(0..n).any(|i| cut.contains(&(p, i)) || gone.contains(&(p, i))) {
            s.profiles.push(pr);
            continue;
        }
        // the strip's points in pieces: a cut face ends one piece and starts the next
        let mut pieces: Vec<Vec<Pnt>> = vec![Vec::new()];
        for (i, q) in pr.pts.iter().enumerate() {
            if !gone.contains(&(p, i)) {
                pieces.last_mut().unwrap().push(*q);
            }
            if cut.contains(&(p, i)) {
                pieces.push(Vec::new());
            }
        }
        let pieces: Vec<Vec<Pnt>> = pieces.into_iter().filter(|q| q.len() >= 2).collect();
        let tex = pr.tex;
        for (k, pts) in pieces.into_iter().enumerate() {
            if k == 0 {
                // (the first piece keeps the strip's place in the file and its name)
                pr.v.pts = pts;
                s.profiles.push(pr.clone());
            } else {
                s.profiles.push(El::new(Profile { tex, pts }));
            }
        }
    }
    let paths: BTreeSet<usize> = sel.iter().filter_map(|i| if let Item::Path(k) = i { Some(*k) } else { None }).collect();
    let mut k = 0;
    s.paths.retain(|_| {
        k += 1;
        !paths.contains(&(k - 1))
    });
    let heights: BTreeSet<usize> = sel.iter().filter_map(|i| if let Item::Height(k) = i { Some(*k) } else { None }).collect();
    let mut k = 0;
    s.heights.retain(|_| {
        k += 1;
        !heights.contains(&(k - 1))
    });
}

/// The point at `t` (0..1) along a face, its texture place in between.
fn between(a: Pnt, b: Pnt, t: f64) -> Pnt {
    Pnt { x: tidy(a.x + (b.x - a.x) * t), h: tidy(a.h + (b.h - a.h) * t), u: tidy(a.u + (b.u - a.u) * t), v: tidy(a.v + (b.v - a.v) * t) }
}

/// Put a corner into face `(p, i)` at `t` along it. Returns the new corner.
pub fn split_at(s: &mut Sli, p: usize, i: usize, t: f64) -> Option<Item> {
    let pr = s.profiles.get_mut(p)?;
    if i + 1 >= pr.pts.len() {
        return None;
    }
    let q = between(pr.pts[i], pr.pts[i + 1], t.clamp(0.0, 1.0));
    pr.pts.insert(i + 1, q);
    Some(Item::Vert(p, i + 1))
}

/// Halve every selected face. Returns the new corners.
pub fn split(s: &mut Sli, sel: &Selection) -> Selection {
    let mut out = Selection::new();
    // (from the last, so that the numbers of the faces before stay)
    for (p, i) in faces(s, sel).into_iter().rev() {
        out = out.into_iter().map(|it| if let Item::Vert(q, j) = it { if q == p && j > i { Item::Vert(q, j + 1) } else { it } } else { it }).collect();
        if let Some(v) = split_at(s, p, i, 0.5) {
            out.insert(v);
        }
    }
    out
}

/// Add a face at a strip's end corner, going on the way the last face goes (`len` metres;
/// level and outwards from a strip of one point). Returns the new corner.
pub fn extend(s: &mut Sli, p: usize, i: usize, len: f64) -> Option<Item> {
    let pr = s.profiles.get_mut(p)?;
    let n = pr.pts.len();
    if n == 0 || (i != 0 && i != n - 1) {
        return None;
    }
    let at = pr.pts[i];
    let from = if n >= 2 { if i == 0 { pr.pts[1] } else { pr.pts[n - 2] } } else { Pnt { x: at.x - if at.x >= 0.0 { 1.0 } else { -1.0 }, ..at } };
    let (dx, dh) = (at.x - from.x, at.h - from.h);
    let l = (dx * dx + dh * dh).sqrt().max(1e-9);
    let du = if n >= 2 { (at.u - from.u) / l * len } else { 1.0 };
    let q = Pnt { x: tidy(at.x + dx / l * len), h: tidy(at.h + dh / l * len), u: tidy(at.u + du), v: at.v };
    if i == 0 {
        pr.pts.insert(0, q);
        Some(Item::Vert(p, 0))
    } else {
        pr.pts.push(q);
        Some(Item::Vert(p, n))
    }
}

/// A new strip of one face, `width` wide, beside everything there is (to the right).
pub fn new_face(s: &mut Sli, tex: usize, width: f64) -> Item {
    let right = all_points(s).map(|(_, _, q)| q.x).fold(f64::NEG_INFINITY, f64::max);
    let x0 = if right.is_finite() { right } else { -width * 0.5 };
    let h = all_points(s).filter(|(_, _, q)| (q.x - right).abs() < JOIN).map(|(_, _, q)| q.h).fold(f64::NEG_INFINITY, f64::max);
    let h = if h.is_finite() { h } else { 0.0 };
    let v = s.profiles.last().and_then(|p| p.pts.first()).map(|q| q.v).unwrap_or(0.2);
    s.profiles.push(El::new(Profile { tex, pts: vec![Pnt { x: tidy(x0), h, u: 0.0, v }, Pnt { x: tidy(x0 + width), h, u: 1.0, v }] }));
    Item::Face(s.profiles.len() - 1, 0)
}

/// Draw the selected faces with texture `tex`. A texture belongs to a whole strip, so a
/// strip whose faces get different ones is cut where they change (its points there stay
/// joined). Returns the same faces, numbered anew.
pub fn assign_texture(s: &mut Sli, sel: &Selection, tex: usize) -> Selection {
    let picked = faces(s, sel);
    let mut out = Selection::new();
    let old = std::mem::take(&mut s.profiles);
    for (p, pr) in old.into_iter().enumerate() {
        let n = pr.pts.len();
        if n < 2 || !(0..n - 1).any(|i| picked.contains(&(p, i))) {
            s.profiles.push(pr);
            continue;
        }
        // the strip's faces in runs of one texture
        let tex_of = |i: usize| if picked.contains(&(p, i)) { tex } else { pr.tex };
        let mut start = 0;
        let mut first = true;
        for i in 1..=n - 1 {
            if i == n - 1 || tex_of(i) != tex_of(start) {
                let t = tex_of(start);
                let pts = pr.pts[start..=i].to_vec();
                let mut el = if first { pr.clone() } else { El::new(Profile::default()) };
                el.v = Profile { tex: t, pts };
                s.profiles.push(el);
                let np = s.profiles.len() - 1;
                for f in 0..i - start {
                    if picked.contains(&(p, start + f)) {
                        out.insert(Item::Face(np, f));
                    }
                }
                first = false;
                start = i;
            }
        }
    }
    out
}

/// Add a texture at the end. Returns its number.
pub fn add_texture(s: &mut Sli, file: &str) -> usize {
    s.textures.push(El::new(Texture::new(file)));
    s.textures.len() - 1
}

/// Take texture `i` away: the strips drawn with it take the one before it (the next when
/// it is the first), later numbers move down.
pub fn remove_texture(s: &mut Sli, i: usize) {
    if i >= s.textures.len() {
        return;
    }
    s.textures.remove(i);
    let instead = i.saturating_sub(1);
    for p in &mut s.profiles {
        if p.tex == i {
            p.tex = instead;
        } else if p.tex > i {
            p.tex -= 1;
        }
    }
}

/// Swap textures `a` and `b` in the list, the strips keeping the pictures they had.
pub fn swap_textures(s: &mut Sli, a: usize, b: usize) {
    if a >= s.textures.len() || b >= s.textures.len() || a == b {
        return;
    }
    s.textures.swap(a, b);
    for p in &mut s.profiles {
        if p.tex == a {
            p.tex = b;
        } else if p.tex == b {
            p.tex = a;
        }
    }
}

/// How many faces texture `i` draws.
pub fn uses(s: &Sli, i: usize) -> usize {
    s.profiles.iter().filter(|p| p.tex == i).map(|p| p.pts.len().saturating_sub(1)).sum()
}

/// The length of each face of a run, from its first point.
fn run_lengths(pts: &[Pnt]) -> Vec<f64> {
    let mut acc = vec![0.0];
    for w in pts.windows(2) {
        let l = ((w[1].x - w[0].x).powi(2) + (w[1].h - w[0].h).powi(2)).sqrt();
        acc.push(acc.last().unwrap() + l);
    }
    acc
}

/// The texture's mapping of the selected faces: where u starts, how much of the texture
/// lies across them (u at the end less u at the start) and v per metre along. Taken from
/// the first run of them.
pub fn uv_of(s: &Sli, sel: &Selection) -> Option<(f64, f64, f64)> {
    let (p, a, b) = *runs(&faces(s, sel)).first()?;
    let pts = &s.profiles[p].pts;
    Some((pts[a].u, pts[b].u - pts[a].u, pts[a].v))
}

/// Apply `f` to the points of every run of selected faces (the points and the run's length
/// along the faces up to each).
fn each_run(s: &mut Sli, sel: &Selection, mut f: impl FnMut(&mut [Pnt], &[f64])) {
    for (p, a, b) in runs(&faces(s, sel)) {
        let pts = &mut s.profiles[p].v.pts[a..=b];
        let acc = run_lengths(pts);
        f(pts, &acc);
    }
}

/// Lay the texture evenly along the selected faces by their length, from `u0` over `width`
/// of the texture.
pub fn uv_assign(s: &mut Sli, sel: &Selection, u0: f64, width: f64) {
    each_run(s, sel, |pts, acc| {
        let total = acc.last().copied().unwrap_or(0.0).max(1e-9);
        for (q, l) in pts.iter_mut().zip(acc) {
            q.u = tidy(u0 + width * l / total);
        }
    });
}

/// The texture once across the selected faces.
pub fn uv_fit(s: &mut Sli, sel: &Selection) {
    uv_assign(s, sel, 0.0, 1.0);
}

/// Slide the texture across the faces by `du`.
pub fn uv_shift(s: &mut Sli, sel: &Selection, du: f64) {
    each_run(s, sel, |pts, _| pts.iter_mut().for_each(|q| q.u = tidy(q.u + du)));
}

/// The texture the other way round across the faces.
pub fn uv_mirror(s: &mut Sli, sel: &Selection) {
    each_run(s, sel, |pts, _| {
        let (a, b) = (pts[0].u, pts[pts.len() - 1].u);
        pts.iter_mut().for_each(|q| q.u = tidy(a + b - q.u));
    });
}

/// Stretch the texture across the faces so that `width` of it lies across them (from where
/// it starts).
pub fn uv_set_width(s: &mut Sli, sel: &Selection, width: f64) {
    each_run(s, sel, |pts, acc| {
        let u0 = pts[0].u;
        let old = pts[pts.len() - 1].u - u0;
        if old.abs() < 1e-9 {
            let total = acc.last().copied().unwrap_or(0.0).max(1e-9);
            for (q, l) in pts.iter_mut().zip(acc) {
                q.u = tidy(u0 + width * l / total);
            }
        } else {
            pts.iter_mut().for_each(|q| q.u = tidy(u0 + (q.u - u0) * width / old));
        }
    });
}

/// The texture's repeats per metre along the spline.
pub fn uv_set_v(s: &mut Sli, sel: &Selection, v: f64) {
    each_run(s, sel, |pts, _| pts.iter_mut().for_each(|q| q.v = tidy(v)));
}

/// Where vehicles and people stand, from the drawn faces: the top of the faces that are
/// not walls, as few `[heightprofile]`s as lie in a straight line.
pub fn heights_from_faces(s: &Sli) -> Vec<Height> {
    let segs: Vec<(Pnt, Pnt)> = s
        .profiles
        .iter()
        .flat_map(|p| p.pts.windows(2).map(|w| if w[0].x <= w[1].x { (w[0], w[1]) } else { (w[1], w[0]) }))
        .filter(|(a, b)| b.x - a.x > 0.01 && ((b.h - a.h) / (b.x - a.x)).abs() < 1.0)
        .collect();
    let mut xs: Vec<f64> = segs.iter().flat_map(|(a, b)| [a.x, b.x]).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < JOIN);
    let at = |a: &Pnt, b: &Pnt, x: f64| a.h + (b.h - a.h) * (x - a.x) / (b.x - a.x);
    let mut out: Vec<Height> = Vec::new();
    for w in xs.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        let mid = (x0 + x1) * 0.5;
        let top = segs.iter().filter(|(a, b)| a.x <= x0 + JOIN && b.x >= x1 - JOIN).max_by(|p, q| at(&p.0, &p.1, mid).total_cmp(&at(&q.0, &q.1, mid)));
        let Some((a, b)) = top else { continue };
        let h = Height { x0: tidy(x0), x1: tidy(x1), h0: tidy(at(a, b, x0)), h1: tidy(at(a, b, x1)) };
        if let Some(last) = out.last_mut() {
            let slope = |h: &Height| (h.h1 - h.h0) / (h.x1 - h.x0);
            if (last.x1 - h.x0).abs() < JOIN && (last.h1 - h.h0).abs() < JOIN && (slope(last) - slope(&h)).abs() < 1e-4 {
                last.x1 = h.x1;
                last.h1 = h.h1;
                continue;
            }
        }
        out.push(h);
    }
    out
}

/// The places across where corners stand, left to right (the ruler of widths).
pub fn ruler(s: &Sli) -> Vec<f64> {
    let mut xs: Vec<f64> = all_points(s).map(|(_, _, q)| q.x).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < JOIN);
    xs
}

/// Everything there is to see: (left, right, bottom, top).
pub fn bounds(s: &Sli) -> Option<(f64, f64, f64, f64)> {
    let mut ps: Vec<(f64, f64)> = all_points(s).map(|(_, _, q)| (q.x, q.h)).collect();
    ps.extend(s.paths.iter().flat_map(|l| [(l.x - l.width * 0.5, l.h), (l.x + l.width * 0.5, l.h)]));
    ps.extend(s.heights.iter().flat_map(|h| [(h.x0, h.h0), (h.x1, h.h1)]));
    if ps.is_empty() {
        return None;
    }
    Some(ps.iter().fold((f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.0), a.1.max(p.0), a.2.min(p.1), a.3.max(p.1))))
}

/// Everything there is to pick.
pub fn select_all(s: &Sli, faces_mode: bool) -> Selection {
    let mut sel = Selection::new();
    for (p, pr) in s.profiles.iter().enumerate() {
        for i in 0..pr.pts.len() {
            if faces_mode {
                if i + 1 < pr.pts.len() {
                    sel.insert(Item::Face(p, i));
                }
            } else {
                sel.insert(Item::Vert(p, i));
            }
        }
    }
    sel
}

/// The whole strips of what is selected.
pub fn select_strips(s: &Sli, sel: &Selection) -> Selection {
    let ps: BTreeSet<usize> = sel.iter().filter_map(|i| match *i {
        Item::Vert(p, _) | Item::Face(p, _) => Some(p),
        _ => None,
    }).collect();
    let mut out: Selection = sel.iter().filter(|i| matches!(i, Item::Path(_) | Item::Height(_))).copied().collect();
    for p in ps {
        for i in 0..s.profiles[p].pts.len().saturating_sub(1) {
            out.insert(Item::Face(p, i));
        }
    }
    out
}

/// What of the selection is still there (after an undo or a change of the file).
pub fn valid(s: &Sli, sel: &Selection) -> Selection {
    sel.iter()
        .filter(|it| match **it {
            Item::Vert(p, i) => s.profiles.get(p).is_some_and(|pr| i < pr.pts.len()),
            Item::Face(p, i) => s.profiles.get(p).is_some_and(|pr| i + 1 < pr.pts.len()),
            Item::Path(k) => k < s.paths.len(),
            Item::Height(k) => k < s.heights.len(),
        })
        .copied()
        .collect()
}

/// Bring another spline's faces, textures and lanes in beside this one's (to the right),
/// its textures shared where both use the same file. Returns what came in, selected.
pub fn merge(s: &mut Sli, other: &Sli) -> Selection {
    let dx = match (bounds(s), bounds(other)) {
        (Some(a), Some(b)) => tidy(a.1 - b.0),
        _ => 0.0,
    };
    let map: Vec<usize> = other
        .textures
        .iter()
        .map(|t| match s.textures.iter().position(|m| m.file.eq_ignore_ascii_case(&t.file)) {
            Some(i) => i,
            None => {
                s.textures.push(t.fresh());
                s.textures.len() - 1
            }
        })
        .collect();
    let mut sel = Selection::new();
    for p in &other.profiles {
        let pts: Vec<Pnt> = p.pts.iter().map(|q| Pnt { x: tidy(q.x + dx), ..*q }).collect();
        let n = pts.len();
        s.profiles.push(El::new(Profile { tex: map.get(p.tex).copied().unwrap_or(0), pts }));
        let np = s.profiles.len() - 1;
        for i in 0..n.saturating_sub(1) {
            sel.insert(Item::Face(np, i));
        }
    }
    for l in &other.paths {
        s.paths.push(El::new(Path { x: tidy(l.x + dx), ..l.v.clone() }));
        sel.insert(Item::Path(s.paths.len() - 1));
    }
    for h in &other.heights {
        s.heights.push(El::new(Height { x0: tidy(h.x0 + dx), x1: tidy(h.x1 + dx), ..h.v }));
    }
    sel
}

/// Make face `(p, i)` `w` wide: its right corner moves (with the points joined there), and
/// with `push` everything to the right of it too, so the road beyond keeps its shape.
pub fn set_width(s: &mut Sli, p: usize, i: usize, w: f64, push: bool) {
    let Some(pr) = s.profiles.get(p) else { return };
    if i + 1 >= pr.pts.len() {
        return;
    }
    let (a, b) = (pr.pts[i], pr.pts[i + 1]);
    let (left, right) = if a.x <= b.x { (a, b) } else { (b, a) };
    let dx = left.x + w.max(0.0) - right.x;
    if dx.abs() < 1e-9 {
        return;
    }
    let mut hs: Vec<Handle> = Vec::new();
    for (q, j, pt) in all_points(s) {
        let on_right = (pt.x - right.x).abs() < JOIN && (pt.h - right.h).abs() < JOIN;
        let beyond = push && pt.x > right.x - JOIN && !((pt.x - left.x).abs() < JOIN && (pt.h - left.h).abs() < JOIN);
        if on_right || beyond {
            hs.push(Handle::Pt(q, j));
        }
    }
    if push {
        for (k, l) in s.paths.iter().enumerate() {
            if l.x > right.x - JOIN {
                hs.push(Handle::Path(k));
            }
        }
        for (k, h) in s.heights.iter().enumerate() {
            for (end, x) in [(false, h.x0), (true, h.x1)] {
                if x > right.x - JOIN {
                    hs.push(Handle::HeightEnd(k, end));
                }
            }
        }
    }
    move_by(s, &hs, dx, 0.0);
}

/// The top of the faces at `x` across (where a lane put there stands).
pub fn surface_at(s: &Sli, x: f64) -> f64 {
    let mut top = f64::NEG_INFINITY;
    for p in &s.profiles {
        for w in p.pts.windows(2) {
            let (a, b) = if w[0].x <= w[1].x { (w[0], w[1]) } else { (w[1], w[0]) };
            if b.x - a.x > 0.01 && x >= a.x - JOIN && x <= b.x + JOIN {
                top = top.max(a.h + (b.h - a.h) * ((x - a.x) / (b.x - a.x)).clamp(0.0, 1.0));
            }
        }
    }
    if top.is_finite() { tidy(top) } else { 0.0 }
}
