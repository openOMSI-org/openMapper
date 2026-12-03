//! Three-way merge of two versions from the one they both came from. A tile is merged object by
//! object and spline by spline (by IDCode), a text file by its lines, any other file whole.
//! What only one side changed is taken from it; what both changed differently is a conflict,
//! decided by a choice per part. Every change the other side brings is a part too, so a part of
//! a proposal can be left out.

use std::collections::{BTreeMap, BTreeSet};

use glam::DVec2;
use omsi_map::{SplineAttachment, Tile};

use super::diff::{self, Element, What};
use super::{Files, Repo};
use crate::doc::TileKey;
use crate::i18n::tr;

/// Which side a part is taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Mine,
    Theirs,
}

/// One change the other side brings, or one both made differently.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub key: String,
    pub label: String,
    pub at: Option<DVec2>,
    pub conflict: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Merged {
    pub files: Files,
    pub parts: Vec<Part>,
    /// IDCodes of the other side's new objects and splines that the map had taken already, and
    /// the ones they got.
    pub renumbered: BTreeMap<i64, i64>,
}

struct Ctx<'a> {
    choice: &'a BTreeMap<String, Side>,
    parts: Vec<Part>,
}

impl Ctx<'_> {
    /// Which side a part goes to: a conflict stays mine, a change of theirs is taken, unless chosen.
    fn pick(&mut self, key: String, label: String, at: Option<DVec2>, conflict: bool) -> Side {
        let side = self.choice.get(&key).copied().unwrap_or(if conflict { Side::Mine } else { Side::Theirs });
        self.parts.push(Part { key, label, at, conflict });
        side
    }
}

/// What `choice` keeps of `mine` and `theirs`, both made from `base`. The new contents are
/// kept in the store.
pub fn merge(repo: &Repo, base: &Files, mine: &Files, theirs: &Files, choice: &BTreeMap<String, Side>) -> anyhow::Result<Merged> {
    let keys = diff::tile_keys(repo, &[base, mine, theirs]);
    let all: BTreeSet<String> = base.keys().chain(mine.keys()).chain(theirs.keys()).cloned().collect();
    let changed = |f: &Files, rel: &String| f.get(rel) != base.get(rel);
    let read = |f: &Files, rel: &str| -> anyhow::Result<Option<Tile>> { Ok(f.get(rel).map(|h| repo.get(h)).transpose()?.map(|b| diff::parse_tile(rel, &b))) };

    // the tiles either side changed, as each has them
    let mut tiles: BTreeMap<String, [Option<Tile>; 3]> = BTreeMap::new();
    for rel in all.iter().filter(|r| diff::is_tile(r) && (changed(mine, r) || changed(theirs, r))) {
        tiles.insert(rel.clone(), [read(base, rel)?, read(mine, rel)?, read(theirs, rel)?]);
    }

    // both sides took the same new IDCodes (each from the same next one): theirs are numbered on
    let next_of = |f: &Files| -> i64 { f.get("global.cfg").and_then(|h| repo.get(h).ok()).map(|b| omsi_map::GlobalCfg::parse(&omsi_cfg::CfgFile::from_bytes("global.cfg", &b)).next_id_code).unwrap_or(0) };
    let ids_of = |i: usize| -> BTreeMap<i64, Element> { tiles.values().filter_map(|v| v[i].as_ref()).flat_map(diff::elements).map(|((_, id), e)| (id, e)).collect() };
    let (in_base, in_mine, in_theirs) = (ids_of(0), ids_of(1), ids_of(2));
    let mut next = next_of(mine).max(next_of(theirs)).max(in_mine.keys().chain(in_theirs.keys()).max().map(|m| m + 1).unwrap_or(0));
    let mut renumbered = BTreeMap::new();
    for (id, e) in &in_theirs {
        if !in_base.contains_key(id) && in_mine.get(id).is_some_and(|m| m != e) {
            renumbered.insert(*id, next);
            next += 1;
        }
    }
    if !renumbered.is_empty() {
        for v in tiles.values_mut() {
            if let Some(t) = v[2].as_mut() {
                renumber(t, &renumbered);
            }
        }
    }

    let mut cx = Ctx { choice, parts: Vec::new() };
    let mut files = Files::new();
    for rel in &all {
        let (b, m, t) = (base.get(rel), mine.get(rel), theirs.get(rel));
        let global = rel == "global.cfg" && !renumbered.is_empty();
        let out: Option<String> = if (t == b || m == t) && !global && !tiles.get(rel).is_some_and(|v| v[2].is_some() && !renumbered.is_empty()) {
            m.cloned()
        } else if m.is_some() && t.is_some() && tiles.contains_key(rel) {
            let k = diff::tile_of_file(&keys, rel).unwrap_or((0, 0));
            let [tb, tm, tt] = tiles.remove(rel).unwrap_or_default();
            let merged = merge_tile(&mut cx, rel, k, tb.as_ref(), tm.as_ref().unwrap_or(&Tile::default()), tt.as_ref().unwrap_or(&Tile::default()));
            Some(if Some(&merged) == tm.as_ref() {
                m.cloned().unwrap_or_default()
            } else if Some(&merged) == tt.as_ref() && renumbered.is_empty() {
                t.cloned().unwrap_or_default()
            } else {
                put_tile(repo, merged)?
            })
        } else if let (Some(mh), Some(th)) = (m, t)
            && is_text(rel, repo, [b, m, t])?
        {
            let bb = b.map(|h| repo.get(h)).transpose()?.unwrap_or_default();
            let (mut mb, mut tb) = (repo.get(mh)?, repo.get(th)?);
            let mut bb = bb;
            if rel == "global.cfg" {
                // (the next IDCode is set after, above every IDCode the map has)
                for x in [&mut bb, &mut mb, &mut tb] {
                    *x = set_next_id(x, 0);
                }
            }
            let mut out = merge_text(&mut cx, rel, &bb, &mb, &tb);
            if rel == "global.cfg" {
                out = set_next_id(&out, next);
            }
            Some(repo.put(&out)?)
        } else {
            // a file whole: added, removed or changed by theirs, or by both
            let conflict = m != b;
            let what = match (b, t) {
                (None, _) => tr("added", "добавлен"),
                (_, None) => tr("removed", "удалён"),
                _ => tr("changed", "изменён"),
            };
            let label = format!("{rel} ({}): {what}", diff::about(rel));
            let at = diff::tile_of_file(&keys, rel).map(|k| diff::world(k, DVec2::splat(crate::doc::tile_size() / 2.0)));
            match cx.pick(format!("file:{rel}"), label, at, conflict) {
                Side::Mine => m.cloned(),
                Side::Theirs => t.cloned(),
            }
        };
        if let Some(h) = out {
            files.insert(rel.clone(), h);
        }
    }
    Ok(Merged { files, parts: cx.parts, renumbered })
}

