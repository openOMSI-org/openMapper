//! The files around a spline: its textures found as OMSI finds them (beside the `.sli` in
//! `texture`, then the content folder's and the installation's `Texture`), their season
//! pictures (`Winter`, `WinterSnow`, `WinterSnowfall` beside them) and their `.cfg`, where
//! OMSI 2 keeps whether a surface gets wet, holds puddles, is mapped as the ground is and
//! what it is made of.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{writable, Season};
use crate::install::Roots;

/// What a texture's `.cfg` says.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TexCfg {
    pub moisture: bool,
    pub puddles: bool,
    pub terrain_mapping: bool,
    pub terrain_mapping_alpha: bool,
    /// `[surface]`: 0 asphalt … 7 deep snow; None: not written (asphalt).
    pub surface: Option<i32>,
    /// The file it was read from (None: the texture has none).
    pub file: Option<PathBuf>,
}

/// The surfaces OMSI's `[surface]` knows, by number.
pub(crate) fn surfaces() -> [&'static str; 8] {
    use crate::i18n::tr;
    [
        tr("Asphalt", "Асфальт"),
        tr("Concrete", "Бетон"),
        tr("Cobblestones", "Брусчатка"),
        tr("Dirt", "Грунт"),
        tr("Grass", "Трава"),
        tr("Gravel", "Гравий"),
        tr("Snow", "Снег"),
        tr("Deep snow", "Глубокий снег"),
    ]
}

#[derive(Default)]
pub(crate) struct Files {
    found: HashMap<(String, Season), Option<PathBuf>>,
    cfgs: HashMap<PathBuf, TexCfg>,
    /// Pictures chosen for a spline not saved yet: copied beside it when it is.
    pub(crate) waiting: Vec<PathBuf>,
    folder: Option<(PathBuf, Vec<PathBuf>)>,
}

impl Files {
    pub(crate) fn clear(&mut self) {
        self.found.clear();
        self.cfgs.clear();
        self.folder = None;
    }

    /// Forget what was found (a file was copied in or written).
    pub(crate) fn changed(&mut self) {
        omsi_cfg::content_changed();
        self.clear();
    }

    /// The folders a texture of the spline at `sli` is looked for in, OMSI's order.
    pub(crate) fn dirs(sli: Option<&Path>, roots: Option<&Roots>) -> Vec<PathBuf> {
        match (sli.and_then(Path::parent), roots) {
            (Some(dir), Some(r)) => crate::assets::texture_dirs(&r.omsi, &r.content, dir),
            (Some(dir), None) => vec![omsi_cfg::resolve_path(dir, "texture"), dir.to_path_buf()],
            (None, Some(r)) => vec![omsi_cfg::resolve_path(&r.content, "Texture"), omsi_cfg::resolve_path(&r.omsi, "Texture")],
            (None, None) => Vec::new(),
        }
    }

    /// The picture of texture `name` in `season` (the summer one when the season has none).
    pub(crate) fn picture(&mut self, name: &str, sli: Option<&Path>, roots: Option<&Roots>, season: Season) -> Option<PathBuf> {
        let key = (name.to_lowercase(), season);
        if let Some(f) = self.found.get(&key) {
            return f.clone();
        }
        let found = self.find(name, sli, roots, season);
        self.found.insert(key, found.clone());
        found
    }

