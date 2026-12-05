//! A picture (`.png .jpg .bmp .tga .dds` ...) made into an object: an upright sign or
//! billboard, a decal lying on the ground, or a standee cut to the picture's outline
//! (`import_image`), its size in metres.

use std::path::Path;

use glam::{Vec2, Vec3};
use openmapper_mesh::{Face, Mesh};

use super::options::{PictureMode, PictureOptions};
use super::scene::{Kind, Mat, Piece, Scene, Texture};
use crate::i18n::tr;

pub fn load(path: &Path) -> anyhow::Result<Scene> {
    let img = crate::models::picture(None, Some(path)).ok_or_else(|| anyhow::anyhow!("{}", tr("The picture cannot be read", "Картинку не удалось прочитать")))?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "picture".into());
    let tex = Texture::new(Some(path.to_path_buf()), &stem, img);
    Ok(Scene::new(Kind::Picture(tex)))
}

/// Width and height in metres: the height following the width while the aspect is kept.
pub fn size(img: &image::RgbaImage, o: &PictureOptions) -> (f32, f32) {
    let w = o.width.max(0.01);
    let aspect = img.width().max(1) as f32 / img.height().max(1) as f32;
    (w, if o.keep_aspect { w / aspect } else { o.height.max(0.01) })
}

/// A face mesh as a piece: each corner a vertex of its own (the build welds them again).
pub fn piece_of(name: &str, m: &Mesh) -> Piece {
    let mut p = Piece { name: name.into(), transform: glam::Mat4::IDENTITY, ..Default::default() };
    let mut uvs = Vec::new();
    for f in 0..m.faces.len() {
        let face = &m.faces[f];
        for t in m.triangulate_face(f) {
            let b = p.positions.len() as u32;
            for c in t {
                p.positions.push(m.positions[face.verts[c] as usize]);
                uvs.push(face.uvs.get(c).copied().unwrap_or(Vec2::ZERO));
            }
            p.tris.push([b, b + 1, b + 2]);
            p.tri_mat.push(face.material);
        }
    }
    p.uvs = vec![uvs];
    p
}

/// The flat picture lying on the ground, its top to the north, a little above the ground.
fn decal(width: f32, height: f32) -> Mesh {
    let mut m = Mesh::default();
    let z = 0.02;
    let p: Vec<u32> = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].iter().map(|(x, y)| m.add_vertex(Vec3::new(x * width, y * height, z))).collect();
    let uv = Vec2::new;
    m.faces.push(Face::new(p, vec![uv(0.0, 1.0), uv(1.0, 1.0), uv(1.0, 0.0), uv(0.0, 0.0)], 0));
    m
}

pub fn make(tex: &Texture, o: &PictureOptions) -> (Vec<Piece>, Vec<Mat>) {
    let (w, h) = size(&tex.img, o);
    let mut mesh = match o.mode {
        PictureMode::Sign => {
            // (one face: the build adds the back when it is double-sided)
            let mut m = crate::import_image::sign(w, h);
            m.faces.truncate(1);
            m
        }
        PictureMode::Decal => decal(w, h),
        PictureMode::Standee => crate::import_image::standee(&tex.img, w, h, o.thickness.max(0.005)),
    };
    if o.lift != 0.0 && o.mode != PictureMode::Decal {
        mesh.transform(glam::Mat4::from_translation(Vec3::Z * o.lift));
    }
    let mat = Mat { name: tex.stem.clone(), color: [1.0; 4], base: Some(tex.clone()), alpha: None, ..Default::default() };
    (vec![piece_of(&tex.stem, &mesh)], vec![mat])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_aspect_and_lies_flat_as_a_decal() {
        let img = image::RgbaImage::from_pixel(64, 32, image::Rgba([10, 20, 30, 255]));
        let tex = Texture::embedded("p", img);
        let o = PictureOptions { mode: PictureMode::Decal, width: 4.0, height: 99.0, ..Default::default() };
        let (pieces, mats) = make(&tex, &o);
        assert!(mats[0].base.is_some());
        let p = &pieces[0];
        assert_eq!(p.tris.len(), 2);
        let (lo, hi) = p.positions.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), q| (l.min(*q), h.max(*q)));
        assert!((hi.x - lo.x - 4.0).abs() < 1e-5 && (hi.y - lo.y - 2.0).abs() < 1e-5 && (hi.z - lo.z).abs() < 1e-6);
        // (the picture's top, v = 0, to the north)
        let north = p.positions.iter().zip(&p.uvs[0]).filter(|(q, _)| q.y > 0.0).all(|(_, uv)| uv.y == 0.0);
        assert!(north);
        let (_, h) = size(&tex.img, &PictureOptions { keep_aspect: false, height: 3.0, ..o });
        assert_eq!(h, 3.0);
    }
}