/// A file merged line by line: not a tile's terrain, painting or water, nor one with zero bytes in
/// it that is not UTF-16 text.
fn is_text(rel: &str, repo: &Repo, hashes: [Option<&String>; 3]) -> anyhow::Result<bool> {
    if [".terrain", ".water", ".dds", ".bmp", ".jpg", ".png", ".tga"].iter().any(|x| rel.ends_with(x)) {
        return Ok(false);
    }
    for h in hashes.into_iter().flatten() {
        let b = repo.get(h)?;
        if !b.starts_with(&[0xFF, 0xFE]) && b.contains(&0) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Theirs IDCodes as `map` says, and what names them.
fn renumber(t: &mut Tile, map: &BTreeMap<i64, i64>) {
    let re = |id: &mut i64| {
        if let Some(n) = map.get(id) {
            *id = *n;
        }
    };
    for o in t.objects.iter_mut().chain(t.attach_objects.iter_mut()) {
        re(&mut o.id);
        o.parent_id.iter_mut().chain(o.var_parent.iter_mut()).for_each(re);
    }
    for s in t.splines.iter_mut() {
        re(&mut s.id);
        re(&mut s.prev_id);
        re(&mut s.next_id);
    }
    for a in t.spline_attachments.iter_mut() {
        re(&mut a.id);
        a.var_parent.iter_mut().for_each(re);
    }
}

/// The parts of a tile that are not its objects and splines.
fn head(t: &Tile) -> Tile {
    Tile { objects: Vec::new(), attach_objects: Vec::new(), splines: Vec::new(), spline_attachments: Vec::new(), ..t.clone() }
}

fn kind_of(b: Option<&Element>, x: Option<&Element>) -> &'static str {
    match (b, x) {
        (None, _) => tr("added", "добавлен"),
        (_, None) => tr("removed", "удалён"),
        _ => tr("changed", "изменён"),
    }
}

fn what_label(w: What) -> &'static str {
    match w {
        What::Object => tr("object", "объект"),
        What::Spline => tr("spline", "сплайн"),
        What::Row => tr("row of objects", "ряд объектов"),
    }
}

