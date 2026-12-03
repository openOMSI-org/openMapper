//! Data model, parser, serializer, point shifter, UV range remapper, and undo history for the
//! native OMSI `.sli` Spline Editor (`src/ui_spline.rs`).

/// A single `[heightprofile]` / `[hightprofile]` segment.
#[derive(Debug, Clone, PartialEq)]
pub struct HeightProfile {
    pub x_start: f64,
    pub x_end: f64,
    pub h_start: f64,
    pub h_end: f64,
}

impl Default for HeightProfile {
    fn default() -> Self {
        Self { x_start: -3.5, x_end: 3.5, h_start: 0.1, h_end: 0.1 }
    }
}

/// Optional `[patchwork_chain]` block on a spline texture.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchworkChain {
    pub length: f64,
    pub pattern: String,
    pub mask1: String,
    pub mask2: String,
}

impl Default for PatchworkChain {
    fn default() -> Self {
        Self {
            length: 5.0,
            pattern: "AABAAAAAA".to_string(),
            mask1: "111111111".to_string(),
            mask2: "000000000".to_string(),
        }
    }
}

/// One `[texture]` entry in a `.sli` file.
#[derive(Debug, Clone, PartialEq)]
pub struct SliTexture {
    pub filename: String,
    pub matl: Option<String>,
    /// 0 = opaque, 1 = full alpha (test), 2 = partial alpha (blend).
    pub matl_alpha: i32,
    pub patchwork: Option<PatchworkChain>,
}

impl Default for SliTexture {
    fn default() -> Self {
        Self { filename: "new_texture.png".to_string(), matl: None, matl_alpha: 0, patchwork: None }
    }
}

/// One `[profilepnt]` vertex in a graphical profile (cross-section X, height Y/Z, U, V stretch).
#[derive(Debug, Clone, PartialEq)]
pub struct ProfilePnt {
    pub x: f64,
    pub y: f64,
    pub u: f64,
    pub v: f64,
}

/// One `[profile]` cross-section ribbon mapped to `texture_id`.
#[derive(Debug, Clone, PartialEq)]
pub struct SliProfile {
    pub texture_id: usize,
    pub points: Vec<ProfilePnt>,
}

impl Default for SliProfile {
    fn default() -> Self {
        Self {
            texture_id: 0,
            points: vec![
                ProfilePnt { x: -1.0, y: 0.1, u: 0.0, v: 0.2 },
                ProfilePnt { x: 1.0, y: 0.1, u: 1.0, v: 0.2 },
            ],
        }
    }
}

/// One `[path]` traffic/pedestrian/rail/aircraft lane.
#[derive(Debug, Clone, PartialEq)]
pub struct SliPath {
    /// 0 = Road, 1 = Pedestrian, 2 = Rail, 3 = Aircraft.
    pub kind: i32,
    pub x: f64,
    pub z: f64,
    pub width: f64,
    /// 0 = Forward (+Z), 1 = Reverse (-Z), 2 = Both.
    pub dir: i32,
}

impl Default for SliPath {
    fn default() -> Self {
        Self { kind: 0, x: 0.0, z: 0.1, width: 3.5, dir: 0 }
    }
}

/// Complete editable representation of an OMSI `.sli` spline file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SliDoc {
    pub only_editor: bool,
    pub height_profiles: Vec<HeightProfile>,
    pub textures: Vec<SliTexture>,
    pub profiles: Vec<SliProfile>,
    pub paths: Vec<SliPath>,
}

