//! A spline's `.sli` file as OMSI 2 reads it (unit `mc_splines`), kept whole for the spline
//! editor (`src/ui_spline/`).
//!
//! Every block the game reads is a value to edit: `[texture]` with what follows it
//! (`[matl_alpha]`, `[scaleTexByLength]`, `[patchwork_chain]`), `[profile]` with its
//! `[profilepnt]`s, `[path]` / `[path_2]`, `[heightprofile]`, `[rail_enh]`, `[third_rail]`,
//! `[terrainholeprofile]` with its points, `[length]`, `[halfcantwidth]` and `[onlyeditor]`.
//! Everything else (the comments that name the parts, help texts, keywords the game does
//! not know) stays where it stood, and a block nobody changed is written back line for line;
//! a file nothing was changed in is written back byte for byte.

pub mod edit;
#[cfg(test)]
mod tests;

use std::sync::Arc;

/// A point of a drawn profile: `x` metres to the right of the spline, `h` up, the
/// texture's `u` across and `v` per metre along (OMSI's fourth value).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pnt {
    pub x: f64,
    pub h: f64,
    pub u: f64,
    pub v: f64,
}

/// `[profile]`: a strip of faces drawn with one texture, point to point (each pair of
/// neighbouring points is one face along the whole spline).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub tex: usize,
    pub pts: Vec<Pnt>,
}

/// `[patchwork_chain]` after a texture: the picture cut lengthwise into parts laid in a
/// random order (see `omsi_scenery::sli::PatchworkChain`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Patchwork {
    pub len: f64,
    pub chain: String,
    pub weights: String,
    pub invertable: String,
}

impl Patchwork {
    /// Whether OMSI takes it: one weight and one 0/1 per transition of the chain.
    pub fn valid(&self) -> bool {
        let n = self.chain.chars().count();
        n >= 2 && self.weights.chars().count() + 1 == n && self.invertable.chars().count() + 1 == n && self.invertable.chars().all(|c| c == '0' || c == '1')
    }
}

/// `[texture]` and the blocks that belong to it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Texture {
    pub file: String,
    /// `[matl_alpha]`: 0 opaque, 1 cut out (alpha test), 2 see-through (blended). None: not
    /// written (opaque).
    pub alpha: Option<i32>,
    /// `[scaleTexByLength]`: v runs over the whole spline, however long, not per metre.
    pub by_length: bool,
    pub patchwork: Option<Patchwork>,
}

impl Texture {
    pub fn new(file: &str) -> Texture {
        Texture { file: file.to_string(), ..Default::default() }
    }
    /// The file's name without its folders.
    pub fn name(&self) -> &str {
        self.file.rsplit(['\\', '/']).next().unwrap_or(&self.file)
    }
}

/// `[path]` (`[path_2]` when `extra` is given): a lane along the whole spline.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Path {
    /// 0 street, 1 footway, 2 rail.
    pub kind: i32,
    pub x: f64,
    pub h: f64,
    pub width: f64,
    /// 0 along the spline, 1 against it, 2 both ways.
    pub dir: i32,
    /// `[path_2]`'s sixth value.
    pub extra: Option<f64>,
}

/// `[heightprofile]`: where vehicles and people stand, from `x0` (height `h0`) to `x1`
/// (height `h1`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Height {
    pub x0: f64,
    pub x1: f64,
    pub h0: f64,
    pub h1: f64,
}

/// `[rail_enh]` (8 values) or `[third_rail]` (6), kept as numbers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rail {
    pub third: bool,
    pub vals: Vec<f64>,
}

/// `[terrainholeprofile]` with its points (x, height, how far past the spline's ends).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hole {
    pub pts: Vec<[f64; 3]>,
}

/// `[length]`, `[halfcantwidth]`, `[onlyeditor]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Setting {
    Length(f64),
    HalfCant(f64),
    OnlyEditor,
}

