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
    /// `[scaleTexByLength]`: stretch V across the whole spline length instead of per metre.
    pub scale_by_length: bool,
    pub patchwork: Option<PatchworkChain>,
}

impl Default for SliTexture {
    fn default() -> Self {
        Self { filename: "new_texture.png".to_string(), matl: None, matl_alpha: 0, scale_by_length: false, patchwork: None }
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
    pub friendly_name: Option<String>,
    pub half_cant_width: Option<f64>,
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
                "[friendlyname]" => {
                    if let Some(name) = next_val(&mut i) {
                        doc.friendly_name = Some(name.to_string());
                    }
                }
                "[halfcantwidth]" => {
                    doc.half_cant_width = Some(parse_f(next_val(&mut i), 0.0));
                }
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
                    doc.textures.push(SliTexture { filename, matl: None, matl_alpha: 0, scale_by_length: false, patchwork: None });
                }
                "[scaletexbylength]" => {
                    if let Some(t) = doc.textures.last_mut() {
                        t.scale_by_length = true;
                    }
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
        if let Some(name) = &self.friendly_name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                lines.push("[friendlyname]".to_string());
                lines.push(trimmed.to_string());
                lines.push(String::new());
            }
        }
        if let Some(hcw) = self.half_cant_width {
            lines.push("[halfcantwidth]".to_string());
            lines.push(format!("{hcw:.3}"));
            lines.push(String::new());
        }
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
                if tex.scale_by_length {
                    lines.push("[scaleTexByLength]".to_string());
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

    /// Lateral `[min_x, max_x]` extent across all profiles, height profiles, and paths.
    pub fn x_bounds(&self) -> Option<(f64, f64)> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for prof in &self.profiles {
            for pt in &prof.points {
                lo = lo.min(pt.x);
                hi = hi.max(pt.x);
            }
        }
        for hp in &self.height_profiles {
            lo = lo.min(hp.x_start).min(hp.x_end);
            hi = hi.max(hp.x_start).max(hp.x_end);
        }
        for p in &self.paths {
            lo = lo.min(p.x - p.width * 0.5);
            hi = hi.max(p.x + p.width * 0.5);
        }
        (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
    }

    /// Merge another `.sli` document into this one, shifting the imported geometry by `(dx, dz)`,
    /// deduplicating identical textures by filename, and remapping profile `texture_id` indices.
    /// Returns the index range of newly appended profiles.
    pub fn merge_from(&mut self, other: &SliDoc, dx: f64, dz: f64) -> std::ops::Range<usize> {
        let mut tex_map: Vec<usize> = Vec::with_capacity(other.textures.len());
        for t in &other.textures {
            if let Some(existing) = self.textures.iter().position(|e| {
                e.filename.eq_ignore_ascii_case(&t.filename)
                    && e.matl_alpha == t.matl_alpha
                    && e.scale_by_length == t.scale_by_length
                    && e.patchwork == t.patchwork
            }) {
                tex_map.push(existing);
            } else {
                let idx = self.textures.len();
                self.textures.push(t.clone());
                tex_map.push(idx);
            }
        }

        let start_prof = self.profiles.len();
        for prof in &other.profiles {
            let mut p = prof.clone();
            p.texture_id = tex_map.get(prof.texture_id).copied().unwrap_or(0);
            for pt in &mut p.points {
                pt.x += dx;
                pt.y += dz;
            }
            self.profiles.push(p);
        }
        let end_prof = self.profiles.len();

        for hp in &other.height_profiles {
            self.height_profiles.push(HeightProfile {
                x_start: hp.x_start + dx,
                x_end: hp.x_end + dx,
                h_start: hp.h_start + dz,
                h_end: hp.h_end + dz,
            });
        }

        for path in &other.paths {
            let mut p = path.clone();
            p.x += dx;
            p.z += dz;
            self.paths.push(p);
        }

        start_prof..end_prof
    }

    /// Relocate the spline's `(0, 0)` root origin to `(new_x, new_y)` by inversely shifting all
    /// profiles, height profiles, and paths.
    pub fn move_origin(&mut self, new_x: f64, new_y: f64) {
        self.shift_points(-new_x, -new_y, true);
    }

    /// Duplicate profile `pi` mirrored across `X = 0` (`X -> -X`), reversing point order so
    /// face winding stays consistent, and return the new profile index.
    pub fn mirror_copy_profile(&mut self, pi: usize, keep_face_dir: bool) -> Option<usize> {
        let orig = self.profiles.get(pi)?.clone();
        let mut pts = orig.points.clone();
        pts.reverse();
        for pt in &mut pts {
            pt.x = -pt.x;
        }
        if !keep_face_dir {
            let n = pts.len();
            for k in 0..n {
                pts[k].u = orig.points[k].u;
            }
        }
        self.profiles.push(SliProfile { texture_id: orig.texture_id, points: pts });
        Some(self.profiles.len() - 1)
    }

    /// Fit profile `pi`'s U coordinates proportionally along cross-section arc length into `[0, 1]`.
    pub fn fit_profile_u(&mut self, pi: usize) {
        let Some(prof) = self.profiles.get_mut(pi) else { return };
        let n = prof.points.len();
        if n < 2 {
            return;
        }
        let mut cum = vec![0.0_f64; n];
        for i in 1..n {
            let dx = prof.points[i].x - prof.points[i - 1].x;
            let dy = prof.points[i].y - prof.points[i - 1].y;
            cum[i] = cum[i - 1] + (dx * dx + dy * dy).sqrt();
        }
        let total = *cum.last().unwrap_or(&0.0);
        for (i, pt) in prof.points.iter_mut().enumerate() {
            pt.u = if total > 1e-6 { cum[i] / total } else { i as f64 / (n - 1) as f64 };
        }
    }

    /// Mirror profile `pi`'s U coordinates within its current `[min, max]` U span.
    pub fn mirror_profile_u(&mut self, pi: usize) {
        let Some(prof) = self.profiles.get_mut(pi) else { return };
        if prof.points.is_empty() {
            return;
        }
        let lo = prof.points.iter().map(|p| p.u).fold(f64::INFINITY, f64::min);
        let hi = prof.points.iter().map(|p| p.u).fold(f64::NEG_INFINITY, f64::max);
        for pt in &mut prof.points {
            pt.u = lo + hi - pt.u;
        }
    }

    /// Shift profile `pi`'s U coordinates by `du`.
    pub fn nudge_profile_u(&mut self, pi: usize, du: f64) {
        let Some(prof) = self.profiles.get_mut(pi) else { return };
        for pt in &mut prof.points {
            pt.u += du;
        }
    }

    /// Scale profile `pi`'s U span around its midpoint U by `factor`.
    pub fn scale_profile_u(&mut self, pi: usize, factor: f64) {
        if !(factor.is_finite() && factor > 1e-4) {
            return;
        }
        let Some(prof) = self.profiles.get_mut(pi) else { return };
        if prof.points.is_empty() {
            return;
        }
        let lo = prof.points.iter().map(|p| p.u).fold(f64::INFINITY, f64::min);
        let hi = prof.points.iter().map(|p| p.u).fold(f64::NEG_INFINITY, f64::max);
        let mid = 0.5 * (lo + hi);
        for pt in &mut prof.points {
            pt.u = mid + (pt.u - mid) * factor;
        }
    }

    /// Set longitudinal V scale across all points of profile `pi`.
    pub fn set_profile_v(&mut self, pi: usize, v: f64) {
        let Some(prof) = self.profiles.get_mut(pi) else { return };
        for pt in &mut prof.points {
            pt.v = v;
        }
    }

    /// Generate `[heightprofile]` segments from upward/horizontal profile spans (replacing current
    /// height profiles only if at least one horizontal span is found).
    pub fn generate_height_profiles_from_profiles(&mut self) -> usize {
        let mut out: Vec<HeightProfile> = Vec::new();
        for prof in &self.profiles {
            for w in prof.points.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                if (b.x - a.x).abs() < 0.02 {
                    continue; // skip vertical curb walls
                }
                let (xs, xe, hs, he) = if a.x <= b.x { (a.x, b.x, a.y, b.y) } else { (b.x, a.x, b.y, a.y) };
                out.push(HeightProfile { x_start: xs, x_end: xe, h_start: hs, h_end: he });
            }
        }
        out.sort_by(|a, b| a.x_start.total_cmp(&b.x_start));
        if !out.is_empty() {
            self.height_profiles = out;
        }
        self.height_profiles.len()
    }
}

