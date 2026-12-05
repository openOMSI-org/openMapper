//! PLY, ASCII and binary (3D scans, photogrammetry, MeshLab): positions, normals, texture
//! coordinates and the vertex colours scans are painted with.

use std::path::Path;

use glam::{Vec2, Vec3};

use super::scene::{Kind, Mat, Piece, Scene};
use super::Progress;
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq)]
enum Ty {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Ty {
    fn of(s: &str) -> Option<Ty> {
        Some(match s {
            "char" | "int8" => Ty::I8,
            "uchar" | "uint8" => Ty::U8,
            "short" | "int16" => Ty::I16,
            "ushort" | "uint16" => Ty::U16,
            "int" | "int32" => Ty::I32,
            "uint" | "uint32" => Ty::U32,
            "float" | "float32" => Ty::F32,
            "double" | "float64" => Ty::F64,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Ty::I8 | Ty::U8 => 1,
            Ty::I16 | Ty::U16 => 2,
            Ty::I32 | Ty::U32 | Ty::F32 => 4,
            Ty::F64 => 8,
        }
    }
}

struct Prop {
    name: String,
    ty: Ty,
    /// A list's count type.
    list: Option<Ty>,
}

struct Element {
    name: String,
    count: usize,
    props: Vec<Prop>,
}

/// The values of a file's body, read one after another.
enum Reader<'a> {
    Ascii(std::str::SplitAsciiWhitespace<'a>),
    Binary { b: &'a [u8], at: usize, big: bool },
}

impl Reader<'_> {
    fn next(&mut self, ty: Ty) -> anyhow::Result<f64> {
        match self {
            Reader::Ascii(it) => Ok(it.next().ok_or_else(|| anyhow::anyhow!("PLY: the file ends early"))?.parse::<f64>()?),
            Reader::Binary { b, at, big } => {
                let n = ty.size();
                let s = b.get(*at..*at + n).ok_or_else(|| anyhow::anyhow!("PLY: the file ends early"))?;
                *at += n;
                let mut a = [0u8; 8];
                a[..n].copy_from_slice(s);
                if *big {
                    a[..n].reverse();
                }
                Ok(match ty {
                    Ty::I8 => a[0] as i8 as f64,
                    Ty::U8 => a[0] as f64,
                    Ty::I16 => i16::from_le_bytes([a[0], a[1]]) as f64,
                    Ty::U16 => u16::from_le_bytes([a[0], a[1]]) as f64,
                    Ty::I32 => i32::from_le_bytes([a[0], a[1], a[2], a[3]]) as f64,
                    Ty::U32 => u32::from_le_bytes([a[0], a[1], a[2], a[3]]) as f64,
                    Ty::F32 => f32::from_le_bytes([a[0], a[1], a[2], a[3]]) as f64,
                    Ty::F64 => f64::from_le_bytes(a),
                })
            }
        }
    }
}

pub fn load(path: &Path, progress: &Progress) -> anyhow::Result<Scene> {
    let bytes = std::fs::read(path)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
    parse(&bytes, &stem, progress)
}

pub fn parse(bytes: &[u8], stem: &str, progress: &Progress) -> anyhow::Result<Scene> {
    let bad = || anyhow::anyhow!("{}", tr("This is not a PLY file", "Это не файл PLY"));
    let end = bytes.windows(10).position(|w| w == b"end_header").ok_or_else(bad)?;
    let head = String::from_utf8_lossy(&bytes[..end]).to_string();
    if !head.starts_with("ply") {
        return Err(bad());
    }
    // (the body starts after the header's line)
    let mut body = end + 10;
    while body < bytes.len() && (bytes[body] == b'\r' || bytes[body] == b'\n') {
        body += 1;
        if bytes[body - 1] == b'\n' {
            break;
        }
    }
    let mut format = "ascii".to_string();
    let mut elements: Vec<Element> = Vec::new();
    for line in head.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => format = f.to_string(),
            ["element", name, count] => elements.push(Element { name: name.to_string(), count: count.parse().unwrap_or(0), props: Vec::new() }),
            ["property", "list", c, t, name] => {
                if let (Some(e), Some(c), Some(t)) = (elements.last_mut(), Ty::of(c), Ty::of(t)) {
                    e.props.push(Prop { name: name.to_string(), ty: t, list: Some(c) });
                }
            }
            ["property", t, name] => {
                if let (Some(e), Some(t)) = (elements.last_mut(), Ty::of(t)) {
                    e.props.push(Prop { name: name.to_string(), ty: t, list: None });
                }
            }
            _ => {}
        }
    }
    let text;
    let mut r = match format.as_str() {
        "ascii" => {
            text = String::from_utf8_lossy(&bytes[body..]).to_string();
            Reader::Ascii(text.split_ascii_whitespace())
        }
        "binary_little_endian" => Reader::Binary { b: bytes, at: body, big: false },
        "binary_big_endian" => Reader::Binary { b: bytes, at: body, big: true },
        _ => return Err(bad()),
    };
    let mut p = Piece { name: stem.to_string(), transform: glam::Mat4::IDENTITY, ..Default::default() };
    let mut uvs: Vec<Vec2> = Vec::new();
    for e in &elements {
        let find = |names: &[&str]| e.props.iter().position(|q| names.contains(&q.name.as_str()));
        let (x, y, z) = (find(&["x"]), find(&["y"]), find(&["z"]));
        let (nx, ny, nz) = (find(&["nx"]), find(&["ny"]), find(&["nz"]));
        let (u, v) = (find(&["s", "u", "texture_u", "texture_s"]), find(&["t", "v", "texture_v", "texture_t"]));
        let (cr, cg, cb, ca) = (find(&["red", "r", "diffuse_red"]), find(&["green", "g", "diffuse_green"]), find(&["blue", "b", "diffuse_blue"]), find(&["alpha", "a"]));
        let idx = find(&["vertex_indices", "vertex_index"]);
        let mut vals = vec![0f64; e.props.len()];
        for i in 0..e.count {
            if i % 65536 == 0 {
                progress.set(tr("Reading the model", "Чтение модели"), i as f32 / e.count.max(1) as f32);
                if progress.cancelled() {
                    anyhow::bail!("{}", tr("Cancelled", "Отменено"));
                }
            }
            let mut list: Vec<u32> = Vec::new();
            for (k, q) in e.props.iter().enumerate() {
                match q.list {
                    Some(c) => {
                        let n = r.next(c)? as usize;
                        let items: Vec<f64> = (0..n).map(|_| r.next(q.ty)).collect::<anyhow::Result<_>>()?;
                        if Some(k) == idx {
                            list = items.iter().map(|v| *v as u32).collect();
                        }
                    }
                    None => vals[k] = r.next(q.ty)?,
                }
            }
            let get = |k: Option<usize>| k.map(|k| vals[k] as f32);
            if e.name == "vertex" {
                p.positions.push(Vec3::new(get(x).unwrap_or(0.0), get(y).unwrap_or(0.0), get(z).unwrap_or(0.0)));
                if let (Some(a), Some(b), Some(c)) = (get(nx), get(ny), get(nz)) {
                    p.normals.push(Vec3::new(a, b, c));
                }
                if let (Some(a), Some(b)) = (get(u), get(v)) {
                    uvs.push(Vec2::new(a, 1.0 - b));
                }
                if let (Some(a), Some(b), Some(c)) = (get(cr), get(cg), get(cb)) {
                    // (bytes of 0..255, or floats of 0..1)
                    let k = if cr.map(|k| e.props[k].ty) == Some(Ty::F32) || cr.map(|k| e.props[k].ty) == Some(Ty::F64) { 1.0 } else { 1.0 / 255.0 };
                    p.colors.push([a * k, b * k, c * k, get(ca).map(|x| x * k).unwrap_or(1.0)]);
                }
            } else if e.name == "face" {
                for j in 1..list.len().saturating_sub(1) {
                    p.tris.push([list[0], list[j], list[j + 1]]);
                    p.tri_mat.push(0);
                }
            }
        }
    }
    let n = p.positions.len();
    p.tris.retain(|t| t.iter().all(|&i| (i as usize) < n));
    p.tri_mat.truncate(p.tris.len());
    if p.normals.len() != n {
        p.normals.clear();
    }
    if p.colors.len() != n {
        p.colors.clear();
    }
    p.uvs = vec![if uvs.len() == n { uvs } else { vec![Vec2::ZERO; n] }];
    if p.tris.is_empty() {
        anyhow::bail!("{}", tr("The PLY file has no faces (a point cloud cannot be imported)", "В файле PLY нет граней (облако точек не импортируется)"));
    }
    let mut scene = Scene::new(Kind::Model);
    scene.pieces.push(p);
    scene.mats.push(Mat { name: "PLY".into(), color: [1.0, 1.0, 1.0, 1.0], ..Default::default() });
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ascii_and_a_binary_ply_read_alike() {
        let ascii = "ply\nformat ascii 1.0\ncomment made by hand\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0 255 0 0\n1 0 0 255 0 0\n1 1 0 0 255 0\n0 1 0 0 255 0\n4 0 1 2 3\n";
        let a = parse(ascii.as_bytes(), "a", &Progress::default()).unwrap();
        assert_eq!(a.pieces[0].tris, vec![[0, 1, 2], [0, 2, 3]]);
        assert_eq!(a.pieces[0].colors[2], [0.0, 1.0, 0.0, 1.0]);
        let mut bin = b"ply\r\nformat binary_little_endian 1.0\r\nelement vertex 3\r\nproperty float x\r\nproperty float y\r\nproperty float z\r\nelement face 1\r\nproperty list uchar uint vertex_indices\r\nend_header\r\n".to_vec();
        for v in [[0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]] {
            bin.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        }
        bin.push(3);
        bin.extend([0u32, 1, 2].iter().flat_map(|x| x.to_le_bytes()));
        let b = parse(&bin, "b", &Progress::default()).unwrap();
        assert_eq!(b.pieces[0].positions[1], Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(b.triangles(), 1);
        assert!(b.pieces[0].colors.is_empty());
    }
}