/// Where a block came from: its place in the file, the lines it was written as (the
/// comments before it included) and its value as read, to know whether it changed.
#[derive(Debug, Clone, PartialEq)]
struct Src<T> {
    pos: usize,
    /// Free text before the block (a comment naming it, blank lines).
    lead: Vec<String>,
    /// The block and what belongs to it, as written.
    body: Vec<String>,
    /// Free text among its own lines (kept when the block is written anew).
    inner: Vec<String>,
    was: T,
    /// Part of it was written elsewhere in the file (a `[profilepnt]` after a path): never
    /// written back as it was.
    scattered: bool,
}

/// A block of the file: its value, and where it came from (None: new).
#[derive(Debug, Clone, PartialEq)]
pub struct El<T> {
    pub v: T,
    src: Option<Src<T>>,
}

impl<T> El<T> {
    pub fn new(v: T) -> El<T> {
        El { v, src: None }
    }
    /// The comment written just before the block, if it says something ("Left kerb:").
    pub fn label(&self) -> Option<&str> {
        let lead = &self.src.as_ref()?.lead;
        let l = lead.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty())?;
        let l = l.trim_matches(|c: char| c == '-' || c == '=' || c == '/' || c == '#' || c == ':' || c.is_whitespace());
        (!l.is_empty() && l.len() <= 60).then_some(l)
    }
    /// A copy that is a new block (duplicating: the copy has no place in the file yet).
    pub fn fresh(&self) -> El<T>
    where
        T: Clone,
    {
        El::new(self.v.clone())
    }
}

impl<T> std::ops::Deref for El<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.v
    }
}

impl<T> std::ops::DerefMut for El<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.v
    }
}

/// How the file was written, so that it is written back the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    /// Windows-1252, as OMSI writes.
    #[default]
    Ansi,
    Utf8Bom,
    Utf16Le,
}

/// The file as read, to write back byte for byte when nothing changed.
#[derive(Debug, Clone)]
struct Pristine(Arc<(Sli, Vec<u8>)>);

impl PartialEq for Pristine {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A whole `.sli` file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sli {
    pub textures: Vec<El<Texture>>,
    pub profiles: Vec<El<Profile>>,
    pub paths: Vec<El<Path>>,
    pub heights: Vec<El<Height>>,
    pub rails: Vec<El<Rail>>,
    pub holes: Vec<El<Hole>>,
    pub settings: Vec<El<Setting>>,
    /// Free text after the last block.
    tail: Vec<String>,
    crlf: bool,
    final_newline: bool,
    pub encoding: Encoding,
    /// How many blocks the file had.
    blocks: usize,
    pristine: Option<Pristine>,
}

/// The blocks a file is made of, in the order they are written when new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Setting,
    Height,
    Texture,
    Profile,
    Path,
    Rail,
    Hole,
}

/// A number as the file gets it: as short as it reads back the same, never in exponent form.
pub fn num(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    let s = format!("{v}");
    if s.contains('e') || s.len() > 14 {
        let s = format!("{v:.6}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".to_string() } else { s.to_string() }
    } else {
        s
    }
}

