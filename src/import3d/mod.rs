//! Models, pictures and drawings imported as scenery objects, with options: a file is read
//! once into a `Scene` (in its own frame and units), the options make an object of it
//! (`build`) as often as they change, and the object is written into the content folder: a
//! `.x` mesh for each part, its textures, the `.sco`, and its openMapper source so it can be
//! edited further.
//!
//! * `.obj` (with `.mtl`), `.gltf` / `.glb`, `.fbx`, `.stl`, `.ply`: 3D models;
//! * `.png .jpg .bmp .tga .dds .webp .tif`: a sign, a decal or a standee of the picture;
//! * `.svg`: a drawing filled, flat or extruded.
//!
//! The import dialog (`dialog`) shows them with a preview; a file dropped with no dialog (a
//! folder of models, the command line) comes in with the options last used for its kind.

pub mod build;
pub mod dialog;
pub mod from_fbx;
pub mod from_gltf;
pub mod from_obj;
pub mod from_picture;
pub mod from_ply;
pub mod from_stl;
pub mod from_svg;
pub mod options;
pub mod preview;
pub mod scene;
pub mod textures;

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::i18n::tr;
use crate::import::Report;

/// The endings the importer makes objects of (besides OMSI's own `.x` and `.o3d`).
pub const MODELS: [&str; 6] = ["obj", "gltf", "glb", "fbx", "stl", "ply"];
pub const PICTURES: [&str; 9] = ["png", "jpg", "jpeg", "bmp", "tga", "dds", "webp", "tif", "tiff"];
pub const DRAWINGS: [&str; 1] = ["svg"];

pub fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Whether the importer makes an object of this file (with the dialog).
pub fn takes(p: &Path) -> bool {
    let e = ext_of(p);
    p.is_file() && (MODELS.contains(&e.as_str()) || PICTURES.contains(&e.as_str()) || DRAWINGS.contains(&e.as_str()))
}

/// The kind of file the options are remembered for.
pub fn format_of(p: &Path) -> &'static str {
    match ext_of(p).as_str() {
        "obj" => "obj",
        "gltf" | "glb" => "gltf",
        "fbx" => "fbx",
        "stl" => "stl",
        "ply" => "ply",
        "svg" => "svg",
        _ => "picture",
    }
}

/// How far a job on another thread got, and whether it is to stop.
#[derive(Default)]
pub struct Progress {
    state: Mutex<(String, f32)>,
    cancel: AtomicBool,
}

impl Progress {
    pub fn set(&self, what: &str, fraction: f32) {
        if let Ok(mut s) = self.state.lock() {
            if s.0 != what {
                s.0 = what.to_string();
            }
            s.1 = fraction.clamp(0.0, 1.0);
        }
    }