fn merge_tile(cx: &mut Ctx, rel: &str, k: TileKey, b: Option<&Tile>, m: &Tile, t: &Tile) -> Tile {
    let eb = b.map(diff::element_map).unwrap_or_default();
    let (lm, lt) = (diff::elements(m), diff::elements(t));
    let (em, et): (BTreeMap<_, _>, BTreeMap<_, _>) = (lm.iter().cloned().collect(), lt.iter().cloned().collect());
    // (in the order of the side that changed the tile - mine, if both did - then the other's
    // new ones, then what one side took away)
    let (first, second) = if b.is_some_and(|b| diff::elements(b) == lm) { (&lt, &lm) } else { (&lm, &lt) };
    let mut order: Vec<(What, i64)> = first.iter().map(|(k, _)| *k).collect();
    let mut seen: BTreeSet<(What, i64)> = order.iter().copied().collect();
    for key in second.iter().map(|(k, _)| *k).chain(eb.keys().copied()) {
        if seen.insert(key) {
            order.push(key);
        }
    }
    let mut out: Vec<Element> = Vec::new();
    for key in order {
        let (xb, xm, xt) = (eb.get(&key), em.get(&key), et.get(&key));
        let pick = if xm == xt || xb == xt {
            xm
        } else {
            let conflict = xb != xm;
            let e = xt.or(xm).or(xb).unwrap();
            let at = diff::world(k, e.pos(if xt.is_some() { &et } else { &em }));
            let label = format!("{} {} {} — {}", what_label(key.0), key.1, e.file(), kind_of(xb, xt));
            match cx.pick(format!("item:{rel}:{:?}:{}", key.0, key.1), label, Some(at), conflict) {
                Side::Mine => xm,
                Side::Theirs => xt,
            }
        };
        out.extend(pick.cloned());
    }
    // the rest of the tile: theirs if only they changed it
    let hm = head(m);
    let mut tile = if b.is_some_and(|b| head(b) == hm) && head(t) != hm { head(t) } else { hm };
    let spline_ids: Vec<i64> = out.iter().filter_map(|e| if let Element::Spline(s) = e { Some(s.id) } else { None }).collect();
    for e in out {
        match e {
            Element::Object(o, false) => tile.objects.push(o),
            Element::Object(o, true) => tile.attach_objects.push(o),
            Element::Spline(s) => tile.splines.push(s),
            Element::Row(a, sp) => {
                let spline_index = sp.and_then(|id| spline_ids.iter().position(|x| *x == id)).map(|i| i as i32).unwrap_or(-1);
                tile.spline_attachments.push(SplineAttachment { spline_index, ..a });
            }
        }
    }
    tile
}

/// A merged tile written as openMapper writes a tile.
fn put_tile(repo: &Repo, mut t: Tile) -> anyhow::Result<String> {
    crate::doc::save::as_version_14(&mut t, 1.0);
    repo.put(&crate::doc::save::utf16(&crate::doc::tile_text(&t)))
}

/// The lines of a text file (UTF-16 ones as UTF-8), each with its line end; whether it was UTF-16.
fn lines(b: &[u8]) -> (Vec<Vec<u8>>, bool) {
    let wide = b.starts_with(&[0xFF, 0xFE]);
    let text: Vec<u8> = if wide { String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).into_bytes() } else { b.to_vec() };
    (text.split_inclusive(|c| *c == b'\n').map(<[u8]>::to_vec).collect(), wide)
}