impl Sli {
    /// Read a file's bytes (Windows-1252, UTF-8 with a mark or UTF-16).
    pub fn from_bytes(bytes: &[u8]) -> Sli {
        let encoding = if bytes.starts_with(&[0xFF, 0xFE]) {
            Encoding::Utf16Le
        } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            Encoding::Utf8Bom
        } else {
            Encoding::Ansi
        };
        let mut s = Sli::parse(&omsi_cfg::decode_text(bytes));
        s.encoding = encoding;
        s.pristine = Some(Pristine(Arc::new((s.clone(), bytes.to_vec()))));
        s
    }

    /// Read a file's text the way OMSI does: a keyword is a whole line spelled as the game
    /// spells it, the lines after it are its values whatever they say, and a block that
    /// belongs to another (a texture's alpha, a profile's point) goes to the last one begun.
    pub fn parse(text: &str) -> Sli {
        let crlf = text.contains("\r\n");
        let final_newline = text.ends_with('\n') || text.ends_with('\r');
        let mut lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
        if final_newline {
            lines.pop();
        }
        let mut s = Sli { crlf, final_newline, ..Default::default() };
        // the block being read and the free text since the last one
        let mut text: Vec<String> = Vec::new();
        let mut cur: Option<Kind> = None;
        let mut pos = 0usize;
        let mut i = 0usize;
        let n = lines.len();
        let keyword = |l: &str| omsi_cfg::keyword_of(l).map(|k| k.to_ascii_lowercase());
        while i < n {
            let line = &lines[i];
            let Some(k) = keyword(line) else {
                text.push(line.clone());
                i += 1;
                continue;
            };
            let take = |i: &mut usize, count: usize| -> Vec<String> {
                let mut v = Vec::with_capacity(count + 1);
                v.push(lines[*i].clone());
                for j in 0..count {
                    v.push(lines.get(*i + 1 + j).cloned().unwrap_or_default());
                }
                *i += 1 + count;
                v
            };
            let f = |l: &Vec<String>, j: usize| omsi_cfg::number::parse_f64(l.get(j).map(String::as_str).unwrap_or(""));
            let int = |l: &Vec<String>, j: usize| omsi_cfg::number::parse_i32(l.get(j).map(String::as_str).unwrap_or(""));
            macro_rules! begin {
                ($vec:expr, $kind:expr, $count:expr, $val:expr) => {{
                    let body = take(&mut i, $count);
                    let v = $val(&body);
                    $vec.push(El { v: v.clone(), src: Some(Src { pos, lead: std::mem::take(&mut text), body, inner: Vec::new(), was: v, scattered: false }) });
                    pos += 1;
                    cur = Some($kind);
                }};
            }
            match k.as_str() {
                "texture" => begin!(s.textures, Kind::Texture, 1, |b: &Vec<String>| Texture::new(b[1].trim_end())),
                "profile" => begin!(s.profiles, Kind::Profile, 1, |b: &Vec<String>| Profile { tex: int(b, 1).max(0) as usize, pts: Vec::new() }),
                "path" => begin!(s.paths, Kind::Path, 5, |b: &Vec<String>| Path { kind: int(b, 1), x: f(b, 2), h: f(b, 3), width: f(b, 4), dir: int(b, 5), extra: None }),
                "path_2" => begin!(s.paths, Kind::Path, 6, |b: &Vec<String>| Path { kind: int(b, 1), x: f(b, 2), h: f(b, 3), width: f(b, 4), dir: int(b, 5), extra: Some(f(b, 6)) }),
                "heightprofile" => begin!(s.heights, Kind::Height, 4, |b: &Vec<String>| Height { x0: f(b, 1), x1: f(b, 2), h0: f(b, 3), h1: f(b, 4) }),
                "rail_enh" => begin!(s.rails, Kind::Rail, 8, |b: &Vec<String>| Rail { third: false, vals: (1..=8).map(|j| f(b, j)).collect() }),
                "third_rail" => begin!(s.rails, Kind::Rail, 6, |b: &Vec<String>| Rail { third: true, vals: (1..=6).map(|j| f(b, j)).collect() }),
                "terrainholeprofile" => begin!(s.holes, Kind::Hole, 0, |_: &Vec<String>| Hole::default()),
                "length" => begin!(s.settings, Kind::Setting, 1, |b: &Vec<String>| Setting::Length(f(b, 1))),
                "halfcantwidth" => begin!(s.settings, Kind::Setting, 1, |b: &Vec<String>| Setting::HalfCant(f(b, 1))),
                "onlyeditor" => begin!(s.settings, Kind::Setting, 0, |_: &Vec<String>| Setting::OnlyEditor),
                "matl_alpha" | "scaletexbylength" | "patchwork_chain" | "profilepnt" | "terrainholeprofilepnt" => {
                    let count = match k.as_str() {
                        "matl_alpha" => 1,
                        "scaletexbylength" => 0,
                        "patchwork_chain" => 4,
                        "profilepnt" => 4,
                        _ => 3,
                    };
                    let owner = match k.as_str() {
                        "profilepnt" => Kind::Profile,
                        "terrainholeprofilepnt" => Kind::Hole,
                        _ => Kind::Texture,
                    };
                    let body = take(&mut i, count);
                    let has_owner = match owner {
                        Kind::Profile => !s.profiles.is_empty(),
                        Kind::Hole => !s.holes.is_empty(),
                        _ => !s.textures.is_empty(),
                    };
                    if !has_owner {
                        // (none begun: the game drops it; it stays as text)
                        text.extend(body);
                        continue;
                    }
                    // (the text since the owner's own lines is part of the owner when the
                    // block follows it, else it stays where it is and the owner is written anew)
                    let here = cur == Some(owner);
                    macro_rules! attach {
                        ($el:expr, $apply:expr) => {{
                            let el = $el;
                            $apply(&mut el.v, &body);
                            let src = el.src.as_mut().unwrap();
                            src.was = el.v.clone();
                            if here {
                                src.inner.extend(text.iter().cloned());
                                src.body.append(&mut text);
                                src.body.extend(body.iter().cloned());
                            } else {
                                // (its lines are left out of the block they stand in: the
                                // owner is always written anew with the value)
                                src.scattered = true;
                            }
                        }};
                    }
                    match k.as_str() {
                        "profilepnt" => attach!(s.profiles.last_mut().unwrap(), |p: &mut Profile, b: &Vec<String>| p.pts.push(Pnt { x: f(b, 1), h: f(b, 2), u: f(b, 3), v: f(b, 4) })),
                        "terrainholeprofilepnt" => attach!(s.holes.last_mut().unwrap(), |p: &mut Hole, b: &Vec<String>| p.pts.push([f(b, 1), f(b, 2), f(b, 3)])),
                        "matl_alpha" => attach!(s.textures.last_mut().unwrap(), |t: &mut Texture, b: &Vec<String>| t.alpha = Some(int(b, 1))),
                        "scaletexbylength" => attach!(s.textures.last_mut().unwrap(), |t: &mut Texture, _: &Vec<String>| t.by_length = true),
                        _ => attach!(s.textures.last_mut().unwrap(), |t: &mut Texture, b: &Vec<String>| t.patchwork = Some(Patchwork { len: f(b, 1), chain: b[2].trim().to_string(), weights: b[3].trim().to_string(), invertable: b[4].trim().to_string() })),
                    }
                }
                _ => {
                    // (a keyword the spline unit does not read: text, with its lines)
                    text.push(line.clone());
                    i += 1;
                }
            }
        }
        s.tail = text;
        s.blocks = pos;
        s
    }

    pub fn half_cant(&self) -> Option<f64> {
        self.settings.iter().rev().find_map(|s| if let Setting::HalfCant(v) = s.v { Some(v) } else { None })
    }

    pub fn length(&self) -> Option<f64> {
        self.settings.iter().rev().find_map(|s| if let Setting::Length(v) = s.v { Some(v) } else { None })
    }

    pub fn only_editor(&self) -> bool {
        self.settings.iter().any(|s| s.v == Setting::OnlyEditor)
    }

    /// Set (Some) or take away (None) `[halfcantwidth]` or `[length]`.
    pub fn set_setting(&mut self, half_cant: bool, v: Option<f64>) {
        let is = |s: &Setting| matches!((half_cant, s), (true, Setting::HalfCant(_)) | (false, Setting::Length(_)));
        match v {
            None => self.settings.retain(|s| !is(&s.v)),
            Some(v) => {
                let new = if half_cant { Setting::HalfCant(v) } else { Setting::Length(v) };
                match self.settings.iter_mut().rev().find(|s| is(&s.v)) {
                    Some(s) => s.v = new,
                    None => self.settings.push(El::new(new)),
                }
            }
        }
    }

    pub fn set_only_editor(&mut self, on: bool) {
        if on && !self.only_editor() {
            self.settings.push(El::new(Setting::OnlyEditor));
        } else if !on {
            self.settings.retain(|s| s.v != Setting::OnlyEditor);
        }
    }

    /// Whether this is the file as read, every block where and as it was.
    pub fn untouched(&self) -> bool {
        let Some(Pristine(p)) = &self.pristine else { return false };
        let orig = &p.0;
        orig.textures == self.textures
            && orig.profiles == self.profiles
            && orig.paths == self.paths
            && orig.heights == self.heights
            && orig.rails == self.rails
            && orig.holes == self.holes
            && orig.settings == self.settings
            && orig.tail == self.tail
    }

    /// The file's text: unchanged blocks as they were written, changed and new ones anew.
    pub fn to_text(&self) -> String {
        // every block with the place it goes: its own if that keeps its kind in order, else
        // just after the one before it of its kind (a new one, or one moved past others)
        let mut out: Vec<(f64, Kind, usize, Vec<String>)> = Vec::new();
        fn place<T: PartialEq + Clone>(out: &mut Vec<(f64, Kind, usize, Vec<String>)>, kind: Kind, els: &[El<T>], end: f64, write: &dyn Fn(&T) -> Vec<String>) {
            let mut last = f64::NEG_INFINITY;
            for (k, e) in els.iter().enumerate() {
                let own = e.src.as_ref().map(|s| s.pos as f64).filter(|p| *p > last);
                // (a new one after its predecessor; the first one new goes where its kind ends)
                let at = own.unwrap_or(if last.is_finite() { last + 1e-3 } else { end + 1e-3 * (k as f64 + 1.0) });
                last = at;
                let lines = match &e.src {
                    Some(s) if s.was == e.v && !s.scattered && own.is_some() => s.lead.iter().chain(&s.body).cloned().collect(),
                    Some(s) => {
                        let mut l = s.lead.clone();
                        l.extend(write(&e.v));
                        l.extend(s.inner.iter().cloned());
                        l
                    }
                    None => {
                        let mut l = write(&e.v);
                        l.push(String::new());
                        l
                    }
                };
                out.push((at, kind, k, lines));
            }
        }
        // (where a kind's new blocks go: after its own last block and those of the kinds
        // written before it)
        fn last<T>(els: &[El<T>]) -> Option<usize> {
            els.iter().filter_map(|e| e.src.as_ref().map(|s| s.pos)).max()
        }
        let ends = [last(&self.settings), last(&self.heights), last(&self.textures), last(&self.profiles), last(&self.paths), last(&self.rails), last(&self.holes)];
        let end = |k: usize| ends[..=k].iter().flatten().max().map(|p| *p as f64).unwrap_or(-1.0);
        place(&mut out, Kind::Setting, &self.settings, end(0), &write_setting);
        place(&mut out, Kind::Height, &self.heights, end(1), &write_height);
        place(&mut out, Kind::Texture, &self.textures, end(2), &write_texture);
        place(&mut out, Kind::Profile, &self.profiles, end(3), &write_profile);
        place(&mut out, Kind::Path, &self.paths, end(4), &write_path);
        place(&mut out, Kind::Rail, &self.rails, end(5), &write_rail);
        place(&mut out, Kind::Hole, &self.holes, end(6), &write_hole);
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut lines: Vec<String> = Vec::new();
        if self.blocks == 0 && self.tail.is_empty() {
            lines.push("File made with openMapper's spline editor".to_string());
            lines.push(String::new());
        }
        for (_, _, _, l) in out {
            lines.extend(l);
        }
        lines.extend(self.tail.iter().cloned());
        let nl = if self.crlf { "\r\n" } else { "\n" };
        let mut text = lines.join(nl);
        if self.final_newline {
            text.push_str(nl);
        }
        text
    }

    /// The file's bytes, in the encoding it was read in (the very bytes read when nothing
    /// changed).
    pub fn to_bytes(&self) -> Vec<u8> {
        if self.untouched() && let Some(Pristine(p)) = &self.pristine {
            return p.1.clone();
        }
        let text = self.to_text();
        match self.encoding {
            Encoding::Ansi => omsi_cfg::encode_text(&text),
            Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
            Encoding::Utf16Le => {
                let mut b = vec![0xFF, 0xFE];
                for u in text.encode_utf16() {
                    b.extend(u.to_le_bytes());
                }
                b
            }
        }
    }

    /// A spline made anew: one texture, one face 3 m wide, a lane on it.
    pub fn starter() -> Sli {
        let mut s = Sli { crlf: true, final_newline: true, ..Default::default() };
        s.textures.push(El::new(Texture::new("str_asphalt.bmp")));
        s.profiles.push(El::new(Profile { tex: 0, pts: vec![Pnt { x: -1.5, h: 0.0, u: 0.0, v: 0.2 }, Pnt { x: 1.5, h: 0.0, u: 1.0, v: 0.2 }] }));
        s.heights.push(El::new(Height { x0: -1.5, x1: 1.5, h0: 0.0, h1: 0.0 }));
        s.paths.push(El::new(Path { kind: 0, x: 0.0, h: 0.0, width: 3.0, dir: 0, extra: None }));
        s
    }
}

