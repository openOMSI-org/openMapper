//! The import's options, and the ones last used for each kind of file (kept beside openMapper's
//! settings, so an `.fbx` from 3ds Max comes in as the last one did).

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::scene::Up;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    /// As the file says (FBX, glTF), or metres.
    Auto,
    M,
    Cm,
    Mm,
    Inch,
    Foot,
}

impl Unit {
    pub fn metres(self, file: Option<f32>) -> f32 {
        match self {
            Unit::Auto => file.unwrap_or(1.0),
            Unit::M => 1.0,
            Unit::Cm => 0.01,
            Unit::Mm => 0.001,
            Unit::Inch => 0.0254,
            Unit::Foot => 0.3048,
        }
    }
}

/// One of the six axis directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dir {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl Dir {
    pub const ALL: [Dir; 6] = [Dir::PosX, Dir::NegX, Dir::PosY, Dir::NegY, Dir::PosZ, Dir::NegZ];

    pub fn vec(self) -> glam::Vec3 {
        match self {
            Dir::PosX => glam::Vec3::X,
            Dir::NegX => glam::Vec3::NEG_X,
            Dir::PosY => glam::Vec3::Y,
            Dir::NegY => glam::Vec3::NEG_Y,
            Dir::PosZ => glam::Vec3::Z,
            Dir::NegZ => glam::Vec3::NEG_Z,
        }
    }

    pub fn label(self) -> &'static str {
        ["+X", "−X", "+Y", "−Y", "+Z", "−Z"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Normals {
    /// The file's: smooth where they are, its hard edges kept, faces turned to agree with them.
    File,
    Smooth,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pivot {
    /// Where the file has it.
    Keep,
    /// The middle of its footprint, at its lowest point: it stands on the ground.
    BottomCentre,
    Centre,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grouping {
    /// A mesh of the object for each piece of the file.
    Separate,
    /// One mesh.
    Merge,
    /// A mesh for each material.
    ByMaterial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TexFormat {
    /// Copied as they are where OMSI 2 reads them, the others as PNG.
    Keep,
    Png,
    /// Compressed (DXT1 / DXT5) with mipmaps: what OMSI 2 loads fastest.
    Dds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerOfTwo {
    Off,
    Nearest,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlphaMode {
    /// From the file, or from the picture's own alpha.
    Auto,
    Opaque,
    CutOut,
    Blend,
}

impl AlphaMode {
    /// OMSI's `[matl_alpha]` number, or what `auto` says.
    pub fn resolve(self, auto: u8) -> u8 {
        match self {
            AlphaMode::Auto => auto,
            AlphaMode::Opaque => 0,
            AlphaMode::CutOut => 1,
            AlphaMode::Blend => 2,
        }
    }
}

/// How a picture stands on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureMode {
    /// Upright, a flat board: a sign, a poster, a billboard.
    Sign,
    /// Flat on the ground: markings, a manhole, a puddle.
    Decal,
    /// Upright and cut to the picture's outline, with a thickness.
    Standee,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureOptions {
    pub mode: PictureMode,
    /// Metres.
    pub width: f32,
    pub height: f32,
    pub keep_aspect: bool,
    pub alpha: AlphaMode,
    pub double_sided: bool,
    /// Metres (a standee's).
    pub thickness: f32,
    /// How high a sign's lower edge is above the ground (metres).
    pub lift: f32,
}

impl Default for PictureOptions {
    fn default() -> Self {
        PictureOptions { mode: PictureMode::Sign, width: 2.0, height: 3.0, keep_aspect: true, alpha: AlphaMode::Auto, double_sided: true, thickness: 0.12, lift: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrawingMode {
    /// Lying on the ground.
    Flat,
    /// Standing up, as a sign.
    Upright,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawingOptions {
    pub mode: DrawingMode,
    /// The drawing's width in metres (its height follows).
    pub width: f32,
    /// Extruded this thick (metres); 0: flat.
    pub thickness: f32,
    /// The lines (strokes) as well as the filled shapes.
    pub strokes: bool,
    pub double_sided: bool,
}

impl Default for DrawingOptions {
    fn default() -> Self {
        DrawingOptions { mode: DrawingMode::Upright, width: 2.0, thickness: 0.0, strokes: true, double_sided: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub unit: Unit,
    pub scale: f32,
    /// None: as the file says.
    pub up: Option<Up>,
    /// Where the model's front looks in the file (it is turned to look south, −Y, as an object
    /// placed unturned does); None: the format's custom.
    pub front: Option<Dir>,
    pub flip_faces: bool,
    pub normals: Normals,
    pub double_sided: bool,
    pub pivot: Pivot,
    pub grouping: Grouping,
    /// The pieces where the file puts them (its node transforms), or each at the origin.
    pub transforms: bool,
    /// None: the one each material's texture uses.
    pub uv_set: Option<usize>,
    /// Vertex colours of untextured materials made into a small palette texture (OMSI shows no
    /// vertex colours).
    pub vertex_colors: bool,
    pub tex_format: TexFormat,
    pub power_of_two: PowerOfTwo,
    /// The longest side a texture may have (0: any).
    pub max_size: u32,
    pub collision: bool,
    /// Below `Sceneryobjects`.
    pub folder: String,
    pub picture: PictureOptions,
    pub drawing: DrawingOptions,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            unit: Unit::Auto,
            scale: 1.0,
            up: None,
            front: None,
            flip_faces: false,
            normals: Normals::File,
            double_sided: false,
            pivot: Pivot::BottomCentre,
            grouping: Grouping::Separate,
            transforms: true,
            uv_set: None,
            vertex_colors: true,
            tex_format: TexFormat::Keep,
            power_of_two: PowerOfTwo::Off,
            max_size: 2048,
            collision: false,
            folder: DEFAULT_FOLDER.into(),
            picture: PictureOptions::default(),
            drawing: DrawingOptions::default(),
        }
    }
}

pub const DEFAULT_FOLDER: &str = "openMapper\\Imported";

impl Options {
    /// The first time a kind of file is imported: what suits it.
    pub fn for_format(format: &str) -> Options {
        let mut o = Options::default();
        if format == "stl" {
            // (3D printing's: millimetres, z up)
            o.unit = Unit::Mm;
            o.up = Some(Up::Z);
            o.normals = Normals::Smooth;
        }
        if format == "picture" {
            // (a picture is drawn on both faces of one board: OMSI 2 power-of-two textures)
            o.power_of_two = PowerOfTwo::Nearest;
        }
        o
    }

    /// The model's frame turned into the map's (x east, y north, z up): up to up, front to
    /// south.
    pub fn axes(&self, file_up: Up) -> glam::Mat3 {
        let up = self.up.unwrap_or(file_up);
        let u = match up {
            Up::Y => glam::Vec3::Y,
            Up::Z => glam::Vec3::Z,
        };
        // (glTF's and OBJ's front looks along +Z, Blender's along −Y)
        let f = self.front.map(|d| d.vec()).filter(|f| f.dot(u).abs() < 0.5).unwrap_or(match up {
            Up::Y => glam::Vec3::Z,
            Up::Z => glam::Vec3::NEG_Y,
        });
        let r = u.cross(f);
        let file = glam::Mat3::from_cols(r, f, u);
        let map = glam::Mat3::from_cols(glam::Vec3::X, glam::Vec3::NEG_Y, glam::Vec3::Z);
        map * file.transpose()
    }
}

/// The options last used, by kind of file.
#[derive(Default, Serialize, Deserialize)]
pub struct Remembered {
    #[serde(default)]
    pub by_format: HashMap<String, Options>,
}

impl Remembered {
    fn path() -> PathBuf {
        crate::install::openomsi_data_dir().join("openmapper-import.json")
    }

    pub fn load() -> Remembered {
        // (the checks import with the defaults, whatever whoever runs them chose)
        if cfg!(test) {
            return Remembered::default();
        }
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn get(&self, format: &str) -> Options {
        self.by_format.get(format).cloned().unwrap_or_else(|| Options::for_format(format))
    }

    pub fn keep(&mut self, format: &str, o: &Options) {
        self.by_format.insert(format.to_string(), o.clone());
        // (a check run leaves the settings of whoever uses openMapper alone)
        if std::env::var_os("OPENMAPPER_SHOT").is_some() || cfg!(test) {
            return;
        }
        let _ = std::fs::create_dir_all(crate::install::openomsi_data_dir());
        if let Ok(s) = serde_json::to_string_pretty(self)
            && let Err(e) = crate::doc::safe::write_atomic(&Self::path(), s.as_bytes())
        {
            log::warn!("{}: {e}", Self::path().display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn a_y_up_model_turns_as_obj_files_always_did_and_z_up_stays() {
        let o = Options::default();
        // (x, y, z) of an .obj > (x, −z, y) on the map
        let m = o.axes(Up::Y);
        assert!((m * Vec3::new(1.0, 2.0, 3.0) - Vec3::new(1.0, -3.0, 2.0)).length() < 1e-6);
        // Blender's frame is the map's
        let m = o.axes(Up::Z);
        assert!((m * Vec3::new(1.0, 2.0, 3.0) - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6);
        // a front of +X turns to look south, and the result is a turn, not a mirror
        let o = Options { front: Some(Dir::PosX), up: Some(Up::Z), ..Default::default() };
        let m = o.axes(Up::Y);
        assert!((m * Vec3::X - Vec3::NEG_Y).length() < 1e-6 && (m * Vec3::Z - Vec3::Z).length() < 1e-6);
        assert!((m.determinant() - 1.0).abs() < 1e-6);
        // (a front along the up axis is no front: the custom one is taken)
        let o = Options { front: Some(Dir::PosY), up: Some(Up::Y), ..Default::default() };
        assert_eq!(o.axes(Up::Y), Options::default().axes(Up::Y));
    }

    #[test]
    fn settings_of_an_older_version_still_read() {
        let o: Options = serde_json::from_str(r#"{"scale": 2.0, "unit": "Cm"}"#).unwrap();
        assert_eq!(o.scale, 2.0);
        assert_eq!(o.unit, Unit::Cm);
        assert_eq!(o.folder, DEFAULT_FOLDER);
        assert!((Unit::Inch.metres(None) - 0.0254).abs() < 1e-7 && Unit::Auto.metres(Some(0.01)) == 0.01);
    }
}
