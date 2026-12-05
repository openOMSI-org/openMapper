//! FBX (3ds Max, Maya, SketchUp, asset stores), read by ufbx in metres and y up: a piece for
//! each node with a mesh, its transform kept apart, every UV set and the vertex colours, the
//! materials with their pictures (inside the file or beside it).

use std::path::Path;

use glam::{Mat4, Vec2, Vec3};

use super::scene::{Kind, Mat, Piece, Scene, Texture};
use super::Progress;
use crate::i18n::tr;
use crate::models::pack_orm;

fn mat4(m: &ufbx::Matrix) -> Mat4 {
    let f = |v: f64| v as f32;
    Mat4::from_cols_array(&[f(m.m00), f(m.m10), f(m.m20), 0.0, f(m.m01), f(m.m11), f(m.m21), 0.0, f(m.m02), f(m.m12), f(m.m22), 0.0, f(m.m03), f(m.m13), f(m.m23), 1.0])
}

pub fn load(path: &Path, progress: &Progress) -> anyhow::Result<Scene> {
    let report = |p: &ufbx::Progress| {
        progress.set(tr("Reading the model", "Чтение модели"), 0.7 * p.bytes_read as f32 / (p.bytes_total.max(1)) as f32);
        ufbx::ProgressResult::Continue
    };
    let opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        generate_missing_normals: false,
        progress_cb: ufbx::ProgressCb::Ref(&report),
        ..Default::default()
    };
    let root = ufbx::load_file(&path.to_string_lossy(), opts).map_err(|e| anyhow::anyhow!("FBX: {}", e.description.as_ref() as &str))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut scene = Scene::new(Kind::Model);
    scene.metres_per_unit = Some(1.0);
    let mut ids: Vec<u32> = Vec::new();
    // (each picture read once, by the file or the texture it is in)
    let mut cache: Vec<(u32, Option<Texture>)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut tex_of = |t: &Option<ufbx::Ref<ufbx::Texture>>| -> Option<(Texture, String)> {
        let t = t.as_ref()?;
        let id = t.element.element_id;
        if let Some((_, x)) = cache.iter().find(|(i, _)| *i == id) {
            return x.clone().map(|x| (x, t.uv_set.to_string()));
        }
        let names = [t.relative_filename.as_ref() as &str, t.filename.as_ref(), t.absolute_filename.as_ref()];
        let file = names.iter().filter(|f| !f.is_empty()).find_map(|f| super::from_obj::find_file(f, &[dir]));
        let stem = names.iter().find(|f| !f.is_empty()).and_then(|f| Path::new(&f.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| format!("texture{id}"));
        let content: &[u8] = &t.content;
        // (a picture inside the file is the one written, even if a file of its name is beside it)
        let file = if content.is_empty() { file } else { None };
        let x = crate::models::picture(Some(content), file.as_deref()).map(|img| Texture::new(file, &stem, img));
        if x.is_none() {
            warnings.push(format!("{} {stem}", tr("Texture not found:", "Текстура не найдена:")));
        }
        cache.push((id, x.clone()));
        x.map(|x| (x, t.uv_set.to_string()))
    };
    // (the UV set each material's texture names)
    let mut uv_names: Vec<String> = Vec::new();
    let mut material = |mat: Option<&ufbx::Material>, mats: &mut Vec<Mat>, uv_names: &mut Vec<String>| -> u32 {
        let id = mat.map(|x| x.element.element_id).unwrap_or(u32::MAX);
        if let Some(i) = ids.iter().position(|x| *x == id) {
            return i as u32;
        }
        ids.push(id);
        let Some(x) = mat else {
            mats.push(Mat::default());
            uv_names.push(String::new());
            return (mats.len() - 1) as u32;
        };
        let (p, f) = (&x.pbr, &x.fbx);
        let c = if p.base_color.has_value { p.base_color.value_vec4 } else { f.diffuse_color.value_vec4 };
        let base = tex_of(&p.base_color.texture).or_else(|| tex_of(&f.diffuse_color.texture));
        let normal = tex_of(&p.normal_map.texture).or_else(|| tex_of(&f.normal_map.texture)).map(|(t, _)| (t, true));
        let (rough, metal, ao) = (tex_of(&p.roughness.texture).map(|t| t.0), tex_of(&p.metalness.texture).map(|t| t.0), tex_of(&p.ambient_occlusion.texture).map(|t| t.0));
        let rf = if p.roughness.has_value { p.roughness.value_vec4.x as f32 } else { 0.8 };
        let mf = if p.metalness.has_value { p.metalness.value_vec4.x as f32 } else { 0.0 };
        let orm = base.as_ref().filter(|_| rough.is_some() || metal.is_some() || ao.is_some()).map(|(b, _)| {
            let img = pack_orm(ao.as_ref().map(|i| (&*i.img, 0)), (rough.as_ref().map(|i| (&*i.img, 0)), if rough.is_some() { 1.0 } else { rf }), (metal.as_ref().map(|i| (&*i.img, 0)), if metal.is_some() { 1.0 } else { mf }));
            Texture::new(None, &format!("{}_orm", b.stem), img)
        });
        let opacity = if p.opacity.has_value { p.opacity.value_vec4.x as f32 } else { 1.0 };
        let e = if p.emission_color.has_value { p.emission_color.value_vec4 } else { f.emission_color.value_vec4 };
        let ef = if p.emission_factor.has_value { p.emission_factor.value_vec4.x } else { 1.0 };
        uv_names.push(base.as_ref().map(|b| b.1.clone()).unwrap_or_default());
        mats.push(Mat {
            name: x.element.name.to_string(),
            color: [c.x as f32, c.y as f32, c.z as f32, opacity.clamp(0.0, 1.0)],
            base: base.map(|b| b.0),
            normal,
            orm,
            emissive: [(e.x * ef) as f32, (e.y * ef) as f32, (e.z * ef) as f32],
            alpha: if opacity < 0.98 { Some(2) } else { None },
            double_sided: x.features.double_sided.enabled,
            ..Default::default()
        });
        (mats.len() - 1) as u32
    };
    let mut tri = vec![0u32; 64];
    let nodes = root.nodes.len().max(1);
    for (ni, node) in root.nodes.iter().enumerate() {
        progress.set(tr("Reading the model", "Чтение модели"), 0.7 + 0.25 * ni as f32 / nodes as f32);
        let Some(mesh) = node.mesh.as_ref() else { continue };
        let mut p = Piece { name: node.element.name.to_string(), transform: mat4(&node.geometry_to_world), ..Default::default() };
        let sets: Vec<&ufbx::UvSet> = mesh.uv_sets.iter().collect();
        p.uvs = vec![Vec::new(); sets.len()];
        tri.resize(mesh.max_face_triangles * 3, 0);
        for (fi, face) in mesh.faces.iter().enumerate() {
            let n = mesh.triangulate_face(&mut tri, *face) as usize;
            let mi = mesh.face_material.get(fi).copied().unwrap_or(0) as usize;
            let mat = node.materials.get(mi).or_else(|| mesh.materials.get(mi)).map(|r| &**r);
            let mat = material(mat, &mut scene.mats, &mut uv_names);
            for t in tri[..n * 3].as_chunks::<3>().0 {
                let b = p.positions.len() as u32;
                for &i in t {
                    let i = i as usize;
                    let q = mesh.vertex_position[i];
                    p.positions.push(Vec3::new(q.x as f32, q.y as f32, q.z as f32));
                    if mesh.vertex_normal.exists {
                        let nn = mesh.vertex_normal[i];
                        p.normals.push(Vec3::new(nn.x as f32, nn.y as f32, nn.z as f32));
                    }
                    for (k, s) in sets.iter().enumerate() {
                        // (FBX's v runs up the picture, DirectX's down)
                        let uv = if s.vertex_uv.exists { s.vertex_uv[i] } else { ufbx::Vec2 { x: 0.0, y: 0.0 } };
                        p.uvs[k].push(Vec2::new(uv.x as f32, 1.0 - uv.y as f32));
                    }
                    if mesh.vertex_color.exists {
                        let c = mesh.vertex_color[i];
                        p.colors.push([c.x as f32, c.y as f32, c.z as f32, c.w as f32]);
                    }
                }
                p.tris.push([b, b + 1, b + 2]);
                p.tri_mat.push(mat);
            }
        }
        // (the set a material's texture names, where it names one)
        for (m, name) in scene.mats.iter_mut().zip(&uv_names) {
            if let Some(k) = sets.iter().position(|s| !name.is_empty() && s.name.as_ref() as &str == name.as_str()) {
                m.uv_set = k;
            }
        }
        if !p.tris.is_empty() {
            scene.pieces.push(p);
        }
    }
    scene.warnings.extend(warnings);
    if scene.pieces.is_empty() {
        anyhow::bail!("{}", tr("The FBX file has no meshes", "В файле FBX нет мешей"));
    }
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ASCII FBX of one triangle in centimetres, 5 m off by its node, with UVs and vertex
    /// colours, and a red material.
    const TRI: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",1
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",2
		P: "FrontAxisSign", "int", "Integer", "",1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}
