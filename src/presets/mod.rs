//! Presets: a selection kept under a name, with a category, tags and a picture, to put down
//! again in any map from the toolbox (a stop with its shelter and signs, a crossing with its
//! lights and zebras, a stretch of street with its lamps). Each is a folder of its own in
//! `<content>/openMapper/presets` (outside every map), and shared as one `.ompreset` file, a
//! zip of that folder. The format is written down in `docs/PRESETS.md`:
//!
//! * `preset.json`: its name, category, tags, start points and the files it uses;
//! * `content.map`: what it holds, an OMSI 2 tile file (UTF-8) laid round (0, 0): objects,
//!   splines with their links between each other, rows of objects and what hangs on them;
//! * `thumb.png`: its picture.

pub mod place;
pub mod thumb;

pub use crate::ui_toolbox::save_selection_dialog;

use std::path::{Path, PathBuf};

use omsi_map::Tile;
use serde::{Deserialize, Serialize};

use crate::clipboard::Clip;

/// What `format` says now; a newer one is still read (what it adds is left out).
pub const FORMAT: u32 = 1;
/// A preset shared as one file.
pub const EXT: &str = "ompreset";

/// `preset.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Its objects that are start points: their IDCode in `content.map` and name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<EntryName>,
    /// Every object and spline file it uses (relative to the OMSI folder, as a map names them):
    /// what is missing on an install is known before the content is read.
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub objects: usize,
    #[serde(default)]
    pub splines: usize,
    /// Its size: metres east-west and north-south.
    #[serde(default)]
    pub size: [f64; 2],
    /// When it was made or last changed (`20261205-140312`, UTC).
    #[serde(default)]
    pub made: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntryName {
    pub object: i64,
    pub name: String,
}

impl Meta {
    pub fn new(name: &str, category: &str, tags: &[String]) -> Meta {
        Meta { format: FORMAT, name: name.trim().to_string(), category: category.trim().to_string(), tags: clean_tags(tags), description: String::new(), entries: Vec::new(), files: Vec::new(), objects: 0, splines: 0, size: [0.0; 2], made: String::new() }
    }

    /// What it holds written into it: files used, counts, size and start points.
    pub fn describe(&mut self, tile: &Tile, entries: &[(i64, String)]) {
        self.files = files_of(tile);
        self.objects = tile.objects.len() + tile.attach_objects.len() + tile.spline_attachments.len();
        self.splines = tile.splines.iter().filter(|s| !s.deleted).count();
        let (lo, hi) = place::extent(tile);
        self.size = [(hi.x - lo.x).max(0.0), (hi.y - lo.y).max(0.0)];
        self.entries = entries.iter().map(|(id, n)| EntryName { object: *id, name: n.clone() }).collect();
        self.made = crate::doc::safe::stamp();
    }

    /// Found by a search: every word in its name, category, tags or description.
    pub fn matches(&self, q: &str) -> bool {
        let hay = format!("{} {} {} {}", self.name, self.category, self.tags.join(" "), self.description).to_lowercase();
        q.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
    }
}

/// Tags typed as "stop, tram ,, shelter": trimmed, empty ones and repeats left out.
pub fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.iter().flat_map(|t| t.split(',')).map(str::trim).filter(|t| !t.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out
}

/// Every object and spline file a tile uses, once each, sorted.
pub fn files_of(t: &Tile) -> Vec<String> {
    let mut v: Vec<String> = t.objects.iter().map(|o| o.file.clone()).chain(t.splines.iter().filter(|s| !s.deleted).map(|s| s.file.clone())).chain(t.spline_attachments.iter().map(|a| a.file.clone())).chain(t.attach_objects.iter().map(|o| o.file.clone())).filter(|f| !f.trim().is_empty()).collect();
    v.sort_by_key(|f| f.to_lowercase());
    v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    v
}

/// The files of `files` this install does not have.
pub fn missing(files: &[String], has: impl Fn(&str) -> bool) -> Vec<String> {
    files.iter().filter(|f| !has(f)).cloned().collect()
}

/// A preset as the toolbox lists it (its content is read when it is put down).
#[derive(Debug, Clone)]
pub struct Listed {
    /// Its folder's name: what favourites and the recently used remember it by.
    pub id: String,
    pub dir: PathBuf,
    pub meta: Meta,
}