impl SliDoc {
    /// Parse an OMSI `.sli` text document into a [`SliDoc`].
    pub fn parse(text: &str) -> Self {
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0usize;
        let next_val = |idx: &mut usize| -> Option<&str> {
            while *idx < lines.len() {
                let l = lines[*idx].trim();
                *idx += 1;
                if !l.is_empty() && !l.starts_with("--") && !l.starts_with('#') {
                    return Some(l);
                }
            }
            None
        };
        let parse_f = |s: Option<&str>, def: f64| -> f64 {
            s.and_then(|v| v.replace(',', ".").parse::<f64>().ok()).unwrap_or(def)
        };
        let parse_i = |s: Option<&str>, def: i32| -> i32 {
            s.and_then(|v| v.parse::<i32>().ok()).unwrap_or(def)
        };

        let mut doc = SliDoc::default();
        while i < lines.len() {
            let line = lines[i].trim();
            i += 1;
            if line.is_empty() || line.starts_with("--") || line.starts_with('#') {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            match lower.as_str() {
                "[onlyeditor]" => {
                    doc.only_editor = true;
                }
                "[heightprofile]" | "[hightprofile]" => {
                    let x_start = parse_f(next_val(&mut i), 0.0);
                    let x_end = parse_f(next_val(&mut i), 0.0);
                    let h_start = parse_f(next_val(&mut i), 0.0);
                    let h_end = parse_f(next_val(&mut i), 0.0);
                    doc.height_profiles.push(HeightProfile { x_start, x_end, h_start, h_end });
                }
                "[texture]" => {
                    let filename = next_val(&mut i).unwrap_or("").to_string();
                    doc.textures.push(SliTexture { filename, matl: None, matl_alpha: 0, patchwork: None });
                }
                "[matl]" => {
                    let fn_name = next_val(&mut i).unwrap_or("").to_string();
                    let _idx = next_val(&mut i);
                    if let Some(t) = doc.textures.last_mut() {
                        t.matl = Some(fn_name);
                    }
                }
                "[matl_alpha]" => {
                    let v = parse_i(next_val(&mut i), 0);
                    if let Some(t) = doc.textures.last_mut() {
                        t.matl_alpha = v;
                    }
                }
                "[patchwork_chain]" => {
                    let length = parse_f(next_val(&mut i), 5.0);
                    let pattern = next_val(&mut i).unwrap_or("").to_string();
                    let mask1 = next_val(&mut i).unwrap_or("").to_string();
                    let mask2 = next_val(&mut i).unwrap_or("").to_string();
                    if let Some(t) = doc.textures.last_mut() {
                        t.patchwork = Some(PatchworkChain { length, pattern, mask1, mask2 });
                    }
                }
                "[profile]" => {
                    let tid = parse_i(next_val(&mut i), 0).max(0) as usize;
                    doc.profiles.push(SliProfile { texture_id: tid, points: Vec::new() });
                }
                "[profilepnt]" => {
                    let x = parse_f(next_val(&mut i), 0.0);
                    let y = parse_f(next_val(&mut i), 0.0);
                    let u = parse_f(next_val(&mut i), 0.0);
                    let v = parse_f(next_val(&mut i), 0.0);
                    if let Some(p) = doc.profiles.last_mut() {
                        p.points.push(ProfilePnt { x, y, u, v });
                    }
                }
                "[path]" => {
                    let kind = parse_i(next_val(&mut i), 0);
                    let x = parse_f(next_val(&mut i), 0.0);
                    let z = parse_f(next_val(&mut i), 0.1);
                    let width = parse_f(next_val(&mut i), 3.5);
                    let dir = parse_i(next_val(&mut i), 0);
                    doc.paths.push(SliPath { kind, x, z, width, dir });
                }
                _ => {}
            }
        }
        doc
    }

    /// Serialize this spline to standard OMSI `.sli` text (`\r\n` endings when `crlf` is true).
    pub fn to_sli(&self, crlf: bool) -> String {
        let mut lines: Vec<String> = Vec::new();
        lines.push("File created with openMapper Spline Editor".to_string());
        lines.push(String::new());
        if self.only_editor {
            lines.push("[onlyeditor]".to_string());
            lines.push(String::new());
        }

        if !self.height_profiles.is_empty() {
            lines.push("---------------------------".to_string());
            lines.push("      Height Profiles".to_string());
            lines.push("---------------------------".to_string());
            lines.push(String::new());
            for hp in &self.height_profiles {
                lines.push("[heightprofile]".to_string());
                lines.push(format!("{:.3}", hp.x_start));
                lines.push(format!("{:.3}", hp.x_end));
                lines.push(format!("{:.3}", hp.h_start));
                lines.push(format!("{:.3}", hp.h_end));
                lines.push(String::new());
            }
        }

        if !self.textures.is_empty() {
            lines.push("---------------------------".to_string());
            lines.push("         Textures".to_string());
            lines.push("---------------------------".to_string());
            lines.push(String::new());
            for (i, tex) in self.textures.iter().enumerate() {
                lines.push(format!("== {i} =="));
                lines.push("[texture]".to_string());
                lines.push(tex.filename.clone());
                lines.push(String::new());
                if let Some(m) = &tex.matl {
                    if !m.is_empty() {
                        lines.push("[matl]".to_string());
                        lines.push(m.clone());
                        lines.push("0".to_string());
                        lines.push(String::new());
                    }
                }
                if tex.matl_alpha != 0 {
                    lines.push("[matl_alpha]".to_string());
                    lines.push(tex.matl_alpha.to_string());
                    lines.push(String::new());
                }
                if let Some(pw) = &tex.patchwork {
                    lines.push("[patchwork_chain]".to_string());
                    lines.push(format!("{}", pw.length));
                    lines.push(pw.pattern.clone());
                    lines.push(pw.mask1.clone());
                    lines.push(pw.mask2.clone());
                    lines.push(String::new());
                }
            }
        }

        if !self.profiles.is_empty() {
            lines.push("---------------------------".to_string());
            lines.push("    Graphical Lanes".to_string());
            lines.push("---------------------------".to_string());
            lines.push(String::new());
            for prof in &self.profiles {
                lines.push("[profile]".to_string());
                lines.push(prof.texture_id.to_string());
                lines.push(String::new());
                for pt in &prof.points {
                    lines.push("[profilepnt]".to_string());
                    lines.push(format!("{:.3}", pt.x));
                    lines.push(format!("{:.3}", pt.y));
                    lines.push(format!("{:.3}", pt.u));
                    lines.push(format!("{:.3}", pt.v));
                    lines.push(String::new());
                }
            }
        }

        if !self.paths.is_empty() {
            lines.push("---------------------------".to_string());
            lines.push("          Paths".to_string());
            lines.push("---------------------------".to_string());
            lines.push(String::new());
            for p in &self.paths {
                lines.push("[path]".to_string());
                lines.push(p.kind.to_string());
                lines.push(format!("{:.3}", p.x));
                lines.push(format!("{:.3}", p.z));
                lines.push(format!("{:.3}", p.width));
                lines.push(p.dir.to_string());
                lines.push(String::new());
            }
        }

        let sep = if crlf { "\r\n" } else { "\n" };
        lines.join(sep)
    }

    /// Shift all profile points and height profiles by `(dx, dz)` (optionally also paths).
    pub fn shift_points(&mut self, dx: f64, dz: f64, include_paths: bool) {
        for prof in &mut self.profiles {
            for pt in &mut prof.points {
                pt.x += dx;
                pt.y += dz;
            }
        }
        for hp in &mut self.height_profiles {
            hp.x_start += dx;
            hp.x_end += dx;
            hp.h_start += dz;
            hp.h_end += dz;
        }
        if include_paths {
            for p in &mut self.paths {
                p.x += dx;
                p.z += dz;
            }
        }
    }

    /// Mirror all profile points and height profiles across the centerline (`X -> -X`).
    /// Pairs `(0,1), (2,3), ...` swap endpoints and negate X; when `keep_face_dir` is true,
    /// their U values swap as well so texture orientation is preserved.
    pub fn flip_profile(&mut self, keep_face_dir: bool, include_paths: bool) {
        for prof in &mut self.profiles {
            let count = prof.points.len();
            if count == 0 {
                continue;
            }
            if count == 1 {
                prof.points[0].x = -prof.points[0].x;
                if keep_face_dir {
                    prof.points[0].u = 1.0 - prof.points[0].u;
                }
            } else {
                let orig = prof.points.clone();
                let mut i = 0;
                while i < count {
                    if i + 1 < count {
                        let from = &orig[i];
                        let to = &orig[i + 1];
                        prof.points[i].x = -to.x;
                        prof.points[i + 1].x = -from.x;
                        prof.points[i].y = to.y;
                        prof.points[i + 1].y = from.y;
                        if keep_face_dir {
                            prof.points[i].u = to.u;
                            prof.points[i + 1].u = from.u;
                        } else {
                            prof.points[i].u = from.u;
                            prof.points[i + 1].u = to.u;
                        }
                        prof.points[i].v = to.v;
                        prof.points[i + 1].v = from.v;
                    } else {
                        prof.points[i].x = -prof.points[i].x;
                        if keep_face_dir {
                            prof.points[i].u = 1.0 - prof.points[i].u;
                        }
                    }
                    i += 2;
                }
            }
        }
        for hp in &mut self.height_profiles {
            let ns = -hp.x_end;
            let ne = -hp.x_start;
            hp.x_start = ns;
            hp.x_end = ne;
        }
        if include_paths {
            for p in &mut self.paths {
                p.x = -p.x;
            }
        }
    }

    /// Remap the `u` coordinates of profile `pi` linearly from its current `[min, max]` range
    /// onto `[u_min, u_max]`.
    pub fn remap_profile_u(&mut self, pi: usize, u_min: f64, u_max: f64) {
        let Some(prof) = self.profiles.get_mut(pi) else { return };
        if prof.points.is_empty() {
            return;
        }
        let orig_min = prof.points.iter().map(|p| p.u).fold(f64::INFINITY, f64::min);
        let orig_max = prof.points.iter().map(|p| p.u).fold(f64::NEG_INFINITY, f64::max);
        let range = orig_max - orig_min;
        if range.abs() < 1e-9 {
            let n = prof.points.len();
            for (k, pt) in prof.points.iter_mut().enumerate() {
                let t = if n > 1 { k as f64 / (n - 1) as f64 } else { 0.0 };
                pt.u = u_min + t * (u_max - u_min);
            }
        } else {
            for pt in &mut prof.points {
                let t = (pt.u - orig_min) / range;
                pt.u = u_min + t * (u_max - u_min);
            }
        }
    }

    /// Remove texture `idx` and keep profile `texture_id` indices valid.
    pub fn remove_texture(&mut self, idx: usize) {
        if idx >= self.textures.len() {
            return;
        }
        self.textures.remove(idx);
        for prof in &mut self.profiles {
            if prof.texture_id == idx {
                prof.texture_id = 0;
            } else if prof.texture_id > idx {
                prof.texture_id -= 1;
            }
        }
    }
}

/// Undo / redo history stack for [`SliDoc`].
#[derive(Default)]
pub struct SliHistory {
    stack: Vec<SliDoc>,
    index: usize,
}

impl SliHistory {
    const MAX: usize = 100;