Objects:  {
	Geometry: 1000, "Geometry::tri", "Mesh" {
		Vertices: *9 {
			a: 0,0,0,100,0,0,0,100,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
		LayerElementUV: 0 {
			Version: 101
			Name: "map1"
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			UV: *6 {
				a: 0,0,1,0,0,1
			}
		}
		LayerElementColor: 0 {
			Version: 101
			Name: "col"
			MappingInformationType: "ByPolygonVertex"
			ReferenceInformationType: "Direct"
			Colors: *12 {
				a: 0,0,1,1,0,0,1,1,0,0,1,1
			}
		}
		Layer: 0 {
			Version: 100
			LayerElement:  {
				Type: "LayerElementUV"
				TypedIndex: 0
			}
			LayerElement:  {
				Type: "LayerElementColor"
				TypedIndex: 0
			}
		}
	}
	Model: 2000, "Model::tri", "Mesh" {
		Version: 232
		Properties70:  {
			P: "Lcl Translation", "Lcl Translation", "", "A",500,0,0
		}
	}
	Material: 3000, "Material::red", "" {
		Version: 102
		ShadingModel: "phong"
		Properties70:  {
			P: "DiffuseColor", "Color", "", "A",1,0,0
		}
	}
}
Connections:  {
	C: "OO",2000,0
	C: "OO",1000,2000
	C: "OO",3000,2000
}
"#;

    #[test]
    fn an_fbx_comes_in_metres_with_its_node_colours_and_material() {
        let dir = std::env::temp_dir().join(format!("om-fbx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tri.fbx"), TRI).unwrap();
        let s = load(&dir.join("tri.fbx"), &Progress::default()).unwrap();
        assert_eq!(s.pieces.len(), 1);
        let p = &s.pieces[0];
        let world: Vec<Vec3> = p.positions.iter().map(|q| p.transform.transform_point3(*q)).collect();
        let xs: Vec<f32> = world.iter().map(|q| q.x).collect();
        assert!(xs.iter().any(|x| (x - 5.0).abs() < 1e-4) && xs.iter().any(|x| (x - 6.0).abs() < 1e-4), "{world:?}");
        assert_eq!(p.uvs.len(), 1);
        // (v turned to run down)
        assert!(p.uvs[0].iter().any(|uv| (uv.y - 0.0).abs() < 1e-6) && p.uvs[0].iter().any(|uv| (uv.y - 1.0).abs() < 1e-6));
        assert_eq!(p.colors[0], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(s.mats[0].name, "red");
        assert!(s.mats[0].color[0] > 0.99 && s.mats[0].color[1] < 0.01);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