/// Live 3D preview curve parameters (length, radius, start/end grade %, start/end cant degrees).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewCurve {
    pub length: f32,
    /// `0.0` = straight; positive turns right (+X), negative turns left (-X).
    pub radius: f32,
    /// Grade in percent (`rise / run * 100`).
    pub grade_start: f32,
    pub grade_end: f32,
    /// Banking / cant in degrees (positive lifts the right side).
    pub cant_start: f32,
    pub cant_end: f32,
}

impl Default for PreviewCurve {
    fn default() -> Self {
        Self { length: 20.0, radius: 0.0, grade_start: 0.0, grade_end: 0.0, cant_start: 0.0, cant_end: 0.0 }
    }
}

/// Local orthonormal frame along a [`PreviewCurve`] at longitudinal distance `s`.
#[derive(Debug, Clone, Copy)]
pub struct PreviewFrame {
    pub origin: glam::Vec3,
    pub right: glam::Vec3,
    pub up: glam::Vec3,
    pub forward: glam::Vec3,
}

impl PreviewFrame {
    /// Map a 2D spline cross-section point `(x, y)` into 3D world space at this frame.
    pub fn map(self, x: f32, y: f32) -> glam::Vec3 {
        self.origin + self.right * x + self.up * y
    }
}

impl PreviewCurve {
    /// Sample the 3D frame at `s` metres along the spline (`0..=self.length`), centered around
    /// `s = self.length * 0.5` so the preview stays centered in orbit view.
    pub fn frame_at(self, s: f32) -> PreviewFrame {
        let len = self.length.max(0.5);
        let t = (s / len).clamp(0.0, 1.0);
        let g0 = self.grade_start * 0.01;
        let g1 = self.grade_end * 0.01;
        // Quadratic vertical elevation matching OMSI's linear slope interpolation, centered at mid.
        let z_at = |u: f32| -> f32 { u * (g0 + 0.5 * (g1 - g0) * (u / len)) };
        let y_elev = z_at(s) - z_at(len * 0.5);
        let slope = g0 + (g1 - g0) * t;

        let (px, pz, fwd_xz, right_xz) = if self.radius.abs() >= 1.0 {
            let r = self.radius;
            let mid_ang = (len * 0.5) / r;
            let ang = (s - len * 0.5) / r;
            // Arc passing through (0, 0) at s = len/2 heading along +Z; center at (r, 0).
            let _ = mid_ang;
            let x = r * (1.0 - ang.cos());
            let z = r * ang.sin();
            let fwd = glam::Vec3::new(ang.sin(), 0.0, ang.cos()).normalize_or(glam::Vec3::Z);
            let right = glam::Vec3::new(ang.cos(), 0.0, -ang.sin()).normalize_or(glam::Vec3::X);
            (x, z, fwd, right)
        } else {
            (0.0, s - len * 0.5, glam::Vec3::Z, glam::Vec3::X)
        };

        let forward = (fwd_xz + glam::Vec3::Y * slope).normalize_or(glam::Vec3::Z);
        let base_up = forward.cross(right_xz).normalize_or(glam::Vec3::Y);
        let cant_rad = (self.cant_start + (self.cant_end - self.cant_start) * t).to_radians();
        let (sc, cc) = cant_rad.sin_cos();
        let right = (right_xz * cc + base_up * sc).normalize_or(glam::Vec3::X);
        let up = (base_up * cc - right_xz * sc).normalize_or(glam::Vec3::Y);
        PreviewFrame { origin: glam::Vec3::new(px, y_elev, pz), right, up, forward }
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

    #[test]
    fn merge_deduplicates_textures_and_offsets_geometry() {
        let mut base = SliDoc::parse(SAMPLE);
        let extra = SliDoc::parse(
            "[texture]\nasphalt.png\n[matl_alpha]\n1\n[patchwork_chain]\n10\nAABAAAAAA\n11211114\n10011111\n\
             [texture]\nsidewalk.png\n\
             [profile]\n0\n[profilepnt]\n0\n0.1\n0\n0.2\n[profilepnt]\n1\n0.1\n1\n0.2\n\
             [profile]\n1\n[profilepnt]\n1\n0.2\n0\n0.2\n[profilepnt]\n3\n0.2\n1\n0.2\n\
             [path]\n1\n2.0\n0.2\n2.0\n2\n",
        );
        let added = base.merge_from(&extra, 3.5, 0.0);
        assert_eq!(added, 1..3);
        // asphalt.png deduplicated -> only 2 textures total
        assert_eq!(base.textures.len(), 2);
        assert_eq!(base.profiles[1].texture_id, 0);
        assert_eq!(base.profiles[2].texture_id, 1);
        assert!((base.profiles[1].points[0].x - 3.5).abs() < 1e-6);
        assert!((base.profiles[2].points[1].x - 6.5).abs() < 1e-6);
        assert_eq!(base.paths.len(), 2);
        assert!((base.paths[1].x - 5.5).abs() < 1e-6);
    }

    #[test]
    fn move_origin_and_uv_tools_and_height_autogen() {
        let mut doc = SliDoc::parse(SAMPLE);
        doc.move_origin(1.5, 0.1);
        assert!((doc.profiles[0].points[0].x - -5.0).abs() < 1e-6);
        assert!((doc.profiles[0].points[0].y - 0.0).abs() < 1e-6);
        assert!((doc.paths[0].x - 0.25).abs() < 1e-6);

        doc.fit_profile_u(0);
        assert!((doc.profiles[0].points[0].u - 0.0).abs() < 1e-6);
        assert!((doc.profiles[0].points[1].u - 1.0).abs() < 1e-6);

        doc.mirror_profile_u(0);
        assert!((doc.profiles[0].points[0].u - 1.0).abs() < 1e-6);
        assert!((doc.profiles[0].points[1].u - 0.0).abs() < 1e-6);

        doc.nudge_profile_u(0, 0.1);
        assert!((doc.profiles[0].points[0].u - 1.1).abs() < 1e-6);
        assert!((doc.profiles[0].points[1].u - 0.1).abs() < 1e-6);

        doc.scale_profile_u(0, 0.5);
        assert!((doc.profiles[0].points[0].u - 0.85).abs() < 1e-6);
        assert!((doc.profiles[0].points[1].u - 0.35).abs() < 1e-6);

        let mir = doc.mirror_copy_profile(0, true).unwrap();
        assert_eq!(mir, 1);
        assert!((doc.profiles[1].points[0].x - -doc.profiles[0].points[1].x).abs() < 1e-6);

        doc.height_profiles.clear();
        let n = doc.generate_height_profiles_from_profiles();
        assert_eq!(n, 2);
    }

    #[test]
    fn scale_tex_by_length_and_friendly_name_roundtrip() {
        let src = "[friendlyname]\nHK Highway\n[halfcantwidth]\n3.5\n[texture]\nroad.png\n[scaleTexByLength]\n[profile]\n0\n[profilepnt]\n-2\n0\n0\n1\n[profilepnt]\n2\n0\n1\n1\n";
        let doc = SliDoc::parse(src);
        assert_eq!(doc.friendly_name.as_deref(), Some("HK Highway"));
        assert_eq!(doc.half_cant_width, Some(3.5));
        assert!(doc.textures[0].scale_by_length);
        let out = doc.to_sli(false);
        assert!(out.contains("[scaleTexByLength]"));
        assert!(out.contains("[friendlyname]"));
        assert_eq!(SliDoc::parse(&out), doc);
    }

    #[test]
    fn preview_curve_bends_grades_and_cants() {
        let curve = PreviewCurve { length: 20.0, radius: 50.0, grade_start: 5.0, grade_end: 5.0, cant_start: 10.0, cant_end: 10.0 };
        let f0 = curve.frame_at(0.0);
        let f_mid = curve.frame_at(10.0);
        let f1 = curve.frame_at(20.0);
        assert!(f_mid.origin.length() < 1e-4, "midpoint centered at origin");
        assert!(f1.origin.y > f0.origin.y + 0.9, "positive grade rises");
        assert!(f0.origin.x > 0.5 && f1.origin.x > 0.5, "positive radius bends toward +X");
        assert!(f_mid.right.y > 0.1, "positive cant tilts right vector up");
    }
}