    fn find(&mut self, name: &str, sli: Option<&Path>, roots: Option<&Roots>, season: Season) -> Option<PathBuf> {
        if let Some(p) = self.waiting.iter().find(|p| p.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(base(name)))) {
            return Some(p.clone());
        }
        let dirs = Self::dirs(sli, roots);
        let refs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
        let main = omsi_texture::find_texture(name, &refs)?;
        let Some(folder) = season.folder() else { return Some(main) };
        Some(season_file(&main, folder).unwrap_or(main))
    }

    /// The season's own picture of a texture, if it has one (not the summer one).
    pub(crate) fn season_own(&mut self, name: &str, sli: Option<&Path>, roots: Option<&Roots>, season: Season) -> Option<PathBuf> {
        let main = self.picture(name, sli, roots, Season::Summer)?;
        season_file(&main, season.folder()?)
    }

    /// The `.cfg` of texture `name`.
    pub(crate) fn cfg(&mut self, name: &str, sli: Option<&Path>, roots: Option<&Roots>) -> Option<TexCfg> {
        let main = self.picture(name, sli, roots, Season::Summer)?;
        if let Some(c) = self.cfgs.get(&main) {
            return Some(c.clone());
        }
        let c = match omsi_texture::cfg_path(name, &main) {
            Some(file) => {
                let t = omsi_texture::TextureCfg::load(&file);
                TexCfg { moisture: t.moisture, puddles: t.puddles, terrain_mapping: t.terrain_mapping, terrain_mapping_alpha: t.terrain_mapping_alpha, surface: t.surface_given.then_some(t.surface), file: Some(file) }
            }
            None => TexCfg::default(),
        };
        self.cfgs.insert(main, c.clone());
        Some(c)
    }

    /// Write a texture's `.cfg` (into the content folder when the texture is the OMSI 2
    /// installation's), the lines it has besides kept.
    pub(crate) fn write_cfg(&mut self, name: &str, sli: Option<&Path>, roots: Option<&Roots>, c: &TexCfg) -> std::io::Result<PathBuf> {
        let main = self.picture(name, sli, roots, Season::Summer).ok_or_else(|| std::io::Error::other("texture not found"))?;
        let file = c.file.clone().unwrap_or_else(|| {
            let mut s = main.clone().into_os_string();
            s.push(".cfg");
            PathBuf::from(s)
        });
        let old = std::fs::read(&file).map(|b| omsi_cfg::decode_text(&b)).unwrap_or_default();
        let to = writable(&file, roots);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&to, omsi_cfg::encode_text(&cfg_text(&old, c)))?;
        self.changed();
        Ok(to)
    }

    /// Put a picture in as a texture's season picture: copied into the season's folder beside
    /// the texture, under the texture's name.
    pub(crate) fn set_season(&mut self, name: &str, sli: Option<&Path>, roots: Option<&Roots>, season: Season, from: &Path) -> std::io::Result<PathBuf> {
        let main = self.picture(name, sli, roots, Season::Summer).ok_or_else(|| std::io::Error::other("texture not found"))?;
        let folder = season.folder().ok_or_else(|| std::io::Error::other("summer"))?;
        let dir = main.parent().map(|d| omsi_cfg::resolve_path(d, folder)).ok_or_else(|| std::io::Error::other("no folder"))?;
        let to = writable(&dir.join(main.file_name().unwrap_or_default()), roots);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::copy(from, &to)?;
        self.changed();
        Ok(to)
    }

    /// The pictures in the spline's `texture` folder (listed once).
    pub(crate) fn folder_pictures(&mut self, sli: Option<&Path>, roots: Option<&Roots>) -> Vec<PathBuf> {
        let Some(dir) = sli.and_then(Path::parent).map(|d| omsi_cfg::resolve_path(d, "texture")) else { return Vec::new() };
        if let Some((d, list)) = &self.folder && *d == dir {
            return list.clone();
        }
        let mut list: Vec<PathBuf> = Vec::new();
        for d in [Some(dir.clone()), Some(writable(&dir.join("x"), roots)).and_then(|p| p.parent().map(Path::to_path_buf))].into_iter().flatten() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    let p = e.path();
                    let pic = p.extension().and_then(|e| e.to_str()).is_some_and(|e| omsi_texture::EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)));
                    if pic && !list.iter().any(|q| q.file_name() == p.file_name()) {
                        list.push(p);
                    }
                }
            }
        }
        list.sort_by_key(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()));
        self.folder = Some((dir, list.clone()));
        list
    }

    /// Take a picture as a texture of the spline: the name it is written under in the `.sli`.
    /// A picture outside the folders a texture is looked for in is copied into the spline's
    /// `texture` folder (when the spline is saved, if it is not yet).
    pub(crate) fn adopt(&mut self, pic: &Path, sli: Option<&Path>, roots: Option<&Roots>) -> std::io::Result<String> {
        let name = pic.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let dirs = Self::dirs(sli, roots);
        let refs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
        if omsi_texture::find_texture(&name, &refs).is_some_and(|f| same(&f, pic)) {
            return Ok(name);
        }
        match sli.and_then(Path::parent) {
            Some(dir) => {
                let to = writable(&omsi_cfg::resolve_path(dir, "texture").join(&name), roots);
                if let Some(d) = to.parent() {
                    std::fs::create_dir_all(d)?;
                }
                if !to.exists() {
                    std::fs::copy(pic, &to)?;
                }
                self.changed();
            }
            None => {
                self.waiting.push(pic.to_path_buf());
                self.found.clear();
            }
        }
        Ok(name)
    }

    /// Copy the pictures waiting for a place beside a spline just saved at `sli`.
    pub(crate) fn place_waiting(&mut self, sli: &Path, roots: Option<&Roots>) {
        let waiting = std::mem::take(&mut self.waiting);
        for pic in &waiting {
            let _ = self.adopt(pic, Some(sli), roots);
        }
        if !waiting.is_empty() {
            self.changed();
        }
    }
}

