//! glTF and GLB (Blender's and most tools' modern export): a piece for each node with a mesh,
//! its transform kept apart (to apply or drop), every UV set and the vertex colours, and the
//! materials with their pictures, read from the file itself or beside it. A picture that is
//! missing or unreadable leaves its material untextured rather than failing the import.

use std::path::Path;

use glam::{Mat4, Vec2, Vec3};

use super::scene::{Kind, Mat, Piece, Scene, Texture};
use super::Progress;
use crate::i18n::tr;
use crate::models::pack_orm;

/// `%20` and the like in a file name given as a URI.
fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// glTF's colours are linear; OMSI takes them as shown.
fn srgb(c: f32) -> f32 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

pub fn load(path: &Path, progress: &Progress) -> anyhow::Result<Scene> {
    progress.set(tr("Reading the model", "Чтение модели"), 0.05);
    let gltf::Gltf { document: doc, blob } = gltf::Gltf::open(path)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let buffers = gltf::import_buffers(&doc, Some(dir), blob)?;
    let mut scene = Scene::new(Kind::Model);
    scene.metres_per_unit = Some(1.0);
    let file_stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
    // the pictures, each read once
    progress.set(tr("Reading the textures", "Чтение текстур"), 0.2);
    let mut images: Vec<Option<Texture>> = Vec::new();
    for (i, img) in doc.images().enumerate() {
        let (bytes, file): (Option<Vec<u8>>, Option<std::path::PathBuf>) = match img.source() {
            gltf::image::Source::View { view, .. } => {
                let b = buffers.get(view.buffer().index()).map(|d| &d.0[..]).unwrap_or(&[]);
                (b.get(view.offset()..view.offset() + view.length()).map(|s| s.to_vec()), None)
            }
            gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => (data_url::DataUrl::process(uri).ok().and_then(|d| d.decode_to_vec().ok()).map(|(b, _)| b), None),
            gltf::image::Source::Uri { uri, .. } => (None, super::from_obj::find_file(&percent_decoded(uri), &[dir])),
        };
        let stem = img.name().map(str::to_string).or_else(|| file.as_ref().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| format!("{file_stem}_{i}"));
        let t = crate::models::picture(bytes.as_deref(), file.as_deref()).map(|img| Texture::new(file.clone(), &stem, img));
        if t.is_none() {
            scene.warnings.push(format!("{} {stem}", tr("The texture cannot be read:", "Текстура не читается:")));
        }
        images.push(t);
    }
    let image = |t: gltf::texture::Texture| images.get(t.source().index()).cloned().flatten();
    for (mi, mat) in doc.materials().enumerate() {
        let pbr = mat.pbr_metallic_roughness();
        let name = mat.name().map(str::to_string).unwrap_or_else(|| format!("Material{mi}"));
        let base_info = pbr.base_color_texture();
        let uv_set = base_info.as_ref().map(|i| i.tex_coord() as usize).unwrap_or(0);
        let mut base = base_info.and_then(|i| image(i.texture()));
        let normal = mat.normal_texture().and_then(|t| image(t.texture())).map(|t| (t, true));
        let mr = pbr.metallic_roughness_texture().and_then(|t| image(t.texture()));
        let occ = mat.occlusion_texture().and_then(|t| image(t.texture()));
        let c = pbr.base_color_factor();
        let mut color = [srgb(c[0]), srgb(c[1]), srgb(c[2]), c[3]];
        // (a textured material's colour is not applied by the game, only its transparency: the
        // factor goes into the picture)
        if let Some(b) = base.as_ref().filter(|_| color[..3].iter().any(|c| *c < 0.995)) {
            let mut img = (*b.img).clone();
            if color[..3].iter().all(|c| *c < 0.01) && mat.alpha_mode() == gltf::material::AlphaMode::Blend {
                // a baked shadow under a black colour (as Blender's exporter leaves it): black,
                // its picture saying where the shadow lies; a colourful one is a heat map whose
                // green is the shadow, a grey one occlusion, bright where lit
                let chroma = img.pixels().map(|p| (p[0] as i32 - p[2] as i32).unsigned_abs() as u64).sum::<u64>() / (img.pixels().len() as u64).max(1);
                for p in img.pixels_mut() {
                    let a = if chroma > 60 { p[1] } else { 255 - ((p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10) as u8 };
                    *p = image::Rgba([0, 0, 0, ((a as f32 / 255.0) * color[3] * 255.0).round() as u8]);
                }
            } else {
                for p in img.pixels_mut() {
                    for k in 0..3 {
                        p[k] = (p[k] as f32 * color[k]).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            base = Some(Texture::new(None, &format!("{}_{}", b.stem, crate::editable::safe_name(&name)), img));
            color = [1.0, 1.0, 1.0, color[3]];
        }
        // (with a colour texture only: the maps go beside it by its name; the factors alone
        // make one too, openOMSI's roughness being the file's)
        let orm = base.as_ref().map(|b| {
            let img = pack_orm(occ.as_ref().map(|i| (&*i.img, 0)), (mr.as_ref().map(|i| (&*i.img, 1)), pbr.roughness_factor()), (mr.as_ref().map(|i| (&*i.img, 2)), pbr.metallic_factor()));
            Texture::new(None, &format!("{}_orm", b.stem), img)
        });
        // (what the file says counts: a picture with alpha under "opaque" stays opaque)
        let alpha = match mat.alpha_mode() {
            gltf::material::AlphaMode::Opaque => Some(0),
            gltf::material::AlphaMode::Mask => Some(1),
            gltf::material::AlphaMode::Blend => Some(if color[3] < 0.98 || base.as_ref().map(|b| b.alpha > 0).unwrap_or(false) { 2 } else { 0 }),
        };
        let e = mat.emissive_factor();
        scene.mats.push(Mat { name, color, base, normal, orm, emissive: [srgb(e[0]), srgb(e[1]), srgb(e[2])], alpha, uv_set, double_sided: mat.double_sided(), ..Default::default() });
    }
    // (primitives with no material)
    let default_mat = scene.mats.len() as u32;
    let mut used_default = false;
    let root = doc.default_scene().or_else(|| doc.scenes().next()).ok_or_else(|| anyhow::anyhow!("{}", tr("The file has no scene", "В файле нет сцены")))?;
    let mut stack: Vec<(gltf::Node, Mat4)> = root.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    let nodes = doc.nodes().len().max(1);
    let mut done = 0;
    while let Some((node, parent)) = stack.pop() {
        done += 1;
        progress.set(tr("Reading the model", "Чтение модели"), 0.3 + 0.6 * done as f32 / nodes as f32);
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            let mut p = Piece { name: node.name().or_else(|| mesh.name()).unwrap_or("part").to_string(), transform: world, ..Default::default() };
            for prim in mesh.primitives() {
                let r = prim.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
                let Some(pos) = r.read_positions().map(|p| p.collect::<Vec<_>>()) else { continue };
                let n = pos.len();
                let idx: Vec<u32> = r.read_indices().map(|i| i.into_u32().collect()).unwrap_or_else(|| (0..n as u32).collect());
                let tris: Vec<[u32; 3]> = match prim.mode() {
                    gltf::mesh::Mode::Triangles => idx.as_chunks::<3>().0.to_vec(),
                    gltf::mesh::Mode::TriangleStrip => (2..idx.len()).map(|i| if i % 2 == 0 { [idx[i - 2], idx[i - 1], idx[i]] } else { [idx[i - 1], idx[i - 2], idx[i]] }).collect(),
                    gltf::mesh::Mode::TriangleFan => (2..idx.len()).map(|i| [idx[0], idx[i - 1], idx[i]]).collect(),
                    _ => continue,
                };
                let base = p.positions.len() as u32;
                let had = p.positions.len();
                p.positions.extend(pos.iter().map(|q| Vec3::from(*q)));
                // (a primitive without normals, uvs or colours among ones with them: filled in)
                match r.read_normals() {
                    Some(ns) => {
                        p.normals.resize(had, Vec3::ZERO);
                        p.normals.extend(ns.map(Vec3::from));
                    }
                    None if !p.normals.is_empty() => p.normals.resize(had + n, Vec3::ZERO),
                    None => {}
                }
                for set in 0..4u32 {
                    let Some(t) = r.read_tex_coords(set) else {
                        if let Some(u) = p.uvs.get_mut(set as usize) {
                            u.resize(had + n, Vec2::ZERO);
                        }
                        continue;
                    };
                    while p.uvs.len() <= set as usize {
                        p.uvs.push(vec![Vec2::ZERO; had]);
                    }
                    // (glTF's v already runs down the picture, as DirectX's)
                    p.uvs[set as usize].extend(t.into_f32().map(Vec2::from));
                }
                match r.read_colors(0) {
                    Some(c) => {
                        p.colors.resize(had, [1.0; 4]);
                        p.colors.extend(c.into_rgba_f32().map(|c| [srgb(c[0]), srgb(c[1]), srgb(c[2]), c[3]]));
                    }
                    None if !p.colors.is_empty() => p.colors.resize(had + n, [1.0; 4]),
                    None => {}
                }
                let mat = prim.material().index().map(|i| i as u32).unwrap_or_else(|| {
                    used_default = true;
                    default_mat
                });
                for t in tris {
                    if t.iter().all(|&i| (i as usize) < n) {
                        p.tris.push([t[0] + base, t[1] + base, t[2] + base]);
                        p.tri_mat.push(mat);
                    }
                }
            }
            // (normals missing somewhere: none trusted)
            if p.normals.contains(&Vec3::ZERO) {
                p.normals.clear();
            }
            if !p.tris.is_empty() {
                scene.pieces.push(p);
            }
        }
        stack.extend(node.children().map(|c| (c, world)));
    }
    if used_default {
        scene.mats.push(Mat::default());
    }
    if scene.pieces.is_empty() {
        anyhow::bail!("{}", tr("The file has no meshes", "В файле нет мешей"));
    }
    if doc.skins().next().is_some() || doc.animations().next().is_some() {
        scene.warnings.push(tr("Its animation and skinning are left out: it comes in as it stands", "Анимация и скиннинг пропущены: модель импортируется в исходной позе").to_string());
    }
    Ok(scene)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A glTF of one triangle (two UV sets, vertex colours) moved 10 m by its node, its texture
    /// given inline or, if `file` is given, as a file beside it.
    pub fn triangle(dir: &Path, file: Option<&str>) -> std::path::PathBuf {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD;
        let pos: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let uv: [f32; 6] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let uv1: [f32; 6] = [0.5; 6];
        let col: [f32; 12] = [1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0];
        let mut bin: Vec<u8> = pos.iter().chain(uv.iter()).chain(uv1.iter()).chain(col.iter()).flat_map(|f| f.to_le_bytes()).collect();
        bin.extend([0u16, 1, 2].iter().flat_map(|i| i.to_le_bytes()));
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 30, 30, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let uri = match file {
            Some(f) => f.replace(' ', "%20"),
            None => format!("data:image/png;base64,{}", b64.encode(&png)),
        };
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0,"translation":[10,0,0],"name":"tri"}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1,"TEXCOORD_1":2,"COLOR_0":3}},"indices":4,"material":0}}]}}],
            "materials":[{{"name":"red","doubleSided":true,"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0,"texCoord":1}},"roughnessFactor":0.5,"metallicFactor":0.0}}}}],
            "textures":[{{"source":0}}],"images":[{{"uri":"{uri}"}}],
            "buffers":[{{"byteLength":{},"uri":"data:application/octet-stream;base64,{}"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":24}},{{"buffer":0,"byteOffset":60,"byteLength":24}},{{"buffer":0,"byteOffset":84,"byteLength":48}},{{"buffer":0,"byteOffset":132,"byteLength":6}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},{{"bufferView":1,"componentType":5126,"count":3,"type":"VEC2"}},{{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"}},{{"bufferView":3,"componentType":5126,"count":3,"type":"VEC4"}},{{"bufferView":4,"componentType":5123,"count":3,"type":"SCALAR"}}]}}"#,
            bin.len(),
            b64.encode(&bin)
        );
        if let Some(f) = file {
            std::fs::write(dir.join(f), &png).unwrap();
        }
        let p = dir.join("tri.gltf");
        std::fs::write(&p, json).unwrap();
        p
    }

    #[test]
    fn a_gltf_keeps_its_node_its_uv_sets_and_its_double_sided_material() {
        let dir = std::env::temp_dir().join(format!("om-gltf3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = load(&triangle(&dir, None), &Progress::default()).unwrap();
        assert_eq!(s.pieces.len(), 1);
        let p = &s.pieces[0];
        assert_eq!(p.transform.w_axis.x, 10.0);
        assert_eq!((p.uvs.len(), p.uvs[1][0]), (2, Vec2::splat(0.5)));
        assert!((p.colors[0][0] - 1.0).abs() < 1e-5 && p.colors[0][1] == 0.0);
        let m = &s.mats[0];
        assert!(m.double_sided && m.uv_set == 1 && m.base.is_some());
        // (the roughness factor in the packed map's green)
        assert_eq!(m.orm.as_ref().unwrap().img.get_pixel(0, 0)[1], 128);
        // a picture beside the file, its name with a space given as %20
        let s = load(&triangle(&dir, Some("my tex.png")), &Progress::default()).unwrap();
        assert_eq!(s.mats[0].base.as_ref().and_then(|b| b.file.as_ref()).map(|f| f.file_name().unwrap().to_string_lossy().to_string()).as_deref(), Some("my tex.png"));
        // and a picture that is missing: a warning, not a failure
        std::fs::remove_file(dir.join("my tex.png")).unwrap();
        let s = load(&dir.join("tri.gltf"), &Progress::default()).unwrap();
        assert!(s.mats[0].base.is_none() && !s.warnings.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
