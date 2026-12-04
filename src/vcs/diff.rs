//! What changed between two versions: the objects and splines of the tiles matched by their
//! IDCode (added, removed, moved, changed), the ground of a tile (terrain, painting, water)
//! and the map's other files (timetable, traffic, settings) by what they are.

use std::collections::{BTreeMap, BTreeSet};

use glam::DVec2;
use omsi_map::{MapObject, MapSpline, SplineAttachment, Tile};

use super::{Files, Repo};
use crate::doc::TileKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    Object,
    Spline,
    /// A `[splineAttachement]`: objects placed along a spline.
    Row,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Added,
    Removed,
    Moved,
    Changed,
}

impl Kind {
    pub fn label(self) -> &'static str {
        use crate::i18n::tr;
        match self {
            Kind::Added => tr("added", "добавлен"),
            Kind::Removed => tr("removed", "удалён"),
            Kind::Moved => tr("moved", "сдвинут"),
            Kind::Changed => tr("changed", "изменён"),
        }
    }
}

/// An object or spline that differs.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub what: What,
    pub id: i64,
    /// Its object or spline file.
    pub file: String,
    pub tile: TileKey,
    /// Where it is (where it was, removed), on the map.
    pub at: DVec2,
}

/// A file that differs and is not a tile's objects.
#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub rel: String,
    pub kind: Kind,
    /// What the file is ("the timetable", "a tile's terrain").
    pub about: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Diff {
    pub items: Vec<Item>,
    /// Tiles whose terrain, painting or water changed.
    pub ground: BTreeSet<TileKey>,
    pub files: Vec<FileChange>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.ground.is_empty() && self.files.is_empty()
    }
}

/// A tile's own file (the objects and splines): a `.map` directly in the map folder.
pub fn is_tile(rel: &str) -> bool {
    !rel.contains('/') && rel.ends_with(".map")
}

/// A tile file's content as the editor reads it.
pub fn parse_tile(rel: &str, bytes: &[u8]) -> Tile {
    let mut t = Tile::parse(&omsi_cfg::CfgFile::from_bytes(rel, bytes));
    crate::doc::chain_linked_splines(&mut t);
    t
}

/// The tile each tile file is, by the global.cfg of the versions given (the later ones win).
pub fn tile_keys(repo: &Repo, versions: &[&Files]) -> BTreeMap<String, TileKey> {
    let mut out = BTreeMap::new();
    for f in versions {
        let Some(bytes) = f.get("global.cfg").and_then(|h| repo.get(h).ok()) else { continue };
        let g = omsi_map::GlobalCfg::parse(&omsi_cfg::CfgFile::from_bytes("global.cfg", &bytes));
        out.extend(g.tiles.iter().map(|t| (t.file.replace('\\', "/").to_lowercase(), (t.x, t.y))));
    }
    out
}

/// The tile a file belongs to: a tile file, its `.terrain` / `.water` or a painting mask.
pub fn tile_of_file(keys: &BTreeMap<String, TileKey>, rel: &str) -> Option<TileKey> {
    if let Some(k) = keys.get(rel) {
        return Some(*k);
    }
    if let Some(rest) = rel.strip_prefix("texture/map/") {
        // (`<tile file>.<layer>.dds`)
        return rest.rsplitn(3, '.').nth(2).and_then(|t| keys.get(t)).copied();
    }
    rel.rfind(".map.").and_then(|i| keys.get(&rel[..i + 4])).copied().or_else(|| omsi_map::Tile::coords_from_name(rel))
}

/// What a file of the map is, in words.
pub fn about(rel: &str) -> String {
    use crate::i18n::tr;
    let s = if rel == "global.cfg" {
        tr("the global settings and the tile list", "общие настройки и список тайлов")
    } else if rel.starts_with("ttdata/") || rel.starts_with("car_use/") || rel == "holidays.txt" {
        tr("the timetable", "расписание")
    } else if rel.starts_with("global_") && rel.ends_with(".dsc") {
        tr("the map's description", "описание карты")
    } else if rel.starts_with("texture/map/") {
        tr("a tile's painting", "раскраска тайла")
    } else if rel.ends_with(".terrain") {
        tr("a tile's terrain", "рельеф тайла")
    } else if rel.ends_with(".water") {
        tr("a tile's water", "вода тайла")
    } else if is_tile(rel) {
        tr("a tile's objects and splines", "объекты и сплайны тайла")
    } else if rel.ends_with(".hof") {
        tr("a depot file", "файл депо")
    } else {
        tr("the traffic and AI", "трафик и ИИ")
    };
    s.to_string()
}

/// An item of a tile with what makes it the same item elsewhere: a row names its spline by its
/// place in the tile, which another version may change, so here by the spline's IDCode.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Object(MapObject, bool),
    Spline(MapSpline),
    Row(SplineAttachment, Option<i64>),
}

impl Element {
    pub fn file(&self) -> &str {
        match self {
            Element::Object(o, _) => &o.file,
            Element::Spline(s) => &s.file,
            Element::Row(a, _) => &a.file,
        }
    }