    pub fn get(&self) -> (String, f32) {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Read a file into a scene.
pub fn load(path: &Path, progress: &Progress) -> anyhow::Result<scene::Scene> {
    match ext_of(path).as_str() {
        "obj" => from_obj::load(path, progress),
        "gltf" | "glb" => from_gltf::load(path, progress),
        "fbx" => from_fbx::load(path, progress),
        "stl" => from_stl::load(path, progress),
        "ply" => from_ply::load(path, progress),
        "svg" => from_svg::load(path),
        e if PICTURES.contains(&e) => from_picture::load(path),
        _ => anyhow::bail!("{}", tr("openMapper cannot import this kind of file", "Этот тип файла не импортируется")),
    }
}

/// Where an object of this name goes, below `Sceneryobjects\<folder>`: a name not taken yet.
pub fn target_rel(content: &Path, folder: &str, name: &str) -> String {
    let folder: Vec<String> = folder.split(['\\', '/']).map(str::trim).filter(|s| !s.is_empty() && *s != "." && *s != "..").map(crate::editable::safe_name).collect();
    let folder = if folder.is_empty() { options::DEFAULT_FOLDER.to_string() } else { folder.join("\\") };
    let base = crate::editable::safe_name(name);
    let taken = |n: &str| omsi_cfg::resolve_path(content, &format!("Sceneryobjects\\{folder}\\{n}")).exists();
    let n = openmapper_mesh::free_name(&base, taken).replace('.', "_");
    format!("Sceneryobjects\\{folder}\\{n}\\{n}.sco")
}

/// Write a built object: its textures, then its meshes and `.sco` (`editable::save`).
pub fn write(built: &build::Built, content: &Path, rel: &str, name: &str, o: &options::Options, progress: &Progress) -> anyhow::Result<Report> {
    if built.model.parts.iter().all(|p| p.mesh.is_empty()) {
        anyhow::bail!("{}", tr("The model has no triangles", "В модели нет треугольников"));
    }
    let roots = crate::install::Roots { omsi: Default::default(), content: content.to_path_buf() };
    let (dir, _) = crate::editable::folder_of(&roots, rel);
    let n = built.textures.len().max(1);
    let copied = textures::write_all(&dir.join("texture"), &built.textures, &|i| progress.set(tr("Writing the textures", "Запись текстур"), 0.1 + 0.7 * i as f32 / n as f32))?;
    progress.set(tr("Writing the meshes", "Запись мешей"), 0.85);
    let mut src = crate::editable::Source { name: name.to_string(), model: built.model.clone(), collision: o.collision, ..Default::default() };
    crate::editable::merge_materials(&mut src.model);
    crate::editable::save(&roots, rel, &src)?;
    progress.set(tr("Done", "Готово"), 1.0);
    Ok(Report { copied: copied + src.model.parts.len(), objects: vec![rel.to_string()], message: format!("{} {name}", tr("Imported:", "Импортировано:")) })
}

/// Import a file with the given options, no dialog asked: a folder of models, a mod's models,
/// the command line.
pub fn import_file(path: &Path, content: &Path, o: &options::Options) -> anyhow::Result<Report> {
    let progress = Progress::default();
    let scene = load(path, &progress)?;
    let built = build::build(&scene, o, &[]);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
    let rel = target_rel(content, &o.folder, &stem);
    write(&built, content, &rel, &stem, o, &progress)
}

/// [`import_file`] with the options last used for its kind of file.
pub fn import_remembered(path: &Path, content: &Path) -> anyhow::Result<Report> {
    let o = options::Remembered::load().get(format_of(path));
    import_file(path, content, &o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("om-i3d-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The object as openOMSI reads it back: its `.sco`'s meshes and their materials.
    fn read_back(content: &Path, rel: &str) -> (String, Vec<omsi_o3d::Mesh>) {
        let sco = omsi_cfg::resolve_path(content, rel);
        let text = omsi_cfg::decode_text(&std::fs::read(&sco).unwrap());
        let lines: Vec<&str> = text.lines().collect();
        let meshes = lines.iter().enumerate().filter(|(_, l)| l.trim() == "[mesh]").map(|(i, _)| omsi_o3d::load_mesh(&sco.parent().unwrap().join("model").join(lines[i + 1].trim())).unwrap()).collect();
        (text, meshes)
    }

    #[test]
    fn a_gltf_comes_in_as_an_object_with_its_texture_as_dds() {
        let dir = temp("gltf");
        let content = dir.join("content");
        let gltf = from_gltf::tests::triangle(&dir, None);
        let o = options::Options { tex_format: options::TexFormat::Dds, power_of_two: options::PowerOfTwo::Nearest, folder: "Mine\\Props".into(), collision: true, ..Default::default() };
        let r = import_file(&gltf, &content, &o).unwrap();
        assert_eq!(r.objects[0], "Sceneryobjects\\Mine\\Props\\tri\\tri.sco");
        let (sco, meshes) = read_back(&content, &r.objects[0]);
        assert!(sco.contains("[collision_mesh]") && sco.contains("[fixed]"), "{sco}");
        // (double-sided in the file: the triangle back to back)
        assert_eq!(meshes[0].triangles.len(), 2);
        let tex = &meshes[0].materials[0].texture;
        assert!(tex.ends_with(".dds"), "{tex}");
        let dds = std::fs::read(omsi_cfg::resolve_path(&content, &r.objects[0]).parent().unwrap().join("texture").join(tex)).unwrap();
        assert_eq!(&dds[84..88], b"DXT1");
        // a second import of the same name does not overwrite the first
        let r2 = import_file(&gltf, &content, &o).unwrap();
        assert_ne!(r2.objects[0], r.objects[0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_and_a_drawing_come_in_as_objects_openomsi_reads() {
        let dir = temp("pic");
        let content = dir.join("content");
        image::RgbaImage::from_fn(30, 10, |x, _| image::Rgba([200, 0, 0, if x < 15 { 255 } else { 0 }])).save(dir.join("sign.png")).unwrap();
        let mut o = options::Options::for_format("picture");
        o.picture.width = 3.0;
        let r = import_file(&dir.join("sign.png"), &content, &o).unwrap();
        let (sco, meshes) = read_back(&content, &r.objects[0]);
        // cut out, both sides, the picture brought to 32 by 8
        assert!(sco.contains("[matl_alpha]\r\n1"), "{sco}");
        assert_eq!(meshes[0].triangles.len(), 4);
        let png = omsi_cfg::resolve_path(&content, &r.objects[0]).parent().unwrap().join("texture").join(&meshes[0].materials[0].texture);
        assert_eq!(image::image_dimensions(&png).unwrap(), (32, 8));
        let xs: Vec<f32> = meshes[0].vertices.iter().map(|v| v.position.x).collect();
        assert!((xs.iter().cloned().fold(f32::MIN, f32::max) - 1.5).abs() < 1e-4);
        std::fs::write(dir.join("logo.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="5" fill="blue"/><rect x="0" y="0" width="2" height="2" fill="#00ff00"/></svg>"##).unwrap();
        let mut o = options::Options::for_format("svg");
        o.drawing.thickness = 0.05;
        let r = import_file(&dir.join("logo.svg"), &content, &o).unwrap();
        let (_, meshes) = read_back(&content, &r.objects[0]);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].materials.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_target_folder_cannot_climb_out_of_sceneryobjects() {
        let dir = temp("rel");
        assert_eq!(target_rel(&dir, "..\\..\\Windows", "a b"), "Sceneryobjects\\Windows\\a_b\\a_b.sco");
        assert_eq!(target_rel(&dir, "", "x"), "Sceneryobjects\\openMapper\\Imported\\x\\x.sco");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
