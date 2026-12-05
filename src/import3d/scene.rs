//! What a file holds once read, before any import option is applied: pieces in the file's own
//! frame and units, its materials, and its textures decoded. The options turn it into an
//! object (`build`) as often as they change, without reading the file again.

use std::path::PathBuf;
use std::sync::Arc;

use glam::{Mat4, Vec2, Vec3};

/// A picture a material uses: decoded, and the file it came from when there is one (so a file
/// OMSI 2 reads can be copied as it is).
#[derive(Clone)]
pub struct Texture {
    pub file: Option<PathBuf>,
    /// The name it is written under, without its ending.
    pub stem: String,
    pub img: Arc<image::RgbaImage>,
    /// How its alpha is to be used (`models::alpha_of`), found once.
    pub alpha: u8,
}

impl Texture {
    pub fn new(file: Option<PathBuf>, stem: &str, img: image::RgbaImage) -> Texture {
        let alpha = crate::models::alpha_of(&img);
        Texture { file, stem: stem.to_string(), img: Arc::new(img), alpha }
    }

    pub fn embedded(stem: &str, img: image::RgbaImage) -> Texture {
        Texture::new(None, stem, img)
    }

    /// The same picture (one file or one decoded image used by several materials).
    pub fn same(&self, other: &Texture) -> bool {
        match (&self.file, &other.file) {
            (Some(a), Some(b)) => a == b,
            _ => Arc::ptr_eq(&self.img, &other.img),
        }
    }
}

#[derive(Clone)]
pub struct Mat {
    pub name: String,
    /// Diffuse colour and opacity, as shown (not linear).
    pub color: [f32; 4],
    pub base: Option<Texture>,
    /// The normal map, and whether it is OpenGL's (green up).
    pub normal: Option<(Texture, bool)>,
    /// Occlusion, roughness and metalness in red, green and blue.
    pub orm: Option<Texture>,
    pub emissive: [f32; 3],
    pub specular: [f32; 3],
    pub power: f32,
    /// What the file says about transparency (0 opaque, 1 cut out, 2 blended); None: the
    /// texture's own alpha decides.
    pub alpha: Option<u8>,
    /// The UV set its colour texture is laid out by.
    pub uv_set: usize,
    /// Seen from both sides (a glTF's leaves): its faces are written twice, back to back.
    pub double_sided: bool,
}

impl Default for Mat {
    fn default() -> Mat {
        Mat { name: "Material".into(), color: [0.8, 0.8, 0.8, 1.0], base: None, normal: None, orm: None, emissive: [0.0; 3], specular: [0.1; 3], power: 10.0, alpha: None, uv_set: 0, double_sided: false }
    }
}

/// One piece of the file (a node, an object or group): triangles over its own vertices.
#[derive(Clone, Default)]
pub struct Piece {
    pub name: String,
    /// Where the file puts it (its node's transform, parents included).
    pub transform: Mat4,
    pub positions: Vec<Vec3>,
    /// Empty when the file has none.
    pub normals: Vec<Vec3>,
    /// Each UV set, a coordinate per vertex, v running down the picture (as DirectX).
    pub uvs: Vec<Vec<Vec2>>,
    /// Empty when the file has none.
    pub colors: Vec<[f32; 4]>,
    pub tris: Vec<[u32; 3]>,
    pub tri_mat: Vec<u32>,
}

/// The file's up axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Up {
    #[default]
    Y,
    Z,
}

/// What the file is made into.
#[derive(Clone)]
pub enum Kind {
    /// A 3D model: its pieces.
    Model,
    /// A picture: a sign, a decal or a standee made of it.
    Picture(Texture),
    /// An `.svg` drawing: its shapes filled (and extruded).
    Drawing(Arc<crate::import3d::from_svg::Drawing>),
}

pub struct Scene {
    pub kind: Kind,
    pub pieces: Vec<Piece>,
    pub mats: Vec<Mat>,
    /// What the file says (or the format's custom) about its frame and unit.
    pub up: Up,
    pub metres_per_unit: Option<f32>,
    /// What could not be read or will not come out as in the file.
    pub warnings: Vec<String>,
}

impl Scene {
    pub fn new(kind: Kind) -> Scene {
        Scene { kind, pieces: Vec::new(), mats: Vec::new(), up: Up::Y, metres_per_unit: None, warnings: Vec::new() }
    }

    #[cfg(test)]
    pub fn triangles(&self) -> usize {
        self.pieces.iter().map(|p| p.tris.len()).sum()
    }

    pub fn uv_sets(&self) -> usize {
        self.pieces.iter().map(|p| p.uvs.len()).max().unwrap_or(0)
    }

    pub fn has_colors(&self) -> bool {
        self.pieces.iter().any(|p| !p.colors.is_empty() && p.colors.iter().any(|c| c[0] < 0.99 || c[1] < 0.99 || c[2] < 0.99))
    }

    /// Node transforms other than none: only then is dropping them a choice.
    pub fn has_transforms(&self) -> bool {
        self.pieces.iter().any(|p| p.transform != Mat4::IDENTITY)
    }
}