fn write_setting(s: &Setting) -> Vec<String> {
    match s {
        Setting::Length(v) => vec!["[length]".into(), num(*v)],
        Setting::HalfCant(v) => vec!["[halfcantwidth]".into(), num(*v)],
        Setting::OnlyEditor => vec!["[onlyeditor]".into()],
    }
}

fn write_height(h: &Height) -> Vec<String> {
    vec!["[heightprofile]".into(), num(h.x0), num(h.x1), num(h.h0), num(h.h1)]
}

fn write_texture(t: &Texture) -> Vec<String> {
    let mut l = vec!["[texture]".to_string(), t.file.clone()];
    if let Some(a) = t.alpha {
        l.extend([String::new(), "[matl_alpha]".into(), a.to_string()]);
    }
    if t.by_length {
        l.extend([String::new(), "[scaleTexByLength]".into()]);
    }
    if let Some(p) = &t.patchwork {
        l.extend([String::new(), "[patchwork_chain]".into(), num(p.len), p.chain.clone(), p.weights.clone(), p.invertable.clone()]);
    }
    l
}

fn write_profile(p: &Profile) -> Vec<String> {
    let mut l = vec!["[profile]".to_string(), p.tex.to_string()];
    for q in &p.pts {
        l.extend([String::new(), "[profilepnt]".into(), num(q.x), num(q.h), num(q.u), num(q.v)]);
    }
    l
}

fn write_path(p: &Path) -> Vec<String> {
    let mut l = vec![if p.extra.is_some() { "[path_2]" } else { "[path]" }.to_string(), p.kind.to_string(), num(p.x), num(p.h), num(p.width), p.dir.to_string()];
    if let Some(e) = p.extra {
        l.push(num(e));
    }
    l
}

fn write_rail(r: &Rail) -> Vec<String> {
    let mut l = vec![if r.third { "[third_rail]" } else { "[rail_enh]" }.to_string()];
    l.extend(r.vals.iter().map(|v| num(*v)));
    l
}

fn write_hole(h: &Hole) -> Vec<String> {
    let mut l = vec!["[terrainholeprofile]".to_string()];
    for p in &h.pts {
        l.extend([String::new(), "[terrainholeprofilepnt]".into(), num(p[0]), num(p[1]), num(p[2])]);
    }
    l
}
