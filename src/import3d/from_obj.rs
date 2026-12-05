//! Wavefront `.obj` (what Blender, SketchUp and most tools write) with its `.mtl` materials: a
//! piece for each object or group, colours, colour textures and normal maps, transparency,
//! and the vertex colours some tools write after a vertex's position.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{Vec2, Vec3};

use super::scene::{Kind, Mat, Piece, Scene, Texture};
use super::Progress;
use crate::i18n::tr;

/// A material of an `.mtl`.
#[derive(Clone, Debug)]
pub struct MtlMat {
    pub name: String,
    pub kd: [f32; 3],
    pub ks: [f32; 3],
    pub ns: f32,
    pub ke: [f32; 3],
    pub opacity: f32,
    pub map_kd: Option<String>,
    /// `map_d`: the transparency's picture (taken for the colour where no `map_Kd` is).
    pub map_d: Option<String>,
    pub map_bump: Option<String>,
}

impl MtlMat {
    fn new(name: &str) -> MtlMat {
        MtlMat { name: name.to_string(), kd: [0.8; 3], ks: [0.1; 3], ns: 10.0, ke: [0.0; 3], opacity: 1.0, map_kd: None, map_d: None, map_bump: None }
    }
}

/// A map statement's file name: what follows its options (`-s 1 1 1`, `-bm 0.5`, `-clamp on`
/// ...), spaces in the name kept.
fn map_file(rest: &str) -> String {
    // (how many values each option takes)
    let args = |o: &str| match o {
        "-s" | "-o" | "-t" => 3,
        "-mm" => 2,
        "-bm" | "-boost" | "-blendu" | "-blendv" | "-cc" | "-clamp" | "-imfchan" | "-texres" | "-type" => 1,
        _ => 0,
    };
    let words: Vec<&str> = rest.split_whitespace().collect();
    let mut i = 0;
    while i < words.len() && words[i].starts_with('-') && words[i].len() > 1 && words[i].as_bytes()[1].is_ascii_alphabetic() {
        let mut n = args(words[i]);
        i += 1;
        // (-s, -o and -t may have fewer values than three)
        while n > 0 && i < words.len() && (words[i].parse::<f32>().is_ok() || matches!(words[i], "on" | "off" | "r" | "g" | "b" | "m" | "l" | "z")) {
            i += 1;
            n -= 1;
        }
    }
    words[i.min(words.len())..].join(" ")
}

pub fn parse_mtl(text: &str) -> Vec<MtlMat> {
    let mut out: Vec<MtlMat> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let (word, rest) = l.split_once(char::is_whitespace).map(|(w, r)| (w, r.trim())).unwrap_or((l, ""));
        if word == "newmtl" {
            out.push(MtlMat::new(rest));
            continue;
        }
        let Some(e) = out.last_mut() else { continue };
        let nums: Vec<f32> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let rgb = |d: [f32; 3]| if nums.len() >= 3 { [nums[0], nums[1], nums[2]] } else if nums.len() == 1 { [nums[0]; 3] } else { d };
        match word {
            "Kd" => e.kd = rgb(e.kd),
            "Ks" => e.ks = rgb(e.ks),
            "Ke" => e.ke = rgb(e.ke),
            "Ns" => e.ns = nums.first().copied().unwrap_or(e.ns),
            "d" => e.opacity = nums.first().copied().unwrap_or(1.0),
            "Tr" => e.opacity = 1.0 - nums.first().copied().unwrap_or(0.0),
            "map_Kd" => e.map_kd = Some(map_file(rest)),
            "map_d" => e.map_d = Some(map_file(rest)),
            "map_Bump" | "map_bump" | "bump" | "norm" | "map_Kn" => e.map_bump = Some(map_file(rest)),
            _ => {}
        }
    }
    out
}

