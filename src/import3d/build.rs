//! A read file and the options made into an openMapper object: its parts in the map's frame
//! (x east, y north, z up, metres), its materials, and the textures to write. Quick enough to
//! run again on every change of an option (the preview shows what comes out).

use std::borrow::Cow;

use glam::{Mat3, Mat4, Vec2, Vec3};
use openmapper_mesh::{Face, Material, Mesh, Model, Part};

use super::options::{AlphaMode, Grouping, Normals, Options, Pivot, PictureMode, Unit};
use super::scene::{Kind, Mat, Piece, Scene, Texture, Up};
use super::textures;
use crate::i18n::tr;

/// A texture to write into the object's `texture` folder.
#[derive(Clone)]
pub struct TexOut {
    /// Its file name there.
    pub name: String,
    pub tex: Texture,
    /// The size it is written at.
    pub size: (u32, u32),
    /// How the material it belongs to treats transparency (the DDS block format follows it).
    pub alpha: u8,
    /// A colour texture whose PBR maps beside its file (`_nn`, `_orm` ...) go along with it.
    pub siblings: bool,
}

pub struct Built {
    pub model: Model,
    pub textures: Vec<TexOut>,
    /// Width, depth and height in metres.
    pub size: Vec3,
    pub triangles: usize,
    pub warnings: Vec<String>,
}

impl Built {
    /// The texture a material shows, for the preview.
    pub fn texture_of(&self, material: usize) -> Option<&TexOut> {
        let name = self.model.materials.get(material)?.texture.as_ref()?;
        self.textures.iter().find(|t| &t.name == name)
    }
}

/// A part being made: its mesh, and which welded vertex of the current piece is which of its
/// vertices.
struct Out {
    name: String,
    mesh: Mesh,
    piece: usize,
    remap: Vec<u32>,
}

/// The options a picture or a drawing is made with: its geometry is made in the map's frame
/// already, in metres, flat faces, one mesh.
fn generated(o: &Options, double_sided: bool) -> Options {
    Options { unit: Unit::M, scale: 1.0, up: Some(Up::Z), front: None, normals: Normals::Flat, double_sided, pivot: Pivot::Keep, grouping: Grouping::Merge, transforms: true, uv_set: None, vertex_colors: false, ..o.clone() }
}