/// Where presets are kept.
pub fn root() -> PathBuf {
    crate::install::content_dir().join("openMapper").join("presets")
}

/// A name as a folder name (what a file system forbids made `_`).
pub fn folder_name(name: &str) -> String {
    let n: String = name.trim().chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let n = n.trim_matches(['.', ' ']).to_string();
    if n.is_empty() {
        "preset".into()
    } else {
        n
    }
}

/// A folder in `root` no preset has yet, for `name` ("Stop", "Stop 2", ...).
fn free_dir(root: &Path, name: &str) -> PathBuf {
    let base = folder_name(name);
    (1..).map(|i| if i == 1 { root.join(&base) } else { root.join(format!("{base} {i}")) }).find(|p| !p.exists()).unwrap()
}

/// Every preset in `root`, by category and name.
pub fn list(root: &Path) -> Vec<Listed> {
    let mut v: Vec<Listed> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter_map(|dir| {
            let meta = read_meta(&dir).ok()?;
            Some(Listed { id: dir.file_name()?.to_string_lossy().to_string(), dir, meta })
        })
        .collect();
    v.sort_by_key(|p| (p.meta.category.to_lowercase(), p.meta.name.to_lowercase()));
    v
}

pub fn read_meta(dir: &Path) -> anyhow::Result<Meta> {
    let s = std::fs::read_to_string(dir.join("preset.json"))?;
    Ok(serde_json::from_str(&s)?)
}

/// What the preset holds, laid round (0, 0).
pub fn read_content(dir: &Path) -> anyhow::Result<Tile> {
    let path = dir.join("content.map");
    let bytes = std::fs::read(&path)?;
    Ok(content_from_text(&path, &omsi_cfg::decode_text(&bytes)))
}

pub fn content_from_text(path: &Path, text: &str) -> Tile {
    Tile::parse(&omsi_cfg::CfgFile::from_str(path, text))
}

/// `content.map`'s text: the tile file OMSI 2 writes, in UTF-8 with its mark.
pub fn content_text(t: &Tile) -> Vec<u8> {
    let mut b = vec![0xEF, 0xBB, 0xBF];
    b.extend_from_slice(crate::doc::save::tile_text(t).as_bytes());
    b
}

/// The preset as a clip to paste (`abs`: an object type that stands at an absolute height).
pub fn clip_of(tile: &Tile, meta: &Meta, abs: impl Fn(&str) -> bool) -> Clip {
    let mut clip = Clip::from_tile(tile, abs);
    clip.name_entries(&meta.entries.iter().map(|e| (e.object, e.name.clone())).collect::<Vec<_>>());
    clip
}

/// Write a preset's files into `dir` (made if need be); the picture is kept when none is given.
pub fn write(dir: &Path, meta: &Meta, tile: Option<&Tile>, thumb: Option<&[u8]>) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if let Some(t) = tile {
        crate::doc::safe::write_atomic(&dir.join("content.map"), &content_text(t))?;
    }
    if let Some(png) = thumb {
        crate::doc::safe::write_atomic(&dir.join("thumb.png"), png)?;
    }
    let json = serde_json::to_string_pretty(meta).map_err(std::io::Error::other)?;
    crate::doc::safe::write_atomic(&dir.join("preset.json"), json.as_bytes())
}

/// A new preset in `root`; its folder.
pub fn save_new(root: &Path, meta: &Meta, tile: &Tile, thumb: Option<&[u8]>) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let dir = free_dir(root, &meta.name);
    write(&dir, meta, Some(tile), thumb)?;
    Ok(dir)
}

/// A preset deleted: its folder goes to openMapper's bin (`<content>/openMapper/bin/presets`).
pub fn delete(dir: &Path) -> std::io::Result<()> {
    let bin = dir.parent().and_then(Path::parent).map(|p| p.join("bin").join("presets")).ok_or_else(|| std::io::Error::other("no bin"))?;
    std::fs::create_dir_all(&bin)?;
    let name = dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let to = (1..).map(|i| if i == 1 { bin.join(&name) } else { bin.join(format!("{name} {i}")) }).find(|p| !p.exists()).unwrap();
    std::fs::rename(dir, to)
}

/// The files a shared preset holds.
const FILES: [&str; 3] = ["preset.json", "content.map", "thumb.png"];