/// A file a model names, looked for as written, by its name alone, and in texture folders
/// beside it, in any of `dirs`; letters of any case (a Windows model's `Wall.PNG` is
/// `wall.png` on disk).
pub fn find_file(name: &str, dirs: &[&Path]) -> Option<PathBuf> {
    let name = name.trim().trim_matches('"').replace('\\', "/");
    if name.is_empty() {
        return None;
    }
    let file = Path::new(&name).file_name()?.to_string_lossy().to_string();
    let as_is = Path::new(&name);
    if as_is.is_absolute() && as_is.is_file() {
        return Some(as_is.to_path_buf());
    }
    for d in dirs {
        for cand in [d.join(&name), d.join(&file)] {
            if cand.is_file() {
                return Some(cand);
            }
        }
        for sub in ["", "texture", "textures", "tex", "maps", "images"] {
            let folder = if sub.is_empty() { d.to_path_buf() } else { match crate::import::existing_child(d, sub) { Some(f) => f, None => continue } };
            let Ok(rd) = std::fs::read_dir(&folder) else { continue };
            if let Some(f) = rd.flatten().map(|e| e.path()).find(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(&file)).unwrap_or(false)) {
                return Some(f);
            }
        }
    }
    None
}

/// Read the picture a material names (each file once).
pub fn texture(name: &str, dirs: &[&Path], cache: &mut HashMap<PathBuf, Option<Texture>>, warnings: &mut Vec<String>) -> Option<Texture> {
    let Some(f) = find_file(name, dirs) else {
        warnings.push(format!("{} {name}", tr("Texture not found:", "Текстура не найдена:")));
        return None;
    };
    cache
        .entry(f.clone())
        .or_insert_with(|| {
            let stem = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "texture".into());
            let t = crate::models::picture(None, Some(&f)).map(|img| Texture::new(Some(f.clone()), &stem, img));
            if t.is_none() {
                warnings.push(format!("{} {}", tr("The texture cannot be read:", "Текстура не читается:"), f.display()));
            }
            t
        })
        .clone()
}