    pub fn reset(&mut self, initial: SliDoc) {
        self.stack.clear();
        self.stack.push(initial);
        self.index = 0;
    }

    pub fn push(&mut self, doc: &SliDoc) {
        if self.stack.get(self.index) == Some(doc) {
            return;
        }
        self.stack.truncate(self.index + 1);
        self.stack.push(doc.clone());
        if self.stack.len() > Self::MAX {
            self.stack.remove(0);
        }
        self.index = self.stack.len() - 1;
    }

    pub fn can_undo(&self) -> bool {
        self.index > 0
    }

    pub fn can_redo(&self) -> bool {
        self.index + 1 < self.stack.len()
    }

    pub fn undo(&mut self) -> Option<SliDoc> {
        if !self.can_undo() {
            return None;
        }
        self.index -= 1;
        self.stack.get(self.index).cloned()
    }

    pub fn redo(&mut self) -> Option<SliDoc> {
        if !self.can_redo() {
            return None;
        }
        self.index += 1;
        self.stack.get(self.index).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[hightprofile]
-4.0
4.0
0.1
0.1

== 0 ==
[texture]
asphalt.png

[matl_alpha]
1

[patchwork_chain]
10
AABAAAAAA
11211114
10011111

[profile]
0

[profilepnt]
-3.5
0.1
0.005
0.2

[profilepnt]
3.5
0.1
0.995
0.2

[path]
0
1.75
0.1
3.5
0
";

    #[test]
    fn parses_and_roundtrips_sli() {
        let doc = SliDoc::parse(SAMPLE);
        assert_eq!(doc.height_profiles.len(), 1);
        assert_eq!(doc.height_profiles[0].x_start, -4.0);
        assert_eq!(doc.textures.len(), 1);
        assert_eq!(doc.textures[0].filename, "asphalt.png");
        assert_eq!(doc.textures[0].matl_alpha, 1);
        assert_eq!(doc.textures[0].patchwork.as_ref().unwrap().pattern, "AABAAAAAA");
        assert_eq!(doc.profiles.len(), 1);
        assert_eq!(doc.profiles[0].points.len(), 2);
        assert_eq!(doc.paths.len(), 1);
        assert_eq!(doc.paths[0].width, 3.5);

        let serialized = doc.to_sli(false);
        let reparsed = SliDoc::parse(&serialized);
        assert_eq!(doc, reparsed);
    }

    #[test]
    fn shift_and_flip_preserve_geometry_and_u_mapping() {
        let mut doc = SliDoc::parse(SAMPLE);
        doc.shift_points(1.0, 0.5, false);
        assert!((doc.profiles[0].points[0].x - -2.5).abs() < 1e-6);
        assert!((doc.profiles[0].points[0].y - 0.6).abs() < 1e-6);
        assert!((doc.height_profiles[0].x_start - -3.0).abs() < 1e-6);
        assert!((doc.height_profiles[0].h_start - 0.6).abs() < 1e-6);

        let mut flipped = SliDoc::parse(SAMPLE);
        flipped.flip_profile(true, false);
        assert!((flipped.profiles[0].points[0].x - -3.5).abs() < 1e-6);
        assert!((flipped.profiles[0].points[1].x - 3.5).abs() < 1e-6);
        assert!((flipped.profiles[0].points[0].u - 0.995).abs() < 1e-6);
        assert!((flipped.profiles[0].points[1].u - 0.005).abs() < 1e-6);
    }

    #[test]
    fn remap_profile_u_scales_linearly() {
        let mut doc = SliDoc::parse(SAMPLE);
        doc.remap_profile_u(0, 0.2, 0.8);
        assert!((doc.profiles[0].points[0].u - 0.2).abs() < 1e-6);
        assert!((doc.profiles[0].points[1].u - 0.8).abs() < 1e-6);
    }

    #[test]
    fn history_undo_redo_works() {
        let mut h = SliHistory::default();
        let d0 = SliDoc::parse(SAMPLE);
        h.reset(d0.clone());
        let mut d1 = d0.clone();
        d1.shift_points(2.0, 0.0, false);
        h.push(&d1);
        assert!(h.can_undo());
        assert!(!h.can_redo());
        assert_eq!(h.undo().unwrap(), d0);
        assert!(h.can_redo());
        assert_eq!(h.redo().unwrap(), d1);
    }
}
