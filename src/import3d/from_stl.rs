//! STL, binary and ASCII (CAD programs and 3D printing): bare triangles, z up, millimetres
//! by custom (the dialog shows the size it comes out at). A binary file's face colours
//! (Materialise's or VisCAM's 15-bit ones) are read as vertex colours.

use std::path::Path;

use glam::{Vec2, Vec3};

use super::scene::{Kind, Mat, Piece, Scene, Up};
use super::Progress;
use crate::i18n::tr;

pub fn load(path: &Path, progress: &Progress) -> anyhow::Result<Scene> {
    let bytes = std::fs::read(path)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
    parse(&bytes, &stem, progress)
}

fn is_binary(b: &[u8]) -> bool {
    // (an ASCII file starts with "solid", but so do some binary ones: the size decides)
    b.len() >= 84 && 84 + 50 * u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as u64 == b.len() as u64
}

pub fn parse(bytes: &[u8], stem: &str, progress: &Progress) -> anyhow::Result<Scene> {
    let mut scene = Scene::new(Kind::Model);
    scene.up = Up::Z;
    if is_binary(bytes) {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let header = String::from_utf8_lossy(&bytes[..80]).to_string();
        // Materialise writes "COLOR=" in its header and bit 15 clear on a coloured face, red
        // lowest; VisCAM bit 15 set, blue lowest
        let materialise = header.contains("COLOR=");
        let mut p = Piece { name: header.trim_start_matches("solid").trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string(), transform: glam::Mat4::IDENTITY, ..Default::default() };
        if p.name.is_empty() || p.name.contains('=') {
            p.name = stem.to_string();
        }
        let f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let mut colors: Vec<[f32; 4]> = Vec::new();
        let mut any_colour = false;
        for t in 0..n {
            if t % 65536 == 0 {
                progress.set(tr("Reading the model", "Чтение модели"), t as f32 / n.max(1) as f32);
                if progress.cancelled() {
                    anyhow::bail!("{}", tr("Cancelled", "Отменено"));
                }
            }
            let o = 84 + t * 50;
            let normal = Vec3::new(f(o), f(o + 4), f(o + 8));
            let b = p.positions.len() as u32;
            for k in 0..3 {
                let q = o + 12 + k * 12;
                p.positions.push(Vec3::new(f(q), f(q + 4), f(q + 8)));
                p.normals.push(normal);
            }
            p.tris.push([b, b + 1, b + 2]);
            p.tri_mat.push(0);
            let attr = u16::from_le_bytes([bytes[o + 48], bytes[o + 49]]);
            let five = |s: u16| ((attr >> s) & 31) as f32 / 31.0;
            let c = match (materialise, attr & 0x8000 != 0) {
                (true, false) => Some([five(0), five(5), five(10), 1.0]),
                (false, true) => Some([five(10), five(5), five(0), 1.0]),
                _ => None,
            };
            any_colour |= c.is_some();
            colors.extend([c.unwrap_or([1.0; 4]); 3]);
        }
        if any_colour {
            p.colors = colors;
        }
        // (no normals written: they are worked out from the faces)
        if p.normals.iter().all(|n| *n == Vec3::ZERO) {
            p.normals.clear();
        }
        p.uvs = vec![vec![Vec2::ZERO; p.positions.len()]];
        scene.pieces.push(p);
    } else {
        let text = String::from_utf8_lossy(bytes);
        let mut p: Option<Piece> = None;
        let mut normal = Vec3::ZERO;
        let mut corners: Vec<Vec3> = Vec::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            match it.next() {
                Some("solid") => {
                    let name = it.collect::<Vec<_>>().join(" ");
                    if let Some(done) = p.take().filter(|q| !q.tris.is_empty()) {
                        scene.pieces.push(done);
                    }
                    p = Some(Piece { name: if name.is_empty() { stem.to_string() } else { name }, transform: glam::Mat4::IDENTITY, ..Default::default() });
                }
                Some("facet") => {
                    let v: Vec<f32> = it.skip(1).filter_map(|x| x.parse().ok()).collect();
                    normal = if v.len() == 3 { Vec3::new(v[0], v[1], v[2]) } else { Vec3::ZERO };
                    corners.clear();
                }
                Some("vertex") => {
                    let v: Vec<f32> = it.filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        corners.push(Vec3::new(v[0], v[1], v[2]));
                    }
                }
                Some("endfacet") => {
                    let q = p.get_or_insert_with(|| Piece { name: stem.to_string(), transform: glam::Mat4::IDENTITY, ..Default::default() });
                    // (a facet of more corners is a fan)
                    for k in 1..corners.len().saturating_sub(1) {
                        let b = q.positions.len() as u32;
                        q.positions.extend([corners[0], corners[k], corners[k + 1]]);
                        q.normals.extend([normal; 3]);
                        q.tris.push([b, b + 1, b + 2]);
                        q.tri_mat.push(0);
                    }
                }
                _ => {}
            }
        }
        if let Some(done) = p.filter(|q| !q.tris.is_empty()) {
            scene.pieces.push(done);
        }
        for q in &mut scene.pieces {
            if q.normals.iter().all(|n| *n == Vec3::ZERO) {
                q.normals.clear();
            }
            q.uvs = vec![vec![Vec2::ZERO; q.positions.len()]];
        }
    }
    if scene.pieces.is_empty() {
        anyhow::bail!("{}", tr("The STL file has no triangles", "В файле STL нет треугольников"));
    }
    scene.mats.push(Mat { name: "STL".into(), ..Default::default() });
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import3d::options::Options;

    fn binary(tris: &[[Vec3; 3]], header: &str, attr: u16) -> Vec<u8> {
        let mut b = vec![0u8; 80];
        b[..header.len()].copy_from_slice(header.as_bytes());
        b.extend((tris.len() as u32).to_le_bytes());
        for t in tris {
            b.extend([0f32; 3].iter().flat_map(|x| x.to_le_bytes()));
            for v in t {
                b.extend(v.to_array().iter().flat_map(|x| x.to_le_bytes()));
            }
            b.extend(attr.to_le_bytes());
        }
        b
    }

    const SQUARE: [[Vec3; 3]; 2] = [[Vec3::new(0.0, 0.0, 0.0), Vec3::new(1000.0, 0.0, 0.0), Vec3::new(1000.0, 1000.0, 0.0)], [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1000.0, 1000.0, 0.0), Vec3::new(0.0, 1000.0, 0.0)]];

    #[test]
    fn a_binary_stl_comes_in_millimetres_with_its_colours() {
        // ("solid" at the start of a binary file does not make it ASCII)
        let s = parse(&binary(&SQUARE, "solid made by a CAD program", 0x8000 | 31 << 10), "sq", &Progress::default()).unwrap();
        assert_eq!(s.triangles(), 2);
        assert_eq!(s.pieces[0].colors[0], [1.0, 0.0, 0.0, 1.0]);
        let b = crate::import3d::build::build(&s, &Options::for_format("stl"), &[]);
        // a metre square lying on the ground, welded into four corners
        assert!((b.size - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-5, "{:?}", b.size);
        assert_eq!(b.model.parts[0].mesh.positions.len(), 4);
        assert!(b.model.parts[0].mesh.face_normal(0).z > 0.999);
        // (Materialise: red lowest, bit 15 clear)
        let s = parse(&binary(&SQUARE, "COLOR=\u{1}\u{1}\u{1}\u{1}", 31), "sq", &Progress::default()).unwrap();
        assert_eq!(s.pieces[0].colors[0], [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn an_ascii_stl_with_two_solids() {
        let t = "solid a\nfacet normal 0 0 1\n outer loop\n  vertex 0 0 0\n  vertex 1 0 0\n  vertex 1 1 0\n endloop\nendfacet\nendsolid a\nsolid b\nfacet normal 0 0 0\nouter loop\nvertex 0 0 1\nvertex 1 0 1\nvertex 1 1 1\nendloop\nendfacet\nendsolid b\n";
        let s = parse(t.as_bytes(), "x", &Progress::default()).unwrap();
        assert_eq!(s.pieces.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        assert!(!s.pieces[0].normals.is_empty() && s.pieces[1].normals.is_empty());
        assert!(parse(b"solid empty\nendsolid empty\n", "x", &Progress::default()).is_err());
    }
}