fn base(name: &str) -> &str {
    name.rsplit(['\\', '/']).next().unwrap_or(name)
}

fn same(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    c(a) == c(b)
}

/// A texture's picture in a season's folder (and those OMSI falls back to), beside it.
fn season_file(main: &Path, folder: &str) -> Option<PathBuf> {
    let dir = main.parent()?;
    let name = main.file_name()?.to_string_lossy().to_string();
    for f in omsi_texture::season_chain(folder) {
        let d = omsi_cfg::resolve_path(dir, &f);
        if let Some(p) = omsi_texture::find_texture(&name, &[d.as_path()]) {
            return Some(p);
        }
    }
    None
}

/// A texture `.cfg`'s text with the flags of `c`, the lines it has besides kept.
pub(crate) fn cfg_text(old: &str, c: &TexCfg) -> String {
    let lines: Vec<&str> = old.lines().collect();
    let mut kept: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i].trim_end_matches('\r');
        match omsi_cfg::keyword_of(l).map(|k| k.to_ascii_lowercase()).as_deref() {
            Some("moisture" | "puddles" | "terrainmapping" | "terrainmapping_alpha") => i += 1,
            Some("surface") => i += 2,
            _ => {
                kept.push(l.to_string());
                i += 1;
            }
        }
    }
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    let mut out = kept;
    let mut block = |k: &str, v: Option<String>| {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.push(format!("[{k}]"));
        if let Some(v) = v {
            out.push(v);
        }
    };
    if c.terrain_mapping {
        block("terrainmapping", None);
    }
    if c.terrain_mapping_alpha {
        block("terrainmapping_alpha", None);
    }
    if c.moisture {
        block("moisture", None);
    }
    if c.puddles {
        block("puddles", None);
    }
    if let Some(s) = c.surface {
        block("surface", Some(s.to_string()));
    }
    let mut text = out.join("\r\n");
    text.push_str("\r\n");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_cfg_keeps_its_other_lines_and_reads_back_as_set() {
        let old = "Asphalt\r\n\r\n[moisture]\r\n\r\n[surface]\r\n2\r\n\r\n[matl_change]\r\nx\r\n";
        let c = TexCfg { puddles: true, surface: Some(0), ..Default::default() };
        let text = cfg_text(old, &c);
        assert!(text.starts_with("Asphalt\r\n"));
        assert!(text.contains("[matl_change]\r\nx\r\n"));
        assert!(!text.contains("[moisture]"));
        let dir = std::env::temp_dir().join(format!("openmapper-texcfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.bmp.cfg");
        std::fs::write(&f, &text).unwrap();
        let t = omsi_texture::TextureCfg::load(&f);
        assert!(t.puddles && !t.moisture && t.surface_given && t.surface == 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