    /// Where it stands in its tile (a row: where its spline starts, if the tile has it).
    pub fn pos(&self, tile: &BTreeMap<(What, i64), Element>) -> DVec2 {
        match self {
            Element::Object(o, _) => DVec2::new(o.pos[0], o.pos[1]),
            Element::Spline(s) => DVec2::new(s.pos[0], s.pos[1]),
            Element::Row(_, sp) => match sp.and_then(|id| tile.get(&(What::Spline, id))) {
                Some(Element::Spline(s)) => DVec2::new(s.pos[0], s.pos[1]),
                _ => DVec2::ZERO,
            },
        }
    }

    /// The same but for its place and turn.
    fn moved_only(&self, other: &Element) -> bool {
        match (self, other) {
            (Element::Object(a, x), Element::Object(b, y)) => x == y && MapObject { pos: b.pos, rot: b.rot, ..a.clone() } == *b,
            (Element::Spline(a), Element::Spline(b)) => MapSpline { pos: b.pos, heading: b.heading, tex_offset: b.tex_offset, map_chain_offset: b.map_chain_offset, ..a.clone() } == *b,
            _ => false,
        }
    }
}

/// A tile's elements by what they are and their IDCode, in the order of the file.
pub fn elements(t: &Tile) -> Vec<((What, i64), Element)> {
    let mut v = Vec::new();
    v.extend(t.objects.iter().map(|o| ((What::Object, o.id), Element::Object(o.clone(), false))));
    v.extend(t.attach_objects.iter().map(|o| ((What::Object, o.id), Element::Object(o.clone(), true))));
    v.extend(t.splines.iter().filter(|s| !s.deleted).map(|s| ((What::Spline, s.id), Element::Spline(s.clone()))));
    v.extend(t.spline_attachments.iter().map(|a| {
        let sp = usize::try_from(a.spline_index).ok().and_then(|i| t.splines.get(i)).map(|s| s.id);
        ((What::Row, a.id), Element::Row(SplineAttachment { spline_index: -1, ..a.clone() }, sp))
    }));
    v
}

pub fn element_map(t: &Tile) -> BTreeMap<(What, i64), Element> {
    elements(t).into_iter().collect()
}

fn tile_bytes(repo: &Repo, f: &Files, rel: &str) -> anyhow::Result<Option<Vec<u8>>> {
    f.get(rel).map(|h| repo.get(h)).transpose()
}

/// The world place of a point of tile `k` (in its file's metres).
pub fn world(k: TileKey, p: DVec2) -> DVec2 {
    let (kx, ky) = omsi_map::world_tile_scale(k.1);
    crate::doc::tile_origin(k) + DVec2::new(p.x * kx, p.y * ky)
}

/// What changed from `old` to `new`.
pub fn diff(repo: &Repo, old: &Files, new: &Files) -> anyhow::Result<Diff> {
    let keys = tile_keys(repo, &[old, new]);
    let mut d = Diff::default();
    let all: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for rel in all {
        let (a, b) = (old.get(rel), new.get(rel));
        if a == b {
            continue;
        }
        let kind = match (a, b) {
            (None, _) => Kind::Added,
            (_, None) => Kind::Removed,
            _ => Kind::Changed,
        };
        if is_tile(rel) {
            let Some(k) = tile_of_file(&keys, rel) else {
                d.files.push(FileChange { rel: rel.clone(), kind, about: about(rel) });
                continue;
            };
            let ta = tile_bytes(repo, old, rel)?.map(|b| element_map(&parse_tile(rel, &b))).unwrap_or_default();
            let tb = tile_bytes(repo, new, rel)?.map(|b| element_map(&parse_tile(rel, &b))).unwrap_or_default();
            let ids: BTreeSet<&(What, i64)> = ta.keys().chain(tb.keys()).collect();
            for key in ids {
                let (x, y) = (ta.get(key), tb.get(key));
                let (kind, e, tile) = match (x, y) {
                    (None, Some(e)) => (Kind::Added, e, &tb),
                    (Some(e), None) => (Kind::Removed, e, &ta),
                    (Some(x), Some(y)) if x != y => (if x.moved_only(y) { Kind::Moved } else { Kind::Changed }, y, &tb),
                    _ => continue,
                };
                d.items.push(Item { kind, what: key.0, id: key.1, file: e.file().to_string(), tile: k, at: world(k, e.pos(tile)) });
            }
        } else if let Some(k) = tile_of_file(&keys, rel).filter(|_| rel.starts_with("texture/map/") || rel.ends_with(".terrain") || rel.ends_with(".water")) {
            d.ground.insert(k);
        } else if !(rel.ends_with(".lm.bmp") || rel.ends_with(".prt")) {
            // (light maps and the game's own caches are made again from the rest)
            d.files.push(FileChange { rel: rel.clone(), kind, about: about(rel) });
        }
    }
    Ok(d)
}