pub fn build(scene: &Scene, o: &Options, overrides: &[AlphaMode]) -> Built {
    let made;
    let picture_alpha;
    let (pieces, mats, e, overrides): (&[Piece], Cow<[Mat]>, Options, &[AlphaMode]) = match &scene.kind {
        Kind::Model => (&scene.pieces, Cow::Borrowed(&scene.mats[..]), o.clone(), overrides),
        Kind::Picture(t) => {
            made = super::from_picture::make(t, &o.picture);
            picture_alpha = [o.picture.alpha];
            (&made.0, Cow::Owned(made.1), generated(o, o.picture.double_sided && o.picture.mode != PictureMode::Standee), &picture_alpha)
        }
        Kind::Drawing(d) => {
            made = super::from_svg::make(d, &o.drawing);
            (&made.0, Cow::Owned(made.1), generated(o, o.drawing.double_sided && o.drawing.thickness <= 0.0), overrides)
        }
    };
    let mut mats = mats.into_owned();
    if mats.is_empty() {
        mats.push(Mat::default());
    }
    let k = e.unit.metres(scene.metres_per_unit) * if e.scale > 0.0 { e.scale } else { 1.0 };
    let frame = Mat4::from_mat3(e.axes(scene.up)) * Mat4::from_scale(Vec3::splat(k));
    let mut outs: Vec<Out> = Vec::new();
    let mut by_mat: Vec<Option<usize>> = vec![None; mats.len()];
    // faces to colour from the palette: part, face, colour, material
    let mut coloured: Vec<(usize, usize, [f32; 3], u32)> = Vec::new();
    for (pi, piece) in pieces.iter().enumerate() {
        if piece.tris.is_empty() {
            continue;
        }
        let m = frame * if e.transforms { piece.transform } else { Mat4::IDENTITY };
        let m3 = Mat3::from_mat4(m);
        // (a mirrored node turns its faces inside out unless its corners go round the other way)
        let mirrored = m3.determinant() < 0.0;
        let nmat = m3.inverse().transpose();
        let pw: Vec<Vec3> = piece.positions.iter().map(|p| m.transform_point3(*p)).collect();
        let roots = openmapper_mesh::weld_map(&pw, 1e-5);
        let separate = outs.len();
        for (ti, t) in piece.tris.iter().enumerate() {
            let mat = (piece.tri_mat.get(ti).copied().unwrap_or(0) as usize).min(mats.len() - 1);
            if t.iter().any(|&i| i as usize >= pw.len()) {
                continue;
            }
            let c = if mirrored { [t[0], t[2], t[1]] } else { *t };
            let target = match e.grouping {
                Grouping::Separate => {
                    if outs.len() == separate {
                        let name = if piece.name.trim().is_empty() { format!("Part{pi}") } else { piece.name.trim().to_string() };
                        outs.push(Out { name, mesh: Mesh::default(), piece: usize::MAX, remap: Vec::new() });
                    }
                    separate
                }
                Grouping::Merge => {
                    if outs.is_empty() {
                        outs.push(Out { name: "model".into(), mesh: Mesh::default(), piece: usize::MAX, remap: Vec::new() });
                    }
                    0
                }
                Grouping::ByMaterial => *by_mat[mat].get_or_insert_with(|| {
                    outs.push(Out { name: mats[mat].name.clone(), mesh: Mesh::default(), piece: usize::MAX, remap: Vec::new() });
                    outs.len() - 1
                }),
            };
            let out = &mut outs[target];
            if out.piece != pi {
                out.piece = pi;
                out.remap = vec![u32::MAX; pw.len()];
            }
            let verts: Vec<u32> = c
                .iter()
                .map(|&i| {
                    let r = roots[i as usize] as usize;
                    if out.remap[r] == u32::MAX {
                        out.remap[r] = out.mesh.add_vertex(pw[r]);
                    }
                    out.remap[r]
                })
                .collect();
            if verts[0] == verts[1] || verts[1] == verts[2] || verts[0] == verts[2] {
                continue;
            }
            let p = [pw[c[0] as usize], pw[c[1] as usize], pw[c[2] as usize]];
            let n_face = (p[1] - p[0]).cross(p[2] - p[0]);
            if n_face.length_squared() < 1e-24 {
                continue;
            }
            let set = e.uv_set.unwrap_or(mats[mat].uv_set);
            let uv = piece.uvs.get(set).or(piece.uvs.first());
            let uvs: Vec<Vec2> = c.iter().map(|&i| uv.and_then(|u| u.get(i as usize).copied()).unwrap_or(Vec2::ZERO)).collect();
            let mut f = Face::new(verts, uvs, mat as u32);
            f.smooth = match e.normals {
                Normals::File if !piece.normals.is_empty() => {
                    let ns: Vec<Vec3> = c.iter().map(|&i| (nmat * piece.normals.get(i as usize).copied().unwrap_or(Vec3::ZERO)).normalize_or_zero()).collect();
                    // (the file's corners may wind either way: its normals say which side is out)
                    let along = ns.iter().sum::<Vec3>().dot(n_face);
                    if along < 0.0 {
                        f.reverse();
                    }
                    let nf = n_face.normalize() * along.signum();
                    ns.iter().any(|n| n.dot(nf) < 0.9995)
                }
                Normals::File | Normals::Smooth => true,
                Normals::Flat => false,
            };
            if e.flip_faces {
                f.reverse();
            }
            out.mesh.faces.push(f);
            if e.vertex_colors && !piece.colors.is_empty() && mats[mat].base.is_none() {
                let col = c.iter().map(|&i| piece.colors.get(i as usize).copied().unwrap_or([1.0; 4])).fold([0.0f32; 3], |a, x| [a[0] + x[0] / 3.0, a[1] + x[1] / 3.0, a[2] + x[2] / 3.0]);
                coloured.push((target, out.mesh.faces.len() - 1, col, mat as u32));
            }
        }
    }
    let mut warnings = scene.warnings.clone();
    if !coloured.is_empty() {
        colour_palette(&mut outs, &coloured, &mut mats);
    }
    // (back to back: all faces, or those of a material seen from both sides)
    for out in &mut outs {
        let n = out.mesh.faces.len();
        for f in 0..n {
            if e.double_sided || mats.get(out.mesh.faces[f].material as usize).map(|m| m.double_sided).unwrap_or(false) {
                let mut g = out.mesh.faces[f].clone();
                g.reverse();
                out.mesh.faces.push(g);
            }
        }
    }
    outs.retain(|o| !o.mesh.faces.is_empty());
    // where its origin is
    let (lo, hi) = outs.iter().flat_map(|o| o.mesh.positions.iter()).fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), p| (l.min(*p), h.max(*p)));
    let shift = if lo.x > hi.x {
        Vec3::ZERO
    } else {
        let mid = (lo + hi) * 0.5;
        match e.pivot {
            Pivot::Keep => Vec3::ZERO,
            Pivot::BottomCentre => Vec3::new(-mid.x, -mid.y, -lo.z),
            Pivot::Centre => -mid,
        }
    };
    let size = if lo.x > hi.x { Vec3::ZERO } else { hi - lo };
    let mut model = Model::default();
    let mut triangles = 0;
    for mut out in outs {
        if shift != Vec3::ZERO {
            out.mesh.transform(Mat4::from_translation(shift));
        }
        triangles += out.mesh.faces.len();
        if out.mesh.faces.len() > 100_000 {
            warnings.push(format!("{} {}: {}", tr("A large mesh slows the game down", "Большой меш замедляет игру"), out.name, out.mesh.faces.len()));
        }
        let name = model.free_name(&out.name);
        model.parts.push(Part::new(&name, out.mesh));
    }
    // materials, and the textures they name
    let mut plan = Planner { out: Vec::new(), o: &e };
    for (i, m) in mats.iter().enumerate() {
        let auto = m.alpha.unwrap_or_else(|| match &m.base {
            Some(t) => t.alpha,
            None if m.color[3] < 0.98 => 2,
            None => 0,
        });
        let alpha = overrides.get(i).copied().unwrap_or(AlphaMode::Auto).resolve(auto);
        let mut base = m.base.clone();
        if base.is_none() && alpha > 0 {
            // (its colour in a picture: the game applies only a textured material's transparency)
            let c = |k: usize| (m.color[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            base = Some(Texture::embedded(&format!("{}_colour", crate::editable::safe_name(&m.name)), image::RgbaImage::from_pixel(4, 4, image::Rgba([c(0), c(1), c(2), 255]))));
        }
        let texture = base.as_ref().map(|t| plan.add(t, None, alpha, true));
        let stem = texture.as_ref().and_then(|n| n.rsplit_once('.').map(|(s, _)| s.to_string()));
        let normal_map = match (&m.normal, &stem) {
            (Some((t, gl)), Some(s)) => Some(plan.add(t, Some(format!("{s}_nn{}", if *gl { "_gl" } else { "" })), 0, false)),
            _ => None,
        };
        let orm_map = match (&m.orm, &stem) {
            (Some(t), Some(s)) => Some(plan.add(t, Some(format!("{s}_orm")), 0, false)),
            _ => None,
        };
        let color = if texture.is_some() { [1.0, 1.0, 1.0, m.color[3]] } else { m.color };
        model.materials.push(Material { name: m.name.clone(), color, texture, alpha, emissive: m.emissive, specular: m.specular, power: m.power, normal_map, orm_map, night_map: None, light_map: None });
    }
    Built { model, textures: plan.out, size, triangles, warnings }
}

/// The names textures are written under, each picture once.
struct Planner<'a> {
    out: Vec<TexOut>,
    o: &'a Options,
}