fn unlines(l: &[Vec<u8>], wide: bool) -> Vec<u8> {
    let flat = l.concat();
    if !wide {
        return flat;
    }
    let mut out = vec![0xFF, 0xFE];
    for u in String::from_utf8_lossy(&flat).encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

/// A run of base lines `a..b` one side put `new` in place of.
#[derive(Debug, Clone)]
struct Hunk {
    a: usize,
    b: usize,
    new: Vec<Vec<u8>>,
}

/// Where `x` differs from `o`, by their longest common run of lines.
fn hunks(o: &[Vec<u8>], x: &[Vec<u8>]) -> Vec<Hunk> {
    let pre = o.iter().zip(x).take_while(|(p, q)| p == q).count();
    let suf = o[pre..].iter().rev().zip(x[pre..].iter().rev()).take_while(|(p, q)| p == q).count();
    let (om, xm) = (&o[pre..o.len() - suf], &x[pre..x.len() - suf]);
    if om.is_empty() && xm.is_empty() {
        return Vec::new();
    }
    // (too big to line up: one change over all of it)
    if om.len().saturating_mul(xm.len()) > 40_000_000 {
        return vec![Hunk { a: pre, b: pre + om.len(), new: xm.to_vec() }];
    }
    let (n, m) = (om.len(), xm.len());
    let mut l = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            l[i * (m + 1) + j] = if om[i] == xm[j] { l[(i + 1) * (m + 1) + j + 1] + 1 } else { l[(i + 1) * (m + 1) + j].max(l[i * (m + 1) + j + 1]) };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut cur: Option<Hunk> = None;
    while i < n || j < m {
        if i < n && j < m && om[i] == xm[j] {
            out.extend(cur.take());
            i += 1;
            j += 1;
        } else if j < m && (i == n || l[i * (m + 1) + j + 1] >= l[(i + 1) * (m + 1) + j]) {
            cur.get_or_insert(Hunk { a: pre + i, b: pre + i, new: Vec::new() }).new.push(xm[j].clone());
            j += 1;
        } else {
            cur.get_or_insert(Hunk { a: pre + i, b: pre + i, new: Vec::new() }).b = pre + i + 1;
            i += 1;
        }
    }
    out.extend(cur);
    out
}

/// Base lines `a..b` with the side's hunks (all within) put in.
fn apply(o: &[Vec<u8>], a: usize, b: usize, hs: &[&Hunk]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = a;
    for h in hs {
        out.extend_from_slice(&o[at..h.a]);
        out.extend(h.new.iter().cloned());
        at = h.b;
    }
    out.extend_from_slice(&o[at..b]);
    out
}

fn merge_text(cx: &mut Ctx, rel: &str, base: &[u8], mine: &[u8], theirs: &[u8]) -> Vec<u8> {
    let (o, _) = lines(base);
    let (a, wide) = lines(mine);
    let (b, _) = lines(theirs);
    let (ha, hb) = (hunks(&o, &a), hunks(&o, &b));
    let mut all: Vec<(bool, &Hunk)> = ha.iter().map(|h| (false, h)).chain(hb.iter().map(|h| (true, h))).collect();
    all.sort_by_key(|(t, h)| (h.a, h.b, *t));
    let mut out = Vec::new();
    let mut at = 0;
    let mut i = 0;
    let mut n = 0;
    while i < all.len() {
        // (hunks that overlap or touch are decided together)
        let (s, mut e) = (all[i].1.a, all[i].1.b);
        let mut j = i + 1;
        while j < all.len() && all[j].1.a <= e {
            e = e.max(all[j].1.b);
            j += 1;
        }
        let group = &all[i..j];
        let mh: Vec<&Hunk> = group.iter().filter(|(t, _)| !t).map(|(_, h)| *h).collect();
        let th: Vec<&Hunk> = group.iter().filter(|(t, _)| *t).map(|(_, h)| *h).collect();
        out.extend_from_slice(&o[at..s]);
        let (ma, ta) = (apply(&o, s, e, &mh), apply(&o, s, e, &th));
        if th.is_empty() || ma == ta {
            out.extend(ma);
        } else {
            // (both put lines in at one place and took none: both are kept, theirs after)
            let both_added = s == e && !mh.is_empty();
            let conflict = !mh.is_empty() && !both_added;
            let first = ta.iter().chain(o[s..e].iter()).map(|l| String::from_utf8_lossy(l).trim().to_string()).find(|l| !l.is_empty()).unwrap_or_default();
            let label = format!("{rel}, {} {}: {}", tr("line", "строка"), s + 1, first.chars().take(60).collect::<String>());
            match cx.pick(format!("text:{rel}:{n}"), label, None, conflict) {
                Side::Mine => out.extend(ma),
                Side::Theirs if both_added => {
                    out.extend(ma);
                    out.extend(ta);
                }
                Side::Theirs => out.extend(ta),
            }
            n += 1;
        }
        at = e;
        i = j;
    }
    out.extend_from_slice(&o[at..]);
    unlines(&out, wide)
}

/// global.cfg with its `[NextIDCode]` set to `next`.
fn set_next_id(b: &[u8], next: i64) -> Vec<u8> {
    let (mut l, wide) = lines(b);
    if let Some(i) = l.iter().position(|x| String::from_utf8_lossy(x).trim().eq_ignore_ascii_case("[nextidcode]")) {
        if let Some(v) = l.get_mut(i + 1) {
            let n = v.iter().rev().take_while(|c| **c == b'\n' || **c == b'\r').count();
            let end = v[v.len() - n..].to_vec();
            *v = [next.to_string().into_bytes(), end].concat();
        }
    }
    unlines(&l, wide)
}

#[cfg(test)]
pub(crate) fn text_merge_for_test(base: &str, mine: &str, theirs: &str, choice: &BTreeMap<String, Side>) -> (String, Vec<Part>) {
    let mut cx = Ctx { choice, parts: Vec::new() };
    let out = merge_text(&mut cx, "t.txt", base.as_bytes(), mine.as_bytes(), theirs.as_bytes());
    (String::from_utf8(out).unwrap(), cx.parts)
}