/// The preset in `dir` as one file to share.
pub fn export(dir: &Path, out: &Path) -> anyhow::Result<()> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for f in FILES {
            let p = dir.join(f);
            if p.is_file() {
                z.start_file(f, opt)?;
                z.write_all(&std::fs::read(&p)?)?;
            }
        }
        z.finish()?;
    }
    crate::doc::safe::write_atomic(out, &buf.into_inner())?;
    Ok(())
}

/// A shared preset taken into `root` (beside one of the same name, never over it); its folder.
/// Only its three files are read out of the zip, whatever else it holds.
pub fn import(file: &Path, root: &Path) -> anyhow::Result<PathBuf> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    let mut got: Vec<(&str, Vec<u8>)> = Vec::new();
    for f in FILES {
        // (a zip made by hand may have them in a folder)
        let name = z.file_names().filter_map(|n| n.ok().map(|n| n.to_string())).find(|n| n.rsplit('/').next() == Some(f));
        if let Some(name) = name {
            let mut e = z.by_name(&name)?;
            // (a preset is small: a picture and a tile's text)
            anyhow::ensure!(e.size() < 64 << 20, "{f} is too big");
            let mut b = Vec::new();
            e.read_to_end(&mut b)?;
            got.push((f, b));
        }
    }
    let json = got.iter().find(|g| g.0 == "preset.json").map(|g| g.1.clone()).ok_or_else(|| anyhow::anyhow!("not a preset: preset.json is missing"))?;
    anyhow::ensure!(got.iter().any(|g| g.0 == "content.map"), "not a preset: content.map is missing");
    let meta: Meta = serde_json::from_slice(&json)?;
    std::fs::create_dir_all(root)?;
    let dir = free_dir(root, &meta.name);
    std::fs::create_dir_all(&dir)?;
    for (f, b) in got {
        crate::doc::safe::write_atomic(&dir.join(f), &b)?;
    }
    Ok(dir)
}

/// The groups kept by earlier versions (`<content>/openMapper/groups/<name>.map`) made
/// presets of the category "Groups"; each file goes to openMapper's bin once it is one. How
/// many.
pub fn adopt_groups(groups: &Path, root: &Path, category: &str, mut picture: impl FnMut(&Tile) -> Option<Vec<u8>>) -> usize {
    let files: Vec<PathBuf> = std::fs::read_dir(groups).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("map"))).collect();
    let mut n = 0;
    for f in files {
        let Ok(tile) = crate::doc::read_tile_file(&f) else { continue };
        let name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut meta = Meta::new(&name, category, &[]);
        meta.describe(&tile, &[]);
        if save_new(root, &meta, &tile, picture(&tile).as_deref()).is_err() {
            continue;
        }
        let bin = groups.parent().map(|p| p.join("bin").join("groups")).unwrap_or_else(|| groups.join("bin"));
        let _ = std::fs::create_dir_all(&bin).and_then(|_| std::fs::rename(&f, bin.join(f.file_name().unwrap_or_default())));
        n += 1;
    }
    n
}

/// Favourites and the recently used, by preset id (`toolbox.json` beside the presets).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Marks {
    #[serde(default)]
    pub favourites: Vec<String>,
    #[serde(default)]
    pub recent: Vec<String>,
}

/// How many presets "Recently used" keeps.
pub const RECENT: usize = 8;

impl Marks {
    pub fn load(root: &Path) -> Marks {
        std::fs::read_to_string(root.join("toolbox.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(root)?;
        crate::doc::safe::write_atomic(&root.join("toolbox.json"), serde_json::to_string_pretty(self).map_err(std::io::Error::other)?.as_bytes())
    }

    pub fn used(&mut self, id: &str) {
        self.recent.retain(|r| r != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(RECENT);
    }

    pub fn toggle_favourite(&mut self, id: &str) {
        if let Some(i) = self.favourites.iter().position(|f| f == id) {
            self.favourites.remove(i);
        } else {
            self.favourites.push(id.to_string());
        }
    }

    /// What is no longer there forgotten.
    pub fn keep_only(&mut self, ids: &[&str]) {
        self.favourites.retain(|f| ids.contains(&f.as_str()));
        self.recent.retain(|f| ids.contains(&f.as_str()));
    }
}

#[cfg(test)]
mod tests;