pub fn load(path: &Path, progress: &Progress) -> anyhow::Result<Scene> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut scene = Scene::new(Kind::Model);
    let mut v: Vec<Vec3> = Vec::new();
    let mut vc: Vec<[f32; 4]> = Vec::new();
    let mut vt: Vec<Vec2> = Vec::new();
    let mut vn: Vec<Vec3> = Vec::new();
    let mut mtl: Vec<(MtlMat, PathBuf)> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    let mut current = String::from("default");
    // (each piece has its own vertices; a second group of a name goes on in the first)
    let mut index: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut piece: Option<usize> = None;
    let fix = |i: i64, n: usize| -> i64 { if i < 0 { n as i64 + i } else { i - 1 } };
    let total = text.len().max(1);
    let mut read = 0usize;
    let mut joined = String::new();
    for raw in text.lines() {
        read += raw.len() + 1;
        if read % (1 << 20) < raw.len() + 1 {
            progress.set(tr("Reading the model", "Чтение модели"), read as f32 / total as f32 * 0.8);
            if progress.cancelled() {
                anyhow::bail!("{}", tr("Cancelled", "Отменено"));
            }
        }
        // (a line ending in a backslash goes on in the next)
        if let Some(head) = raw.strip_suffix('\\') {
            joined.push_str(head);
            joined.push(' ');
            continue;
        }
        let line = if joined.is_empty() { raw.to_string() } else { std::mem::take(&mut joined) + raw };
        let line = line.trim();
        let (word, rest) = line.split_once(char::is_whitespace).map(|(w, r)| (w, r.trim())).unwrap_or((line, ""));
        let nums = || rest.split_whitespace().map(|x| x.parse::<f32>().unwrap_or(0.0));
        match word {
            "v" => {
                let p: Vec<f32> = nums().take(7).collect();
                if p.len() >= 3 {
                    v.push(Vec3::new(p[0], p[1], p[2]));
                    if p.len() >= 6 {
                        // (some write colours of 0..255)
                        let k = if p[3] > 1.0 || p[4] > 1.0 || p[5] > 1.0 { 1.0 / 255.0 } else { 1.0 };
                        vc.resize(v.len() - 1, [1.0; 4]);
                        vc.push([p[3] * k, p[4] * k, p[5] * k, 1.0]);
                    }
                }
            }
            "vt" => {
                let p: Vec<f32> = nums().take(2).collect();
                vt.push(Vec2::new(p.first().copied().unwrap_or(0.0), p.get(1).copied().unwrap_or(0.0)));
            }
            "vn" => {
                let p: Vec<f32> = nums().take(3).collect();
                if p.len() == 3 {
                    vn.push(Vec3::new(p[0], p[1], p[2]));
                }
            }
            "o" | "g" => {
                // (a group with no faces yet is renamed by the next name)
                match piece {
                    Some(i) if scene.pieces[i].tris.is_empty() => scene.pieces[i].name = rest.to_string(),
                    _ => {
                        index.clear();
                        scene.pieces.push(Piece { name: rest.to_string(), transform: glam::Mat4::IDENTITY, ..Default::default() });
                        piece = Some(scene.pieces.len() - 1);
                    }
                }
            }
            "mtllib" => {
                // (one name with spaces in it, or several names)
                let files: Vec<PathBuf> = match find_file(rest, &[dir]) {
                    Some(f) => vec![f],
                    None => rest.split_whitespace().filter_map(|n| find_file(n, &[dir])).collect(),
                };
                if files.is_empty() {
                    scene.warnings.push(format!("{} {rest}", tr("Materials file not found:", "Файл материалов не найден:")));
                }
                for f in files {
                    if let Ok(b) = std::fs::read(&f) {
                        let at = f.parent().unwrap_or(dir).to_path_buf();
                        mtl.extend(parse_mtl(&String::from_utf8_lossy(&b)).into_iter().map(|m| (m, at.clone())));
                    }
                }
            }
            "usemtl" => current = rest.to_string(),
            "f" => {
                let mat = match used.iter().position(|m| *m == current) {
                    Some(i) => i,
                    None => {
                        used.push(current.clone());
                        used.len() - 1
                    }
                } as u32;
                let pi = *piece.get_or_insert_with(|| {
                    index.clear();
                    scene.pieces.push(Piece { name: "model".into(), transform: glam::Mat4::IDENTITY, ..Default::default() });
                    scene.pieces.len() - 1
                });
                let p = &mut scene.pieces[pi];
                let mut poly: Vec<u32> = Vec::new();
                for c in rest.split_whitespace() {
                    let mut it = c.split('/');
                    let vi = it.next().and_then(|x| x.parse::<i64>().ok()).map(|i| fix(i, v.len())).unwrap_or(-1);
                    let ti = it.next().and_then(|x| x.parse::<i64>().ok()).map(|i| fix(i, vt.len())).unwrap_or(-1);
                    let ni = it.next().and_then(|x| x.parse::<i64>().ok()).map(|i| fix(i, vn.len())).unwrap_or(-1);
                    if vi < 0 || vi as usize >= v.len() {
                        continue;
                    }
                    let id = *index.entry((vi, ti, ni)).or_insert_with(|| {
                        p.positions.push(v[vi as usize]);
                        if !vn.is_empty() {
                            p.normals.push(if ni >= 0 { vn.get(ni as usize).copied().unwrap_or(Vec3::ZERO) } else { Vec3::ZERO });
                        }
                        if p.uvs.is_empty() {
                            p.uvs.push(Vec::new());
                        }
                        // (the .obj's v runs up the picture)
                        let t = if ti >= 0 { vt.get(ti as usize).copied().unwrap_or(Vec2::ZERO) } else { Vec2::ZERO };
                        p.uvs[0].push(Vec2::new(t.x, 1.0 - t.y));
                        if !vc.is_empty() {
                            p.colors.resize(p.positions.len() - 1, [1.0; 4]);
                            p.colors.push(vc.get(vi as usize).copied().unwrap_or([1.0; 4]));
                        }
                        (p.positions.len() - 1) as u32
                    });
                    poly.push(id);
                }
                for k in 1..poly.len().saturating_sub(1) {
                    p.tris.push([poly[0], poly[k], poly[k + 1]]);
                    p.tri_mat.push(mat);
                }
            }
            _ => {}
        }
    }
    scene.pieces.retain(|p| !p.tris.is_empty());
    if scene.pieces.is_empty() {
        anyhow::bail!("{}", tr("The .obj file has no faces", "В файле .obj нет полигонов"));
    }
    // (normals missing at some corners: none of the piece's are trusted)
    for p in &mut scene.pieces {
        if p.normals.contains(&Vec3::ZERO) {
            p.normals.clear();
        }
    }
    if used.is_empty() {
        used.push("default".into());
    }
    progress.set(tr("Reading the textures", "Чтение текстур"), 0.85);
    let mut cache = HashMap::new();
    for name in &used {
        let Some((m, at)) = mtl.iter().find(|(m, _)| m.name == *name) else {
            scene.mats.push(Mat { name: name.clone(), ..Default::default() });
            continue;
        };
        let dirs = [at.as_path(), dir];
        let base = m.map_kd.as_ref().or(m.map_d.as_ref()).and_then(|t| texture(t, &dirs, &mut cache, &mut scene.warnings));
        let mut base = base;
        // (a separate transparency picture goes into the colour texture's alpha)
        if let (Some(b), Some(d), true) = (&base, &m.map_d, m.map_kd.is_some())
            && let Some(mask) = texture(d, &dirs, &mut cache, &mut scene.warnings).filter(|mask| !mask.same(b))
        {
            let mut img = (*b.img).clone();
            let mask = image::imageops::resize(&*mask.img, img.width(), img.height(), image::imageops::FilterType::Triangle);
            for (c, o) in img.pixels_mut().zip(mask.pixels()) {
                c[3] = o[0];
            }
            base = Some(Texture::new(None, &b.stem, img));
        }
        let normal = m.map_bump.as_ref().and_then(|t| texture(t, &dirs, &mut cache, &mut scene.warnings)).map(|t| {
            let gl = t.file.as_ref().map(|f| f.to_string_lossy().to_lowercase().contains("gl")).unwrap_or(false);
            (t, gl)
        });
        let alpha = if m.opacity < 0.98 { Some(2) } else { None };
        scene.mats.push(Mat {
            name: m.name.clone(),
            color: [m.kd[0], m.kd[1], m.kd[2], m.opacity.clamp(0.0, 1.0)],
            base,
            normal,
            emissive: m.ke,
            specular: m.ks,
            power: m.ns.clamp(1.0, 200.0),
            alpha,
            ..Default::default()
        });
    }
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_options_and_spaces_in_names_are_read() {
        assert_eq!(map_file("-s 1 1 1 -o 0 0 my wall.png"), "my wall.png");
        assert_eq!(map_file("-bm 0.3 normal.png"), "normal.png");
        assert_eq!(map_file("-clamp on brick.jpg"), "brick.jpg");
        assert_eq!(map_file("plain.png"), "plain.png");
        let m = parse_mtl("newmtl glass\nKd 0.1 0.2 0.3\nd 0.4\nKs 1 1 1\nNs 80\nmap_Bump -bm 1 glass_n.png\n");
        assert_eq!(m[0].kd, [0.1, 0.2, 0.3]);
        assert_eq!((m[0].opacity, m[0].ns, m[0].map_bump.as_deref()), (0.4, 80.0, Some("glass_n.png")));
    }

    #[test]
    fn an_obj_finds_textures_beside_its_mtl_in_any_case_and_keeps_its_vertex_colours() {
        let dir = std::env::temp_dir().join(format!("om-obj3-{}", std::process::id()));
        let mats = dir.join("mats");
        std::fs::create_dir_all(mats.join("Textures")).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([9, 9, 9, 255])).save(mats.join("Textures").join("Wall.PNG")).unwrap();
        std::fs::write(mats.join("a b.mtl"), "newmtl w\nKd 1 1 1\nmap_Kd -s 2 2 1 wall.png\nnewmtl c\nKd 0.5 0.5 0.5\n").unwrap();
        std::fs::write(dir.join("m.obj"), "mtllib mats/a b.mtl\nv 0 0 0 1 0 0\nv 1 0 0 1 0 0\nv 1 1 0 0 0 255\nv 0 1 0 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\ng one\nusemtl w\nf 1/1 2/2 3/3 4/1\ng two\nusemtl c\nf -4 -3 -2\n").unwrap();
        let s = load(&dir.join("m.obj"), &Progress::default()).unwrap();
        assert_eq!(s.pieces.len(), 2);
        assert_eq!(s.pieces[0].tris.len(), 2);
        assert!(s.mats[0].base.as_ref().and_then(|t| t.file.as_ref()).is_some(), "{:?}", s.warnings);
        assert!(s.warnings.is_empty(), "{:?}", s.warnings);
        // (v flipped to run down; the colours of 0..255 brought to 0..1)
        assert_eq!(s.pieces[0].uvs[0][0], Vec2::new(0.0, 1.0));
        assert_eq!(s.pieces[1].colors[2], [0.0, 0.0, 1.0, 1.0]);
        assert!(s.has_colors());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