impl Planner<'_> {
    fn add(&mut self, t: &Texture, stem: Option<String>, alpha: u8, siblings: bool) -> String {
        if let Some(x) = self.out.iter_mut().find(|x| x.tex.same(t) && (stem.is_none() || x.name.starts_with(stem.as_deref().unwrap_or_default()))) {
            x.alpha = x.alpha.max(alpha);
            return x.name.clone();
        }
        let (ext, size) = textures::plan(t, self.o);
        let stem = stem.unwrap_or_else(|| crate::editable::safe_name(&t.stem));
        let taken = |n: &str| self.out.iter().any(|x| x.name.rsplit_once('.').map(|(s, _)| s.eq_ignore_ascii_case(n)).unwrap_or(false));
        let stem = openmapper_mesh::free_name(&stem, taken).replace('.', "_");
        let name = format!("{stem}.{ext}");
        self.out.push(TexOut { name: name.clone(), tex: t.clone(), size, alpha, siblings });
        name
    }
}

/// Faces coloured by their vertices: a small picture of the colours used (8 by 8 texels each,
/// so that they keep apart in the mipmaps for a while), each face's corners in its colour's
/// cell, under a textured copy of its material.
fn colour_palette(outs: &mut [Out], coloured: &[(usize, usize, [f32; 3], u32)], mats: &mut Vec<Mat>) {
    const CELL: u32 = 8;
    const COLS: u32 = 16;
    let quantise = |c: [f32; 3], bits: u32| -> [u8; 3] {
        let l = ((1u32 << bits) - 1) as f32;
        c.map(|x| ((x.clamp(0.0, 1.0) * l).round() / l * 255.0).round() as u8)
    };
    // (at most 4096 colours: fewer shades if there are more)
    let mut bits = 6;
    let mut colours: Vec<[u8; 3]>;
    loop {
        colours = coloured.iter().map(|c| quantise(c.2, bits)).collect();
        colours.sort_unstable();
        colours.dedup();
        if colours.len() <= 4096 || bits <= 4 {
            break;
        }
        bits -= 1;
    }
    let rows = (colours.len() as u32).div_ceil(COLS).max(1);
    let (w, h) = (COLS * CELL, (rows * CELL).next_power_of_two());
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    for (i, c) in colours.iter().enumerate() {
        let (cx, cy) = ((i as u32 % COLS) * CELL, (i as u32 / COLS) * CELL);
        for y in cy..cy + CELL {
            for x in cx..cx + CELL {
                img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
    let tex = Texture::embedded("colours", img);
    // a textured copy of each material whose faces are coloured
    let mut copy: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for &(out, face, col, mat) in coloured {
        let to = *copy.entry(mat).or_insert_with(|| {
            let m = &mats[mat as usize];
            mats.push(Mat { name: format!("{}_colours", m.name), color: [1.0, 1.0, 1.0, m.color[3]], base: Some(tex.clone()), alpha: m.alpha, ..m.clone() });
            (mats.len() - 1) as u32
        });
        let i = colours.binary_search(&quantise(col, bits)).unwrap_or(0) as u32;
        let uv = Vec2::new(((i % COLS) * CELL + CELL / 2) as f32 / w as f32, ((i / COLS) * CELL + CELL / 2) as f32 / h as f32);
        let f = &mut outs[out].mesh.faces[face];
        f.material = to;
        f.uvs = vec![uv; f.verts.len()];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import3d::options::Dir;

    /// A unit quad in the file's frame (y up), its front looking along +Z, in a node moved by
    /// `at`.
    fn quad(at: Vec3) -> Scene {
        let mut s = Scene::new(Kind::Model);
        s.pieces.push(Piece {
            name: "quad".into(),
            transform: Mat4::from_translation(at),
            positions: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)],
            normals: vec![Vec3::Z; 4],
            uvs: vec![vec![Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)], vec![Vec2::splat(0.5); 4]],
            colors: Vec::new(),
            tris: vec![[0, 1, 2], [0, 2, 3]],
            tri_mat: vec![0, 0],
        });
        s.mats.push(Mat::default());
        s
    }

    #[test]
    fn the_front_looks_south_standing_on_the_ground_in_centimetres_too() {
        let s = quad(Vec3::new(50.0, 0.0, 0.0));
        let b = build(&s, &Options::default(), &[]);
        let m = &b.model.parts[0].mesh;
        assert_eq!(m.faces.len(), 2);
        // (welded: the two triangles share their diagonal)
        assert_eq!(m.positions.len(), 4);
        assert!(m.face_normal(0).dot(Vec3::NEG_Y) > 0.999);
        assert!((b.size - Vec3::new(1.0, 0.0, 1.0)).length() < 1e-5);
        let (lo, hi) = m.bounds().unwrap();
        assert!((lo.x + 0.5).abs() < 1e-5 && (hi.x - 0.5).abs() < 1e-5 && lo.z.abs() < 1e-6);
        // centimetres, its node kept where the file puts it, the pivot as it is
        let o = Options { unit: Unit::Cm, pivot: Pivot::Keep, ..Default::default() };
        let b = build(&s, &o, &[]);
        let (lo, _) = b.model.parts[0].mesh.bounds().unwrap();
        assert!((lo.x - 0.5).abs() < 1e-5 && (b.size.x - 0.01).abs() < 1e-6);
        // or with no node transform
        let b = build(&s, &Options { transforms: false, ..o }, &[]);
        assert!(b.model.parts[0].mesh.bounds().unwrap().0.x.abs() < 1e-6);
    }

    #[test]
    fn faces_flip_double_and_turn_with_the_front_axis() {
        let s = quad(Vec3::ZERO);
        let b = build(&s, &Options { flip_faces: true, ..Default::default() }, &[]);
        assert!(b.model.parts[0].mesh.face_normal(0).dot(Vec3::Y) > 0.999);
        let b = build(&s, &Options { double_sided: true, ..Default::default() }, &[]);
        assert_eq!(b.model.parts[0].mesh.faces.len(), 4);
        // its front said to look along +X: the quad's normal (+Z) then looks... west of south
        let b = build(&s, &Options { front: Some(Dir::PosX), ..Default::default() }, &[]);
        assert!(b.model.parts[0].mesh.face_normal(0).dot(Vec3::NEG_X) > 0.999);
        // a mirrored node keeps its faces outward
        let mut m = quad(Vec3::ZERO);
        m.pieces[0].transform = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let b = build(&m, &Options { normals: Normals::Smooth, ..Default::default() }, &[]);
        assert!(b.model.parts[0].mesh.face_normal(0).dot(Vec3::NEG_Y) > 0.999);
    }

    #[test]
    fn the_second_uv_set_and_the_grouping_are_taken() {
        let mut s = quad(Vec3::ZERO);
        let b = build(&s, &Options { uv_set: Some(1), ..Default::default() }, &[]);
        assert_eq!(b.model.parts[0].mesh.faces[0].uvs[0], Vec2::splat(0.5));
        // two pieces, two materials
        let mut second = s.pieces[0].clone();
        second.name = "other".into();
        second.tri_mat = vec![1, 1];
        s.pieces.push(second);
        s.mats.push(Mat { name: "red".into(), color: [1.0, 0.0, 0.0, 1.0], ..Default::default() });
        assert_eq!(build(&s, &Options::default(), &[]).model.parts.len(), 2);
        assert_eq!(build(&s, &Options { grouping: Grouping::Merge, ..Default::default() }, &[]).model.parts.len(), 1);
        let b = build(&s, &Options { grouping: Grouping::ByMaterial, ..Default::default() }, &[]);
        assert_eq!(b.model.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Material", "red"]);
    }

    #[test]
    fn vertex_colours_become_a_palette_and_see_through_materials_get_a_texture() {
        let mut s = quad(Vec3::ZERO);
        s.pieces[0].colors = vec![[1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        let b = build(&s, &Options::default(), &[]);
        let m = &b.model.parts[0].mesh;
        let pal = b.texture_of(m.faces[0].material as usize).expect("a palette texture");
        let px = |f: usize| {
            let uv = m.faces[f].uvs[0];
            *pal.tex.img.get_pixel((uv.x * pal.size.0 as f32) as u32, (uv.y * pal.size.1 as f32) as u32)
        };
        assert_eq!(px(0), image::Rgba([255, 0, 0, 255]));
        // (the second triangle: two red corners and a blue one)
        assert_eq!(px(1), image::Rgba([170, 0, 85, 255]));
        // a glassy untextured material: blended, a picture of its colour named
        s.mats[0].color = [0.2, 0.4, 0.6, 0.5];
        let b = build(&s, &Options { vertex_colors: false, ..Default::default() }, &[]);
        assert_eq!(b.model.materials[0].alpha, 2);
        assert!(b.model.materials[0].texture.as_deref().unwrap().ends_with(".png"));
        // and forced opaque
        let b = build(&s, &Options { vertex_colors: false, ..Default::default() }, &[AlphaMode::Opaque]);
        assert_eq!((b.model.materials[0].alpha, b.model.materials[0].texture.is_none()), (0, true));
    }
}
