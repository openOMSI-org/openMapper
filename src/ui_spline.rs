//! Native OMSI `.sli` Spline Editor window:
//! - Interactive 2D cross-section editor with direct vertex/height/path/origin dragging,
//!   snapping, pan/zoom, and live dimension ruler
//! - Live curved / graded / canted 3D textured extruded preview with 3D face picking,
//!   color-coded 3D path ribbons & direction chevrons, wireframe sides, seasonal preview
//!   (Summer / Winter / Snow), and root origin markers
//! - Merge another `.sli` (auto-deduplicating textures and remapping indices)
//! - Always-visible bottom texture palette bar with one-click Assign
//! - Fast UV tools (Fit UVs, Mirror UVs, U nudge, U/V scale with aspect lock, visual UV bar)
//! - Height profiles (including auto-generation from profiles), Textures (`[scaleTexByLength]`,
//!   alpha, `patchwork_chain`), Profiles, Paths, Shifter, Raw `.sli` editor, Undo/Redo, and
//!   zero-restart reload / Use on map.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use glam::Vec3;

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::spline_edit::{
    HeightProfile, PatchworkChain, PreviewCurve, ProfilePnt, SliDoc, SliHistory, SliPath,
    SliProfile, SliTexture,
};
use crate::theme::pal;
use crate::ui::Action;
use crate::ui_tex::{TexCache, quad};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ViewMode {
    #[default]
    Preview2D,
    Preview3D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum EditorTab {
    Height,
    Textures,
    #[default]
    Profiles,
    Paths,
    Shifter,
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Season {
    #[default]
    Summer,
    Winter,
    Snow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selected {
    Profile(usize),
    HeightProfile(usize),
    Path(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UvSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag2D {
    ProfilePt { pi: usize, pti: usize },
    HeightPt { hpi: usize, is_end: bool },
    Path { pi: usize },
    Origin { target_x: f64, target_y: f64 },
}

pub struct SplineEditor {
    pub open: bool,
    doc: SliDoc,
    original: Option<SliDoc>,
    history: SliHistory,
    /// Currently open `.sli` file path on disk, if any.
    current_path: Option<PathBuf>,
    /// All `.sli` files in the currently opened folder (for quick switching).
    folder_slis: Vec<PathBuf>,
    /// Basename (lowercase) -> file path for textures found in opened/merged folders.
    folder_textures: HashMap<String, PathBuf>,
    /// Explicit per-texture filename overrides picked by the user.
    custom_textures: HashMap<String, PathBuf>,
    pics: TexCache,

    view: ViewMode,
    tab: EditorTab,
    selected: Option<Selected>,
    scroll_to_selected: bool,
    active_tex: usize,

    // 2D preview options & interaction
    show_paths: bool,
    show_profiles: bool,
    show_heights: bool,
    show_ruler: bool,
    show_sides: bool,
    snap_2d: bool,
    view_scale: f32,
    view_pan: Vec2,
    drag_2d: Option<Drag2D>,
    /// Frozen 2D bounds while dragging a handle so the view doesn't jump under the cursor.
    drag_bounds: Option<[f64; 4]>,
    drag_snap_pos: Option<Pos2>,

    // 3D orbit camera & live preview deformation
    orbit_theta: f32,
    orbit_phi: f32,
    orbit_dist: f32,
    preview: PreviewCurve,
    season: Season,

    // UV & Shifter controls
    uv_lock_aspect: bool,
    shift_x: f64,
    shift_z: f64,
    shift_paths: bool,
    keep_face_dir: bool,

    // Raw tab buffer
    raw_text: String,

    // Active UV picker drag state: (profile index, side)
    uv_drag: Option<(usize, UvSide)>,

    status: String,
    dirty: bool,
}

impl Default for SplineEditor {
    fn default() -> Self {
        let doc = SliDoc::default();
        let mut history = SliHistory::default();
        history.reset(doc.clone());
        Self {
            open: false,
            raw_text: String::new(),
            doc,
            original: None,
            history,
            current_path: None,
            folder_slis: Vec::new(),
            folder_textures: HashMap::new(),
            custom_textures: HashMap::new(),
            pics: TexCache::default(),
            view: ViewMode::Preview2D,
            tab: EditorTab::Profiles,
            selected: None,
            scroll_to_selected: false,
            active_tex: 0,
            show_paths: true,
            show_profiles: true,
            show_heights: true,
            show_ruler: true,
            show_sides: false,
            snap_2d: true,
            view_scale: 1.0,
            view_pan: Vec2::ZERO,
            drag_2d: None,
            drag_bounds: None,
            drag_snap_pos: None,
            orbit_theta: 0.45,
            orbit_phi: 1.05,
            orbit_dist: 18.0,
            preview: PreviewCurve::default(),
            season: Season::Summer,
            uv_lock_aspect: false,
            shift_x: 0.0,
            shift_z: 0.0,
            shift_paths: false,
            keep_face_dir: true,
            uv_drag: None,
            status: String::new(),
            dirty: false,
        }
    }
}

const PROFILE_COLORS: [Color32; 10] = [
    Color32::from_rgb(0x58, 0xa6, 0xff),
    Color32::from_rgb(0x3f, 0xb9, 0x50),
    Color32::from_rgb(0xd2, 0xa8, 0xff),
    Color32::from_rgb(0xf7, 0x8e, 0x64),
    Color32::from_rgb(0xff, 0xa6, 0x57),
    Color32::from_rgb(0x79, 0xc0, 0xff),
    Color32::from_rgb(0xff, 0x6b, 0x6b),
    Color32::from_rgb(0x4e, 0xcd, 0xc4),
    Color32::from_rgb(0xa8, 0x55, 0xf7),
    Color32::from_rgb(0x22, 0xc5, 0x5e),
];

fn path_color(kind: i32, selected: bool) -> Color32 {
    if selected {
        return Color32::from_rgb(0x40, 0xe8, 0xff);
    }
    match kind {
        1 => Color32::from_rgb(0x4c, 0xd1, 0x72), // Sidewalk / Pedestrian: green
        2 => Color32::from_rgb(0x52, 0x8c, 0xf5), // Rail: blue
        3 => Color32::from_rgb(0xbc, 0x80, 0xff), // Aircraft: violet
        _ => Color32::from_rgb(0xf5, 0xc6, 0x42), // Street / Road: yellow-amber
    }
}

impl SplineEditor {
    /// Open the window and load a spline by its OMSI relative path (e.g. `Splines\...\road.sli`).
    pub fn open_rel(&mut self, rel: &str, roots: Option<&Roots>) {
        self.open = true;
        if let Some(roots) = roots {
            let path = roots.resolve(rel);
            if path.is_file() {
                self.load_sli_path(&path, true);
                return;
            }
        }
        self.status = format!("{}: {rel}", tr("Could not find file", "Не удалось найти файл"));
    }

    /// Open a `.sli` file from disk, optionally scanning its parent folder for sibling `.sli`
    /// and `texture/` files.
    pub fn load_sli_path(&mut self, path: &Path, scan_folder: bool) {
        let Ok(bytes) = std::fs::read(path) else {
            self.status = format!("{}: {}", tr("Could not read file", "Не удалось прочитать файл"), path.display());
            return;
        };
        let text = omsi_cfg::decode_text(&bytes);
        if scan_folder {
            if let Some(dir) = path.parent() {
                self.scan_dir(dir, true);
            }
        }
        self.doc = SliDoc::parse(&text);
        self.original = Some(self.doc.clone());
        self.history.reset(self.doc.clone());
        self.raw_text = text;
        self.current_path = Some(path.to_path_buf());
        self.selected = None;
        self.active_tex = 0;
        self.view_pan = Vec2::ZERO;
        self.drag_2d = None;
        self.drag_bounds = None;
        self.dirty = false;
        self.status = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    }

    /// Merge another `.sli` file from disk into the current spline, auto-placing it adjacent
    /// to the right edge of the existing cross-section.
    fn merge_sli_path(&mut self, path: &Path) {
        let Ok(bytes) = std::fs::read(path) else {
            self.status = format!("{}: {}", tr("Could not read file", "Не удалось прочитать файл"), path.display());
            return;
        };
        if let Some(dir) = path.parent() {
            self.scan_dir(dir, false);
        }
        let text = omsi_cfg::decode_text(&bytes);
        let other = SliDoc::parse(&text);
        let dx = match (self.doc.x_bounds(), other.x_bounds()) {
            (Some((_, cur_max)), Some((other_min, _))) => cur_max - other_min,
            _ => 0.0,
        };
        let added = self.doc.merge_from(&other, dx, 0.0);
        if !added.is_empty() {
            self.selected = Some(Selected::Profile(added.start));
            self.tab = EditorTab::Profiles;
            self.scroll_to_selected = true;
        }
        self.commit_change();
        let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        self.status = format!("{}: {name}", tr("Merged spline", "Объединён сплайн"));
    }

    /// Open a folder containing `.sli` files and a `texture/` subfolder.
    fn load_folder(&mut self, dir: &Path) {
        self.scan_dir(dir, true);
        if let Some(first) = self.folder_slis.first().cloned() {
            self.load_sli_path(&first, false);
        } else {
            self.status = tr("No .sli file found in the chosen folder", "В выбранной папке нет файлов .sli").to_string();
        }
    }

    /// Scan `dir` for `.sli` files and textures (including `texture/` subfolder).
    fn scan_dir(&mut self, dir: &Path, clear: bool) {
        if clear {
            self.folder_slis.clear();
            self.folder_textures.clear();
        }
        let mut stack = vec![(dir.to_path_buf(), 0usize)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                    if depth < 2 && (name == "texture" || name == "textures") {
                        stack.push((p, depth + 1));
                    }
                } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                    let ext_l = ext.to_ascii_lowercase();
                    if clear && ext_l == "sli" && d == dir {
                        self.folder_slis.push(p);
                    } else if matches!(ext_l.as_str(), "png" | "bmp" | "dds" | "tga" | "jpg" | "jpeg") {
                        if let Some(base) = p.file_name().map(|f| f.to_string_lossy().to_ascii_lowercase()) {
                            self.folder_textures.entry(base).or_insert(p);
                        }
                    }
                }
            }
        }
        self.folder_slis.sort();
    }

    fn new_doc(&mut self) {
        let mut doc = SliDoc::default();
        doc.height_profiles.push(HeightProfile::default());
        doc.textures.push(SliTexture::default());
        doc.profiles.push(SliProfile::default());
        doc.paths.push(SliPath::default());
        self.doc = doc.clone();
        self.original = Some(doc.clone());
        self.history.reset(doc);
        self.raw_text = self.doc.to_sli(false);
        self.current_path = None;
        self.selected = None;
        self.active_tex = 0;
        self.view_pan = Vec2::ZERO;
        self.dirty = false;
        self.status = tr("New spline", "Новый сплайн").to_string();
    }

    fn commit_change(&mut self) {
        self.history.push(&self.doc);
        self.raw_text = self.doc.to_sli(false);
        self.dirty = true;
    }

    fn undo(&mut self) {
        if let Some(d) = self.history.undo() {
            self.doc = d;
            self.raw_text = self.doc.to_sli(false);
            self.selected = None;
            self.dirty = true;
        }
    }

    fn redo(&mut self) {
        if let Some(d) = self.history.redo() {
            self.doc = d;
            self.raw_text = self.doc.to_sli(false);
            self.selected = None;
            self.dirty = true;
        }
    }

    /// Resolve a texture filename referenced by this `.sli` to a concrete path on disk,
    /// optionally checking OMSI seasonal subfolders (`winter`, `wintersnow`, `winter_snowfall`).
    fn resolve_texture_for(&self, filename: &str, roots: Option<&Roots>, season: Season) -> Option<PathBuf> {
        let trimmed = filename.trim();
        if trimmed.is_empty() {
            return None;
        }
        let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).to_ascii_lowercase();

        let season_folders: &[&str] = match season {
            Season::Summer => &[],
            Season::Winter => &["Winter", "winter"],
            Season::Snow => &["WinterSnow", "winter_snowfall", "WinterSnowfall", "Winter"],
        };

        let check_dir = |tex_dir: &Path| -> Option<PathBuf> {
            for sf in season_folders {
                let sdir = omsi_cfg::resolve_path(tex_dir, sf);
                let p1 = omsi_cfg::resolve_path(&sdir, trimmed);
                if p1.is_file() {
                    return Some(p1);
                }
                let p2 = omsi_cfg::resolve_path(&sdir, &base);
                if p2.is_file() {
                    return Some(p2);
                }
            }
            None
        };

        if !season_folders.is_empty() {
            if let Some(dir) = self.current_path.as_ref().and_then(|p| p.parent()) {
                let tdir = omsi_cfg::resolve_path(dir, "texture");
                if let Some(p) = check_dir(&tdir) {
                    return Some(p);
                }
            }
            if let Some(roots) = roots {
                for r in roots.all() {
                    let tdir = omsi_cfg::resolve_path(r, "Texture");
                    if let Some(p) = check_dir(&tdir) {
                        return Some(p);
                    }
                }
            }
        }

        if let Some(p) = self.custom_textures.get(&base) {
            if p.is_file() {
                return Some(p.clone());
            }
        }
        if let Some(p) = self.folder_textures.get(&base) {
            if p.is_file() {
                return Some(p.clone());
            }
        }
        if let Some(dir) = self.current_path.as_ref().and_then(|p| p.parent()) {
            let p1 = omsi_cfg::resolve_path(&omsi_cfg::resolve_path(dir, "texture"), trimmed);
            if p1.is_file() {
                return Some(p1);
            }
            let p2 = omsi_cfg::resolve_path(&omsi_cfg::resolve_path(dir, "texture"), &base);
            if p2.is_file() {
                return Some(p2);
            }
            let p3 = omsi_cfg::resolve_path(dir, trimmed);
            if p3.is_file() {
                return Some(p3);
            }
        }
        if let Some(roots) = roots {
            for r in roots.all() {
                let p = omsi_cfg::resolve_path(&omsi_cfg::resolve_path(r, "Texture"), trimmed);
                if p.is_file() {
                    return Some(p);
                }
                let p2 = omsi_cfg::resolve_path(&omsi_cfg::resolve_path(r, "Texture"), &base);
                if p2.is_file() {
                    return Some(p2);
                }
            }
        }
        None
    }

    fn resolve_texture(&self, filename: &str, roots: Option<&Roots>) -> Option<PathBuf> {
        self.resolve_texture_for(filename, roots, Season::Summer)
    }

    fn save_to(&mut self, path: &Path, roots: Option<&Roots>, actions: &mut Vec<Action>) -> bool {
        let path = &writable(path, roots);
        let content = self.doc.to_sli(true);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match std::fs::write(path, content.as_bytes()) {
            Ok(()) => {
                self.current_path = Some(path.to_path_buf());
                self.original = Some(self.doc.clone());
                self.dirty = false;
                let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                self.status = format!("{}: {name}", tr("Saved", "Сохранено"));
                actions.push(Action::SplineSaved(path.to_path_buf()));
                true
            }
            Err(e) => {
                self.status = format!("{}: {e}", tr("Could not save", "Не удалось сохранить"));
                false
            }
        }
    }

    /// Show the Spline Editor floating window.
    pub fn window(&mut self, ctx: &egui::Context, roots: Option<&Roots>, selected_spline_rel: Option<&str>, actions: &mut Vec<Action>) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        let title_suffix = self
            .current_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|f| format!(" — {}{}", f.to_string_lossy(), if self.dirty { " *" } else { "" }))
            .unwrap_or_default();
        let title = format!("{}{title_suffix}", tr("Spline editor", "Редактор сплайнов"));

        egui::Window::new(title)
            .id(egui::Id::new("spline_editor_window"))
            .open(&mut open)
            .default_size(Vec2::new(1160.0, 740.0))
            .min_size(Vec2::new(780.0, 520.0))
            .resizable(true)
            .show(ctx, |ui| {
                if ui.ctx().memory(|m| m.focused().is_none()) || ui.rect_contains_pointer(ui.max_rect()) {
                    let (do_undo, do_redo) = ui.input(|i| {
                        let cmd = i.modifiers.command;
                        (
                            cmd && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                            cmd && (i.key_pressed(egui::Key::Y) || (i.key_pressed(egui::Key::Z) && i.modifiers.shift)),
                        )
                    });
                    if do_undo && self.history.can_undo() {
                        self.undo();
                    }
                    if do_redo && self.history.can_redo() {
                        self.redo();
                    }
                }

                self.show_toolbar(ui, roots, selected_spline_rel, actions);
                ui.separator();

                let avail = ui.available_size();
                let palette_h = 72.0;
                let status_h = 22.0;
                let body_h = (avail.y - palette_h - status_h - 18.0).max(200.0);
                let left_w = (avail.x * 0.56).clamp(320.0, avail.x - 320.0);
                let right_w = (avail.x - left_w - 10.0).max(300.0);

                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(left_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        self.show_preview_pane(ui, roots);
                    });
                    ui.separator();
                    ui.allocate_ui_with_layout(Vec2::new(right_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        self.show_editor_pane(ui, roots);
                    });
                });

                ui.separator();
                self.show_texture_palette(ui, roots);

                ui.separator();
                self.show_statusbar(ui, roots);
            });

        self.open = open;
    }

    fn show_toolbar(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>, selected_spline_rel: Option<&str>, actions: &mut Vec<Action>) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(icons::labelled(Icon::Folder, tr("Open folder…", "Открыть папку…"))).on_hover_text(tr("Open a spline folder and auto-load its .sli files and textures", "Открыть папку со сплайнами и автоматически загрузить .sli и текстуры")).clicked() {
                if let Some(dir) = rfd::FileDialog::new().set_title(tr("Open spline folder", "Открыть папку сплайнов")).pick_folder() {
                    self.load_folder(&dir);
                }
            }
            if ui.button(icons::labelled(Icon::Open, tr("Open .sli…", "Открыть .sli…"))).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter(tr("OMSI splines", "Сплайны OMSI"), &["sli"]).pick_file() {
                    self.load_sli_path(&f, true);
                }
            }
            if ui.button(icons::labelled(Icon::Merge, tr("Merge .sli…", "Объединить .sli…"))).on_hover_text(tr("Import another .sli spline and merge its profiles, textures and paths beside this one", "Импортировать другой .sli сплайн и объединить его профили, текстуры и пути рядом с текущим")).clicked() {
                let mut dlg = rfd::FileDialog::new().add_filter(tr("OMSI splines", "Сплайны OMSI"), &["sli"]);
                if let Some(dir) = self.current_path.as_ref().and_then(|p| p.parent()) {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(f) = dlg.pick_file() {
                    self.merge_sli_path(&f);
                }
            }
            if let Some(rel) = selected_spline_rel {
                if ui.button(icons::labelled(Icon::Road, tr("From map selection", "Из выделенного на карте"))).on_hover_text(rel).clicked() {
                    self.open_rel(rel, roots);
                }
            }
            if self.folder_slis.len() > 1 {
                let cur_name = self.current_path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let mut picked = None;
                egui::ComboBox::from_id_salt("sli_folder_picker").width(160.0).selected_text(cur_name).show_ui(ui, |ui| {
                    for p in &self.folder_slis {
                        let n = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                        if ui.selectable_label(self.current_path.as_ref() == Some(p), n).clicked() {
                            picked = Some(p.clone());
                        }
                    }
                });
                if let Some(p) = picked {
                    self.load_sli_path(&p, false);
                }
            }
            if ui.button(icons::labelled(Icon::NewFile, tr("New", "Новый"))).clicked() {
                self.new_doc();
            }
            ui.separator();
            if ui.add_enabled(self.history.can_undo(), egui::Button::new(icons::labelled(Icon::Undo, tr("Undo", "Отменить")))).clicked() {
                self.undo();
            }
            if ui.add_enabled(self.history.can_redo(), egui::Button::new(icons::labelled(Icon::Redo, tr("Redo", "Повторить")))).clicked() {
                self.redo();
            }
            if let Some(path) = self.current_path.clone() {
                if ui.button(icons::labelled(Icon::Refresh, tr("Reload", "Перезагрузить"))).clicked() {
                    self.load_sli_path(&path, true);
                }
            }
            ui.separator();
            if let Some(path) = self.current_path.clone() {
                if ui.button(icons::labelled(Icon::Save, tr("Save", "Сохранить"))).clicked() {
                    self.save_to(&path, roots, actions);
                }
            }
            if ui.button(icons::labelled(Icon::UploadFile, tr("Save as…", "Сохранить как…"))).clicked() {
                let mut dlg = rfd::FileDialog::new().add_filter(tr("OMSI splines", "Сплайны OMSI"), &["sli"]);
                if let Some(p) = &self.current_path {
                    if let Some(dir) = p.parent() {
                        dlg = dlg.set_directory(dir);
                    }
                    if let Some(name) = p.file_name() {
                        dlg = dlg.set_file_name(name.to_string_lossy());
                    }
                } else if let Some(r) = roots {
                    let spl = r.content.join("Splines");
                    if spl.is_dir() {
                        dlg = dlg.set_directory(spl);
                    }
                    dlg = dlg.set_file_name("exported.sli");
                } else {
                    dlg = dlg.set_file_name("exported.sli");
                }
                if let Some(dest) = dlg.save_file() {
                    self.save_to(&dest, roots, actions);
                }
            }
            if let Some(path) = self.current_path.clone() {
                if ui.button(icons::labelled(Icon::Play, tr("Use on map", "Использовать на карте"))).on_hover_text(tr("Save changes, reload the spline library and pick this spline in the Roads tool", "Сохранить изменения, перезагрузить библиотеку и выбрать этот сплайн в инструменте дорог")).clicked() {
                    let ok = if self.dirty { self.save_to(&path, roots, actions) } else { true };
                    if ok {
                        // (the copy in the content folder, when the installation's was saved)
                        actions.push(Action::SplineUseOnMap(self.current_path.clone().unwrap_or(path)));
                    }
                }
            }
        });
    }

    fn show_preview_pane(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(self.view == ViewMode::Preview2D, icons::labelled(Icon::Line, tr("2D preview", "2D просмотр"))).clicked() {
                self.view = ViewMode::Preview2D;
            }
            if ui.selectable_label(self.view == ViewMode::Preview3D, icons::labelled(Icon::Model3d, tr("3D preview", "3D просмотр"))).clicked() {
                self.view = ViewMode::Preview3D;
            }
            ui.separator();
            ui.checkbox(&mut self.show_paths, tr("Paths", "Пути"));
            if self.view == ViewMode::Preview2D {
                ui.checkbox(&mut self.show_profiles, tr("Profiles", "Профили"));
                ui.checkbox(&mut self.show_heights, tr("Height profiles", "Профили высот"));
                ui.checkbox(&mut self.show_ruler, tr("Ruler", "Линейка"));
                ui.checkbox(&mut self.snap_2d, tr("Snap", "Привязка")).on_hover_text(tr("Snap dragged vertices to nearby points or 0.05 m grid (hold Ctrl to disable)", "Притягивать вершины к соседним точкам или сетке 0.05 м (Ctrl — отключить)"));
                ui.add(egui::Slider::new(&mut self.view_scale, 0.2..=6.0).fixed_decimals(1).suffix("x"));
                if ui.small_button(tr("Reset view", "Сбросить вид")).clicked() {
                    self.view_scale = 1.0;
                    self.view_pan = Vec2::ZERO;
                }
            } else {
                ui.checkbox(&mut self.show_sides, tr("Wireframe", "Сетка"));
                ui.checkbox(&mut self.show_ruler, tr("Ruler", "Линейка"));
                let season_label = |s: Season| match s {
                    Season::Summer => tr("Summer", "Лето"),
                    Season::Winter => tr("Winter", "Зима"),
                    Season::Snow => tr("Snow", "Снег"),
                };
                egui::ComboBox::from_id_salt("sli_preview_season").width(76.0).selected_text(season_label(self.season)).show_ui(ui, |ui| {
                    for s in [Season::Summer, Season::Winter, Season::Snow] {
                        ui.selectable_value(&mut self.season, s, season_label(s));
                    }
                });
                if ui.small_button(tr("Reset view", "Сбросить вид")).clicked() {
                    self.orbit_theta = 0.45;
                    self.orbit_phi = 1.05;
                    self.orbit_dist = 18.0;
                }
            }
        });
        if self.view == ViewMode::Preview3D {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Length", "Длина")).small().color(pal().text_dim));
                ui.add(egui::DragValue::new(&mut self.preview.length).speed(0.5).range(4.0..=100.0).fixed_decimals(0).suffix(" m"));
                ui.label(RichText::new(tr("Radius", "Радиус")).small().color(pal().text_dim));
                ui.add(egui::DragValue::new(&mut self.preview.radius).speed(1.0).range(-500.0..=500.0).fixed_decimals(0).suffix(" m")).on_hover_text(tr("0 is straight; positive turns right, negative turns left", "0 — прямая; больше 0 — направо, меньше 0 — налево"));
                ui.label(RichText::new(tr("Grade", "Уклон")).small().color(pal().text_dim));
                ui.add(egui::DragValue::new(&mut self.preview.grade_start).speed(0.2).range(-20.0..=20.0).fixed_decimals(1).suffix("%"));
                ui.add(egui::DragValue::new(&mut self.preview.grade_end).speed(0.2).range(-20.0..=20.0).fixed_decimals(1).suffix("%"));
                ui.label(RichText::new(tr("cant", "вираж")).small().color(pal().text_dim));
                ui.add(egui::DragValue::new(&mut self.preview.cant_start).speed(0.2).range(-15.0..=15.0).fixed_decimals(1).suffix("°"));
                ui.add(egui::DragValue::new(&mut self.preview.cant_end).speed(0.2).range(-15.0..=15.0).fixed_decimals(1).suffix("°"));
                if ui.small_button(tr("Reset", "Сброс")).clicked() {
                    self.preview = PreviewCurve::default();
                }
            });
        }
        ui.add_space(3.0);
        let size = ui.available_size().max(Vec2::new(200.0, 180.0));
        match self.view {
            ViewMode::Preview2D => self.draw_2d(ui, size),
            ViewMode::Preview3D => self.draw_3d(ui, size, roots),
        }
    }

    fn compute_2d_bounds(&self) -> [f64; 4] {
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        let mut y_min = 0.0_f64;
        let mut y_max = f64::NEG_INFINITY;
        for prof in &self.doc.profiles {
            for pt in &prof.points {
                x_min = x_min.min(pt.x);
                x_max = x_max.max(pt.x);
                y_min = y_min.min(pt.y);
                y_max = y_max.max(pt.y);
            }
        }
        for hp in &self.doc.height_profiles {
            x_min = x_min.min(hp.x_start).min(hp.x_end);
            x_max = x_max.max(hp.x_start).max(hp.x_end);
            y_min = y_min.min(hp.h_start).min(hp.h_end);
            y_max = y_max.max(hp.h_start).max(hp.h_end);
        }
        for path in &self.doc.paths {
            x_min = x_min.min(path.x - path.width * 0.5);
            x_max = x_max.max(path.x + path.width * 0.5);
            y_max = y_max.max(path.z.max(0.5));
        }
        x_min = x_min.min(0.0);
        x_max = x_max.max(0.0);
        if !x_min.is_finite() || (x_max - x_min).abs() < 1e-4 {
            x_min = -5.0;
            x_max = 5.0;
        }
        if !y_max.is_finite() || (y_max - y_min).abs() < 1e-4 {
            y_min = 0.0;
            y_max = 1.0;
        }
        [x_min, x_max, y_min, y_max]
    }

    fn draw_2d(&mut self, ui: &mut egui::Ui, size: Vec2) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect(rect, 4.0, Color32::from_rgb(0x0d, 0x11, 0x17), Stroke::new(1.0, pal().border), StrokeKind::Inside);

        // Mouse wheel zoom & right/middle drag pan
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = if scroll > 0.0 { 1.12 } else { 1.0 / 1.12 };
                self.view_scale = (self.view_scale * factor).clamp(0.2, 6.0);
            }
        }
        if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
            self.view_pan += resp.drag_delta();
        }

        if self.doc.height_profiles.is_empty() && self.doc.profiles.is_empty() && self.doc.paths.is_empty() {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, tr("Open a .sli file or click New to start", "Откройте .sli или нажмите «Новый»"), egui::FontId::proportional(14.0), pal().text_dim);
            return;
        }

        let bounds = self.drag_bounds.unwrap_or_else(|| self.compute_2d_bounds());
        let [x_min, x_max, y_min, y_max] = bounds;

        let pad_top = 28.0_f64;
        let pad_bottom = if self.show_ruler { 48.0_f64 } else { 28.0_f64 };
        let pad_x = 36.0_f64;
        let w = rect.width() as f64;
        let h = rect.height() as f64;
        let scaled_w = (w * self.view_scale as f64 - pad_x * 2.0).max(20.0);
        let scaled_h = (h * self.view_scale as f64 - pad_top - pad_bottom).max(20.0);
        let aspect = (scaled_w / (x_max - x_min)).min(scaled_h / (y_max - y_min));
        let view_w = (x_max - x_min) * aspect;
        let view_h = (y_max - y_min) * aspect;
        let ox0 = rect.left() as f64 + (w - view_w) * 0.5 + self.view_pan.x as f64;
        let oy0 = rect.top() as f64 + (h - pad_bottom + pad_top - view_h) * 0.5 + self.view_pan.y as f64;

        let wx = |x: f64| (ox0 + (x - x_min) * aspect) as f32;
        let wy = |y: f64| (oy0 + (y_max - y) * aspect) as f32;
        let inv_x = |sx: f32| x_min + (sx as f64 - ox0) / aspect;
        let inv_y = |sy: f32| y_max - (sy as f64 - oy0) / aspect;

        // Grid
        let grid_step = |range: f64| -> f64 {
            let raw = (range / 10.0).max(0.1);
            10.0_f64.powf(raw.log10().ceil())
        };
        let gx_step = grid_step((x_max - x_min) / self.view_scale as f64);
        let gy_step = grid_step((y_max - y_min) / self.view_scale as f64);
        let grid_col = Color32::from_rgb(0x1c, 0x22, 0x30);
        let label_col = Color32::from_rgb(0x8b, 0x94, 0x9e);

        let vis_x0 = inv_x(rect.left());
        let vis_x1 = inv_x(rect.right());
        let vis_y0 = inv_y(rect.bottom());
        let vis_y1 = inv_y(rect.top());

        let mut gx = (vis_x0 / gx_step).ceil() * gx_step;
        let mut guard = 0;
        while gx <= vis_x1 + 1e-6 && guard < 200 {
            let px = wx(gx);
            p.line_segment([Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())], Stroke::new(1.0, grid_col));
            if gx.abs() > 1e-6 && !self.show_ruler {
                p.text(Pos2::new(px, rect.bottom() - 10.0), egui::Align2::CENTER_CENTER, format!("{gx:.1}m"), egui::FontId::proportional(10.0), label_col);
            }
            gx += gx_step;
            guard += 1;
        }
        let mut gy = (vis_y0 / gy_step).ceil() * gy_step;
        guard = 0;
        while gy <= vis_y1 + 1e-6 && guard < 200 {
            let py = wy(gy);
            p.line_segment([Pos2::new(rect.left(), py), Pos2::new(rect.right(), py)], Stroke::new(1.0, grid_col));
            if gy.abs() > 1e-6 {
                p.text(Pos2::new(rect.left() + 6.0, py), egui::Align2::LEFT_CENTER, format!("{gy:.1}m"), egui::FontId::proportional(10.0), label_col);
            }
            gy += gy_step;
            guard += 1;
        }

        // X (green) and Y (red) axes
        let origin_x = wx(0.0);
        let origin_y = wy(0.0);
        p.line_segment([Pos2::new(origin_x, rect.top()), Pos2::new(origin_x, rect.bottom())], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xff, 0x4b, 0x4b, 130)));
        p.line_segment([Pos2::new(rect.left(), origin_y), Pos2::new(rect.right(), origin_y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x2e, 0xcc, 0x71, 130)));

        // Dimension ruler (red dashed projection lines + yellow baseline + strip widths)
        if self.show_ruler && self.show_profiles {
            let mut xs: Vec<f64> = Vec::new();
            for prof in &self.doc.profiles {
                for pt in &prof.points {
                    xs.push(pt.x);
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            let mut uniq: Vec<f64> = Vec::new();
            for x in xs {
                if uniq.last().is_none_or(|&prev| (x - prev).abs() > 0.015) {
                    uniq.push(x);
                }
            }
            if uniq.len() >= 2 {
                let base_y = rect.bottom() - 18.0;
                let ruler_col = Color32::from_rgb(0xf5, 0xd0, 0x42);
                let dash_col = Color32::from_rgba_unmultiplied(0xff, 0x62, 0x62, 145);
                let x_left_px = wx(uniq[0]);
                let x_right_px = wx(*uniq.last().unwrap());
                p.line_segment([Pos2::new(x_left_px, base_y), Pos2::new(x_right_px, base_y)], Stroke::new(1.5, ruler_col));
                for &x in &uniq {
                    // Find lowest profile point at this x to project from
                    let mut top_y = origin_y;
                    for prof in &self.doc.profiles {
                        for pt in &prof.points {
                            if (pt.x - x).abs() <= 0.02 {
                                top_y = wy(pt.y);
                            }
                        }
                    }
                    let px = wx(x);
                    draw_dashed_vline(&p, px, top_y.min(base_y), base_y, dash_col);
                    p.line_segment([Pos2::new(px, base_y - 4.0), Pos2::new(px, base_y + 4.0)], Stroke::new(1.5, ruler_col));
                }
                for seg in uniq.windows(2) {
                    let span = seg[1] - seg[0];
                    let a_px = wx(seg[0]);
                    let b_px = wx(seg[1]);
                    if (b_px - a_px) >= 30.0 {
                        let mid_px = 0.5 * (a_px + b_px);
                        p.text(
                            Pos2::new(mid_px, base_y + 9.0),
                            egui::Align2::CENTER_CENTER,
                            format!("{span:.2} m"),
                            egui::FontId::proportional(10.0),
                            ruler_col,
                        );
                    }
                }
                let total = uniq.last().unwrap() - uniq[0];
                p.text(
                    Pos2::new(rect.right() - 8.0, rect.top() + 10.0),
                    egui::Align2::RIGHT_CENTER,
                    format!("{}: {total:.2} m", tr("Width", "Ширина")),
                    egui::FontId::proportional(11.0),
                    ruler_col,
                );
            }
        }

        // Height profiles (with draggable endpoints)
        if self.show_heights {
            for (hpi, hp) in self.doc.height_profiles.iter().enumerate() {
                let sel = self.selected == Some(Selected::HeightProfile(hpi));
                let col = if sel { Color32::YELLOW } else { Color32::from_rgb(0x99, 0x99, 0x99) };
                let width = if sel { 3.0 } else { 1.3 };
                let a = Pos2::new(wx(hp.x_start), wy(hp.h_start));
                let b = Pos2::new(wx(hp.x_end), wy(hp.h_end));
                p.line_segment([a, b], Stroke::new(width, col));
                let hr = if sel { 4.5 } else { 3.0 };
                p.rect_filled(Rect::from_center_size(a, Vec2::splat(hr * 2.0)), 1.0, col);
                p.rect_filled(Rect::from_center_size(b, Vec2::splat(hr * 2.0)), 1.0, col);
            }
        }

        // Graphical profiles (with draggable vertex squares)
        if self.show_profiles {
            let tex_count = self.doc.textures.len();
            for (pi, prof) in self.doc.profiles.iter().enumerate() {
                if prof.points.len() < 2 {
                    continue;
                }
                let tid = if tex_count > 0 { prof.texture_id.min(tex_count - 1) } else { 0 };
                let col = PROFILE_COLORS[tid % PROFILE_COLORS.len()];
                let sel = self.selected == Some(Selected::Profile(pi));
                let lw = if sel { 4.0 } else { 2.0 };
                let pts: Vec<Pos2> = prof.points.iter().map(|pt| Pos2::new(wx(pt.x), wy(pt.y))).collect();
                for seg in pts.windows(2) {
                    p.line_segment([seg[0], seg[1]], Stroke::new(lw, col));
                }
                let r = if sel { 5.5 } else { 4.0 };
                for (pti, &pt) in pts.iter().enumerate() {
                    let active_drag = matches!(self.drag_2d, Some(Drag2D::ProfilePt { pi: dpi, pti: dpti }) if dpi == pi && dpti == pti);
                    let fill = if active_drag { Color32::YELLOW } else if sel { Color32::WHITE } else { col };
                    p.circle_filled(pt, r, fill);
                    p.circle_stroke(pt, r, Stroke::new(1.2, col));
                }
                let mid = pts[pts.len() / 2];
                p.text(mid - Vec2::new(0.0, 12.0), egui::Align2::CENTER_CENTER, format!("P{pi}·T{tid}"), egui::FontId::proportional(10.0), col);
            }
        }

        // Paths (drawn at true (x, z) with width bar + direction arrows + draggable center handle)
        if self.show_paths {
            for (pi, path) in self.doc.paths.iter().enumerate() {
                let sel = self.selected == Some(Selected::Path(pi));
                let col = path_color(path.kind, sel);
                let bx = wx(path.x);
                let by = wy(path.z);
                let xl = wx(path.x - path.width * 0.5);
                let xr = wx(path.x + path.width * 0.5);
                let bar = Rect::from_min_max(Pos2::new(xl, by - 4.0), Pos2::new(xr, by + 4.0));
                p.rect_filled(bar, 2.0, col.gamma_multiply(if sel { 0.45 } else { 0.25 }));
                p.rect_stroke(bar, 2.0, Stroke::new(if sel { 2.0 } else { 1.2 }, col), StrokeKind::Inside);
                let arrow_h = 13.0;
                if path.dir == 0 || path.dir == 2 {
                    p.add(egui::Shape::convex_polygon(
                        vec![Pos2::new(bx, by - arrow_h), Pos2::new(bx - 4.5, by - 4.0), Pos2::new(bx + 4.5, by - 4.0)],
                        col,
                        Stroke::NONE,
                    ));
                }
                if path.dir == 1 || path.dir == 2 {
                    p.add(egui::Shape::convex_polygon(
                        vec![Pos2::new(bx, by + arrow_h), Pos2::new(bx - 4.5, by + 4.0), Pos2::new(bx + 4.5, by + 4.0)],
                        Color32::from_rgb(0xff, 0x55, 0x55),
                        Stroke::NONE,
                    ));
                }
                p.circle_filled(Pos2::new(bx, by), if sel { 4.5 } else { 3.2 }, col);
            }
        }

        // Draggable Yellow Root Origin Node (0, 0)
        let origin_pos = Pos2::new(origin_x, origin_y);
        let origin_col = Color32::from_rgb(0xff, 0xd4, 0x3b);
        p.circle_filled(origin_pos, 5.5, origin_col);
        p.circle_stroke(origin_pos, 8.5, Stroke::new(1.4, origin_col.gamma_multiply(0.8)));
        p.text(origin_pos + Vec2::new(9.0, 9.0), egui::Align2::LEFT_CENTER, "0,0", egui::FontId::proportional(10.0), origin_col);

        // Origin drag preview ghost
        if let Some(Drag2D::Origin { target_x, target_y }) = self.drag_2d {
            let np = Pos2::new(wx(target_x), wy(target_y));
            p.line_segment([origin_pos, np], Stroke::new(1.5, origin_col));
            p.circle_stroke(np, 7.0, Stroke::new(2.0, origin_col));
            p.text(np + Vec2::new(10.0, -10.0), egui::Align2::LEFT_CENTER, format!("Origin -> ({target_x:.2}, {target_y:.2})"), egui::FontId::proportional(11.0), origin_col);
        }

        // Snap indicator ring
        if let Some(sp) = self.drag_snap_pos {
            p.circle_stroke(sp, 9.0, Stroke::new(1.6, Color32::from_rgb(0x4c, 0xd1, 0x72)));
        }

        // Left-button drag start: hit-test handles (Origin -> Profile vertex -> Height endpoint -> Path)
        let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(pos) = resp.interact_pointer_pos() {
                let mut target: Option<Drag2D> = None;
                let mut best_d = 12.0_f32;
                if self.show_profiles {
                    for (pi, prof) in self.doc.profiles.iter().enumerate() {
                        for (pti, pt) in prof.points.iter().enumerate() {
                            let d = pos.distance(Pos2::new(wx(pt.x), wy(pt.y)));
                            if d < best_d {
                                best_d = d;
                                target = Some(Drag2D::ProfilePt { pi, pti });
                            }
                        }
                    }
                }
                if target.is_none() && self.show_heights {
                    for (hpi, hp) in self.doc.height_profiles.iter().enumerate() {
                        let d0 = pos.distance(Pos2::new(wx(hp.x_start), wy(hp.h_start)));
                        if d0 < best_d {
                            best_d = d0;
                            target = Some(Drag2D::HeightPt { hpi, is_end: false });
                        }
                        let d1 = pos.distance(Pos2::new(wx(hp.x_end), wy(hp.h_end)));
                        if d1 < best_d {
                            best_d = d1;
                            target = Some(Drag2D::HeightPt { hpi, is_end: true });
                        }
                    }
                }
                if target.is_none() && self.show_paths {
                    for (pi, path) in self.doc.paths.iter().enumerate() {
                        let d = pos.distance(Pos2::new(wx(path.x), wy(path.z)));
                        if d < best_d {
                            best_d = d;
                            target = Some(Drag2D::Path { pi });
                        }
                    }
                }
                if target.is_none() && pos.distance(origin_pos) < 12.0 {
                    target = Some(Drag2D::Origin { target_x: 0.0, target_y: 0.0 });
                }
                if let Some(t) = target {
                    self.drag_2d = Some(t);
                    self.drag_bounds = Some(bounds);
                    match t {
                        Drag2D::ProfilePt { pi, .. } => {
                            self.selected = Some(Selected::Profile(pi));
                            self.tab = EditorTab::Profiles;
                        }
                        Drag2D::HeightPt { hpi, .. } => {
                            self.selected = Some(Selected::HeightProfile(hpi));
                            self.tab = EditorTab::Height;
                        }
                        Drag2D::Path { pi } => {
                            self.selected = Some(Selected::Path(pi));
                            self.tab = EditorTab::Paths;
                        }
                        Drag2D::Origin { .. } => {}
                    }
                }
            }
        }

        // Active 2D handle drag
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some(drag), Some(pos)) = (self.drag_2d, resp.interact_pointer_pos()) {
                let mut nx = inv_x(pos.x);
                let mut ny = inv_y(pos.y);
                self.drag_snap_pos = None;
                if self.snap_2d && !ctrl {
                    // Vertex snap to other profile/height points within 10 px
                    let mut snapped = None;
                    let mut snap_d = 10.0_f32;
                    for (pi, prof) in self.doc.profiles.iter().enumerate() {
                        for (pti, pt) in prof.points.iter().enumerate() {
                            if matches!(drag, Drag2D::ProfilePt { pi: dpi, pti: dpti } if dpi == pi && dpti == pti) {
                                continue;
                            }
                            let sp = Pos2::new(wx(pt.x), wy(pt.y));
                            let d = pos.distance(sp);
                            if d < snap_d {
                                snap_d = d;
                                snapped = Some((pt.x, pt.y, sp));
                            }
                        }
                    }
                    if let Some((sx, sy, sp)) = snapped {
                        nx = sx;
                        ny = sy;
                        self.drag_snap_pos = Some(sp);
                    } else {
                        nx = (nx * 20.0).round() / 20.0;
                        ny = (ny * 20.0).round() / 20.0;
                    }
                }
                match drag {
                    Drag2D::ProfilePt { pi, pti } => {
                        if let Some(pt) = self.doc.profiles.get_mut(pi).and_then(|pr| pr.points.get_mut(pti)) {
                            pt.x = nx;
                            pt.y = ny;
                            self.dirty = true;
                            p.text(pos + Vec2::new(10.0, -10.0), egui::Align2::LEFT_CENTER, format!("({nx:.2}, {ny:.2})"), egui::FontId::proportional(11.0), Color32::WHITE);
                        }
                    }
                    Drag2D::HeightPt { hpi, is_end } => {
                        if let Some(hp) = self.doc.height_profiles.get_mut(hpi) {
                            if is_end {
                                hp.x_end = nx;
                                hp.h_end = ny;
                            } else {
                                hp.x_start = nx;
                                hp.h_start = ny;
                            }
                            self.dirty = true;
                            p.text(pos + Vec2::new(10.0, -10.0), egui::Align2::LEFT_CENTER, format!("({nx:.2}, {ny:.2})"), egui::FontId::proportional(11.0), Color32::YELLOW);
                        }
                    }
                    Drag2D::Path { pi } => {
                        if let Some(path) = self.doc.paths.get_mut(pi) {
                            path.x = nx;
                            path.z = ny;
                            self.dirty = true;
                            p.text(pos + Vec2::new(10.0, -10.0), egui::Align2::LEFT_CENTER, format!("({nx:.2}, {ny:.2})"), egui::FontId::proportional(11.0), path_color(path.kind, true));
                        }
                    }
                    Drag2D::Origin { .. } => {
                        self.drag_2d = Some(Drag2D::Origin { target_x: nx, target_y: ny });
                    }
                }
            }
        }

        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            if let Some(drag) = self.drag_2d.take() {
                if let Drag2D::Origin { target_x, target_y } = drag {
                    if target_x.abs() > 1e-4 || target_y.abs() > 1e-4 {
                        self.doc.move_origin(target_x, target_y);
                    }
                }
                self.commit_change();
            }
            self.drag_bounds = None;
            self.drag_snap_pos = None;
        }

        // Click hit-testing: profile -> height profile -> path
        if resp.clicked() {
            if let Some(click) = resp.interact_pointer_pos() {
                let mut hit: Option<Selected> = None;
                if self.show_profiles {
                    'profs: for (pi, prof) in self.doc.profiles.iter().enumerate() {
                        for seg in prof.points.windows(2) {
                            let a = Pos2::new(wx(seg[0].x), wy(seg[0].y));
                            let b = Pos2::new(wx(seg[1].x), wy(seg[1].y));
                            if dist_to_segment(click, a, b) < 12.0 {
                                hit = Some(Selected::Profile(pi));
                                break 'profs;
                            }
                        }
                        for pt in &prof.points {
                            if click.distance(Pos2::new(wx(pt.x), wy(pt.y))) < 14.0 {
                                hit = Some(Selected::Profile(pi));
                                break 'profs;
                            }
                        }
                    }
                }
                if hit.is_none() && self.show_heights {
                    for (hpi, hp) in self.doc.height_profiles.iter().enumerate() {
                        let a = Pos2::new(wx(hp.x_start), wy(hp.h_start));
                        let b = Pos2::new(wx(hp.x_end), wy(hp.h_end));
                        if dist_to_segment(click, a, b) < 10.0 {
                            hit = Some(Selected::HeightProfile(hpi));
                            break;
                        }
                    }
                }
                if hit.is_none() && self.show_paths {
                    for (pi, path) in self.doc.paths.iter().enumerate() {
                        let xl = wx(path.x - path.width * 0.5);
                        let xr = wx(path.x + path.width * 0.5);
                        let by = wy(path.z);
                        if click.x >= xl - 6.0 && click.x <= xr + 6.0 && (click.y - by).abs() < 16.0 {
                            hit = Some(Selected::Path(pi));
                            break;
                        }
                    }
                }
                self.selected = hit;
                if let Some(sel) = hit {
                    self.scroll_to_selected = true;
                    self.tab = match sel {
                        Selected::Profile(_) => EditorTab::Profiles,
                        Selected::HeightProfile(_) => EditorTab::Height,
                        Selected::Path(_) => EditorTab::Paths,
                    };
                }
            }
        }
    }

    fn draw_3d(&mut self, ui: &mut egui::Ui, size: Vec2, roots: Option<&Roots>) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect(rect, 4.0, Color32::from_rgb(0x0d, 0x11, 0x17), Stroke::new(1.0, pal().border), StrokeKind::Inside);

        if resp.dragged() {
            let d = resp.drag_delta();
            self.orbit_theta -= d.x * 0.01;
            self.orbit_phi = (self.orbit_phi - d.y * 0.01).clamp(0.12, std::f32::consts::PI - 0.12);
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                self.orbit_dist = (self.orbit_dist - scroll * 0.04).clamp(2.5, 120.0);
            }
        }

        // Camera frame (Y up, X right, Z along spline)
        let cam_pos = Vec3::new(
            self.orbit_dist * self.orbit_phi.sin() * self.orbit_theta.sin(),
            self.orbit_dist * self.orbit_phi.cos(),
            self.orbit_dist * self.orbit_phi.sin() * self.orbit_theta.cos(),
        );
        let fwd = (-cam_pos).normalize_or_zero();
        let right = fwd.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(fwd);
        let focal = rect.height() * 0.9;
        let center = rect.center();

        let project = |w: Vec3| -> Option<(Pos2, f32)> {
            let rel = w - cam_pos;
            let z = rel.dot(fwd);
            if z < 0.15 {
                return None;
            }
            let x = rel.dot(right) * focal / z;
            let y = -rel.dot(up) * focal / z;
            Some((Pos2::new(center.x + x, center.y + y), z))
        };

        // Ground grid (-15..=15 in X and Z)
        let grid_col = Color32::from_rgb(0x1f, 0x26, 0x33);
        for k in -15..=15 {
            let fk = k as f32;
            let col = if k == 0 { Color32::from_rgb(0x38, 0x44, 0x57) } else { grid_col };
            if let (Some((a, _)), Some((b, _))) = (project(Vec3::new(fk, 0.0, -15.0)), project(Vec3::new(fk, 0.0, 15.0))) {
                p.line_segment([a, b], Stroke::new(1.0, col));
            }
            if let (Some((a, _)), Some((b, _))) = (project(Vec3::new(-15.0, 0.0, fk)), project(Vec3::new(15.0, 0.0, fk))) {
                p.line_segment([a, b], Stroke::new(1.0, col));
            }
        }

        if self.doc.profiles.is_empty() && self.doc.paths.is_empty() {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, tr("No profiles to preview in 3D", "Нет профилей для 3D просмотра"), egui::FontId::proportional(13.0), pal().text_dim);
            return;
        }

        // Resolve texture IDs up front (respecting Season selector)
        let ctx = ui.ctx().clone();
        let season = self.season;
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture_for(&t.filename, roots, season)).collect();
        let tex_ids: Vec<Option<egui::TextureId>> = resolved.into_iter().map(|opt| opt.and_then(|path| self.pics.get(&ctx, &path))).collect();

        let spline_len = self.preview.length.max(2.0);
        let segs: usize = if self.preview.radius.abs() >= 1.0 || (self.preview.grade_start - self.preview.grade_end).abs() > 0.1 || (self.preview.cant_start - self.preview.cant_end).abs() > 0.1 {
            24
        } else {
            14
        };
        let frames: Vec<_> = (0..=segs).map(|k| self.preview.frame_at((k as f32 / segs as f32) * spline_len)).collect();

        struct DrawQuad {
            depth: f32,
            tex: Option<egui::TextureId>,
            corners: [Pos2; 4],
            uvs: [Pos2; 4],
            color: Color32,
            profile_idx: Option<usize>,
            selected: bool,
        }
        let mut quads: Vec<DrawQuad> = Vec::new();
        let light_dir = Vec3::new(0.4, 0.85, 0.35).normalize();

        for (pi, prof) in self.doc.profiles.iter().enumerate() {
            if prof.points.len() < 2 {
                continue;
            }
            let sel = self.selected == Some(Selected::Profile(pi));
            let tid = if !self.doc.textures.is_empty() { prof.texture_id.min(self.doc.textures.len() - 1) } else { 0 };
            let tex = tex_ids.get(tid).copied().flatten();
            let base_col = PROFILE_COLORS[pi % PROFILE_COLORS.len()];
            let sli_tex = self.doc.textures.get(tid);
            let pw = sli_tex.and_then(|t| t.patchwork.as_ref());
            let scale_by_len = sli_tex.is_some_and(|t| t.scale_by_length);
            let mut letters: Vec<char> = Vec::new();
            if let Some(pw) = pw {
                for ch in pw.pattern.chars() {
                    if !letters.contains(&ch) {
                        letters.push(ch);
                    }
                }
            }
            let stretch = prof.points.first().map(|pt| pt.v as f32).unwrap_or(0.1);

            let v_at = |z_m: f32| -> f32 {
                if scale_by_len {
                    (z_m / spline_len) * stretch.max(1e-3)
                } else if let (Some(pw), false) = (pw, letters.is_empty()) {
                    let seg_len = (pw.length as f32).max(0.1);
                    let pat: Vec<char> = pw.pattern.chars().collect();
                    let seg_idx = (z_m / seg_len).floor().max(0.0) as usize;
                    let ch = pat[seg_idx % pat.len()];
                    let row = letters.iter().position(|&c| c == ch).unwrap_or(0) as f32;
                    let rows = letters.len() as f32;
                    let pos_in = (z_m % seg_len) / seg_len;
                    (row + pos_in) / rows
                } else {
                    z_m * stretch
                }
            };

            for zi in 0..segs {
                let z0_m = (zi as f32 / segs as f32) * spline_len;
                let z1_m = ((zi + 1) as f32 / segs as f32) * spline_len;
                let v0 = v_at(z0_m);
                let v1 = v_at(z1_m);
                let f0 = frames[zi];
                let f1 = frames[zi + 1];

                for pair in prof.points.windows(2) {
                    let a3 = f0.map(pair[0].x as f32, pair[0].y as f32);
                    let b3 = f0.map(pair[1].x as f32, pair[1].y as f32);
                    let c3 = f1.map(pair[1].x as f32, pair[1].y as f32);
                    let d3 = f1.map(pair[0].x as f32, pair[0].y as f32);
                    let (Some((pa, za)), Some((pb, zb)), Some((pc, zc)), Some((pd, zd))) = (project(a3), project(b3), project(c3), project(d3)) else {
                        continue;
                    };
                    let n = (b3 - a3).cross(d3 - a3).normalize_or_zero();
                    let shade = (0.55 + 0.45 * n.dot(light_dir).abs()).clamp(0.45, 1.0);
                    let mut tint = if tex.is_some() {
                        let s = (255.0 * shade) as u8;
                        Color32::from_rgb(s, s, s)
                    } else {
                        Color32::from_rgb(
                            (base_col.r() as f32 * shade) as u8,
                            (base_col.g() as f32 * shade) as u8,
                            (base_col.b() as f32 * shade) as u8,
                        )
                    };
                    if sel {
                        // Subtle warm highlight tint on selected face
                        tint = Color32::from_rgb(
                            tint.r().saturating_add(45),
                            (tint.g() as f32 * 0.85) as u8,
                            (tint.b() as f32 * 0.72) as u8,
                        );
                    }
                    let u0 = pair[0].u as f32;
                    let u1 = pair[1].u as f32;
                    quads.push(DrawQuad {
                        depth: (za + zb + zc + zd) * 0.25,
                        tex,
                        corners: [pa, pb, pc, pd],
                        uvs: [Pos2::new(u0, v0), Pos2::new(u1, v0), Pos2::new(u1, v1), Pos2::new(u0, v1)],
                        color: tint,
                        profile_idx: Some(pi),
                        selected: sel,
                    });
                }
            }
        }

        // Painter's sort back-to-front
        quads.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        for q in &quads {
            if let Some(tid) = q.tex {
                let mut mesh = egui::epaint::Mesh::with_texture(tid);
                for (pos, uv) in q.corners.into_iter().zip(q.uvs) {
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: q.color });
                }
                mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                p.add(egui::Shape::mesh(mesh));
            } else {
                quad(&p, None, q.corners, q.uvs, q.color);
            }
            if self.show_sides || q.selected {
                let edge_col = if q.selected {
                    Color32::from_rgba_unmultiplied(0xff, 0x99, 0x33, 210)
                } else {
                    Color32::from_rgba_unmultiplied(0xe6, 0xed, 0xf3, 80)
                };
                let w = if q.selected { 1.4 } else { 0.8 };
                p.line_segment([q.corners[0], q.corners[1]], Stroke::new(w, edge_col));
                p.line_segment([q.corners[1], q.corners[2]], Stroke::new(w, edge_col));
                p.line_segment([q.corners[2], q.corners[3]], Stroke::new(w, edge_col));
                p.line_segment([q.corners[3], q.corners[0]], Stroke::new(w, edge_col));
            }
        }

        // 3D Color-coded Path Ribbons + Direction Chevrons (drawn cleanly above roadway surface)
        if self.show_paths {
            for (pi, path) in self.doc.paths.iter().enumerate() {
                let sel = self.selected == Some(Selected::Path(pi));
                let col = path_color(path.kind, sel);
                let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), if sel { 125 } else { 75 });
                let xl = (path.x - path.width * 0.5) as f32;
                let xr = (path.x + path.width * 0.5) as f32;
                let y = path.z as f32 + 0.04;
                for zi in 0..segs {
                    let f0 = frames[zi];
                    let f1 = frames[zi + 1];
                    let (Some((pa, _)), Some((pb, _)), Some((pc, _)), Some((pd, _))) = (
                        project(f0.map(xl, y)),
                        project(f0.map(xr, y)),
                        project(f1.map(xr, y)),
                        project(f1.map(xl, y)),
                    ) else {
                        continue;
                    };
                    p.add(egui::Shape::convex_polygon(vec![pa, pb, pc, pd], fill, Stroke::NONE));
                    p.line_segment([pa, pd], Stroke::new(1.0, col));
                    p.line_segment([pb, pc], Stroke::new(1.0, col));
                }
                // Direction chevrons every ~4 m along the path centerline
                let chevron_w = (path.width as f32 * 0.28).clamp(0.25, 0.85);
                let chevron_l = 0.8_f32;
                let step = (spline_len / 5.0).max(2.5);
                let mut s = step * 0.5;
                while s < spline_len - 0.5 {
                    let f = self.preview.frame_at(s);
                    let xc = path.x as f32;
                    let draw_chev = |dir_sign: f32, c: Color32| {
                        let tip = f.map(xc, y + 0.02) + f.forward * (chevron_l * 0.5 * dir_sign);
                        let left_pt = f.map(xc - chevron_w, y + 0.02) - f.forward * (chevron_l * 0.5 * dir_sign);
                        let right_pt = f.map(xc + chevron_w, y + 0.02) - f.forward * (chevron_l * 0.5 * dir_sign);
                        if let (Some((pt, _)), Some((pl, _)), Some((pr, _))) = (project(tip), project(left_pt), project(right_pt)) {
                            p.line_segment([pl, pt], Stroke::new(2.0, c));
                            p.line_segment([pr, pt], Stroke::new(2.0, c));
                        }
                    };
                    if path.dir == 0 || path.dir == 2 {
                        draw_chev(1.0, col);
                    }
                    if path.dir == 1 || path.dir == 2 {
                        draw_chev(-1.0, if path.dir == 2 { col } else { Color32::from_rgb(0xff, 0x66, 0x66) });
                    }
                    s += step;
                }
            }
        }

        // Yellow Root Origin spheres at front & back of the preview spline
        let origin_col = Color32::from_rgb(0xff, 0xd4, 0x3b);
        for f in [frames[0], frames[segs]] {
            if let Some((op, _)) = project(f.map(0.0, 0.0)) {
                p.circle_filled(op, 5.0, origin_col);
                p.circle_stroke(op, 7.0, Stroke::new(1.2, Color32::BLACK));
            }
        }

        // 3D front dimension ruler
        if self.show_ruler {
            let mut xs: Vec<f64> = Vec::new();
            for prof in &self.doc.profiles {
                for pt in &prof.points {
                    xs.push(pt.x);
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            let mut uniq: Vec<f64> = Vec::new();
            for x in xs {
                if uniq.last().is_none_or(|&prev| (x - prev).abs() > 0.015) {
                    uniq.push(x);
                }
            }
            let f_front = frames[0];
            if uniq.len() >= 2 {
                let y_r = -0.35_f32;
                let r_col = Color32::from_rgb(0xf5, 0xd0, 0x42);
                if let (Some((a, _)), Some((b, _))) = (project(f_front.map(uniq[0] as f32, y_r)), project(f_front.map(*uniq.last().unwrap() as f32, y_r))) {
                    p.line_segment([a, b], Stroke::new(1.5, r_col));
                }
                for seg in uniq.windows(2) {
                    let mid = 0.5 * (seg[0] + seg[1]) as f32;
                    let span = seg[1] - seg[0];
                    if let (Some((a, _)), Some((b, _)), Some((m, _))) = (
                        project(f_front.map(seg[0] as f32, y_r)),
                        project(f_front.map(seg[1] as f32, y_r)),
                        project(f_front.map(mid, y_r - 0.18)),
                    ) {
                        if a.distance(b) >= 28.0 {
                            p.text(m, egui::Align2::CENTER_CENTER, format!("{span:.2}m"), egui::FontId::proportional(10.0), r_col);
                        }
                    }
                }
            }
        }

        // 3D click-to-pick profile face (front-to-back hit test)
        if resp.clicked() {
            if let Some(click) = resp.interact_pointer_pos() {
                if let Some(hit_pi) = quads.iter().rev().find_map(|q| {
                    q.profile_idx.filter(|_| point_in_quad(click, q.corners))
                }) {
                    self.selected = Some(Selected::Profile(hit_pi));
                    self.tab = EditorTab::Profiles;
                    self.scroll_to_selected = true;
                }
            }
        }
    }

    /// Always-visible bottom texture palette strip with thumbnails, quick Assign, Add, and Delete.
    fn show_texture_palette(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        let ctx = ui.ctx().clone();
        let season = self.season;
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture_for(&t.filename, roots, season)).collect();
        let tex_count = self.doc.textures.len();
        if tex_count > 0 && self.active_tex >= tex_count {
            self.active_tex = tex_count - 1;
        }
        let selected_profile = match self.selected {
            Some(Selected::Profile(pi)) if pi < self.doc.profiles.len() => Some(pi),
            _ => None,
        };
        let mut assign_tex: Option<usize> = None;
        let mut changed = false;

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("Textures", "Текстуры")).small().strong());
                ui.horizontal(|ui| {
                    if ui.small_button(icons::labelled(Icon::Add, "")).on_hover_text(tr("Add texture", "Добавить текстуру")).clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter(tr("Pictures", "Картинки"), &["png", "bmp", "dds", "tga", "jpg", "jpeg"]).pick_file() {
                            if let Some(name) = f.file_name().map(|s| s.to_string_lossy().to_string()) {
                                self.custom_textures.insert(name.to_ascii_lowercase(), f);
                                self.doc.textures.push(SliTexture { filename: name, ..SliTexture::default() });
                                self.active_tex = self.doc.textures.len() - 1;
                                changed = true;
                            }
                        } else {
                            self.doc.textures.push(SliTexture::default());
                            self.active_tex = self.doc.textures.len() - 1;
                            changed = true;
                        }
                    }
                    if ui.add_enabled(tex_count > 0, egui::Button::new(icons::labelled(Icon::Delete, "")).small()).on_hover_text(tr("Delete", "Удалить")).clicked() {
                        self.doc.remove_texture(self.active_tex);
                        changed = true;
                    }
                });
                if ui.add_enabled(selected_profile.is_some() && tex_count > 0, egui::Button::new(tr("Assign", "Назначить")).small()).on_hover_text(tr("Assign the selected palette texture to the selected profile (or double-click a thumbnail)", "Назначить выбранную текстуру палитры выбранному профилю (или двойной клик по миниатюре)")).clicked() {
                    assign_tex = Some(self.active_tex);
                }
            });

            ui.separator();

            egui::ScrollArea::horizontal().id_salt("sli_tex_palette").max_height(68.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..tex_count {
                        let active = self.active_tex == i;
                        let used_by_sel = selected_profile.is_some_and(|pi| self.doc.profiles[pi].texture_id == i);
                        let stroke_col = if active {
                            Color32::from_rgb(0x58, 0xa6, 0xff)
                        } else if used_by_sel {
                            Color32::from_rgb(0xff, 0x99, 0x33)
                        } else {
                            pal().border
                        };
                        let name = &self.doc.textures[i].filename;
                        let short: String = if name.chars().count() > 14 {
                            format!("{}…", name.chars().take(13).collect::<String>())
                        } else {
                            name.clone()
                        };
                        let (card_rect, card_resp) = ui.allocate_exact_size(Vec2::new(86.0, 58.0), Sense::click());
                        let cp = ui.painter_at(card_rect);
                        cp.rect(card_rect, 4.0, pal().field, Stroke::new(if active || used_by_sel { 1.8 } else { 1.0 }, stroke_col), StrokeKind::Inside);
                        let img_rect = Rect::from_min_max(card_rect.min + Vec2::new(4.0, 4.0), Pos2::new(card_rect.right() - 4.0, card_rect.bottom() - 16.0));
                        let tid = resolved[i].as_deref().and_then(|p| self.pics.get(&ctx, p));
                        quad(&cp, tid, [img_rect.left_top(), img_rect.right_top(), img_rect.right_bottom(), img_rect.left_bottom()], [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)], Color32::from_gray(35));
                        cp.text(Pos2::new(card_rect.left() + 5.0, card_rect.bottom() - 8.0), egui::Align2::LEFT_CENTER, format!("{i}. {short}"), egui::FontId::proportional(10.0), if active { Color32::WHITE } else { pal().text_dim });
                        if card_resp.clicked() {
                            self.active_tex = i;
                        }
                        if card_resp.double_clicked() && selected_profile.is_some() {
                            self.active_tex = i;
                            assign_tex = Some(i);
                        }
                        card_resp.on_hover_text(format!("#{i} {name}"));
                    }
                });
            });
        });

        if let (Some(pi), Some(ti)) = (selected_profile, assign_tex) {
            self.doc.profiles[pi].texture_id = ti;
            changed = true;
        }
        if changed {
            self.commit_change();
        }
    }

    fn show_editor_pane(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        ui.horizontal_wrapped(|ui| {
            for (t, label) in [
                (EditorTab::Height, tr("Height", "Высота")),
                (EditorTab::Textures, tr("Textures", "Текстуры")),
                (EditorTab::Profiles, tr("Profiles", "Профили")),
                (EditorTab::Paths, tr("Paths", "Пути")),
                (EditorTab::Shifter, tr("Shifter", "Сдвиг")),
                (EditorTab::Raw, tr("Raw", "Текст")),
            ] {
                if ui.selectable_label(self.tab == t, label).clicked() {
                    self.tab = t;
                }
            }
        });
        ui.separator();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
            EditorTab::Height => self.show_height_tab(ui),
            EditorTab::Textures => self.show_textures_tab(ui, roots),
            EditorTab::Profiles => self.show_profiles_tab(ui, roots),
            EditorTab::Paths => self.show_paths_tab(ui),
            EditorTab::Shifter => self.show_shifter_tab(ui),
            EditorTab::Raw => self.show_raw_tab(ui),
        });
        self.scroll_to_selected = false;
    }

    fn show_height_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut remove = None;
        ui.horizontal(|ui| {
            if ui.button(icons::labelled(Icon::Add, tr("Add height profile", "Добавить профиль высоты"))).clicked() {
                self.doc.height_profiles.push(HeightProfile::default());
                changed = true;
            }
            if ui.add_enabled(!self.doc.profiles.is_empty(), egui::Button::new(icons::labelled(Icon::Build, tr("Auto from profiles", "Авто из профилей")))).on_hover_text(tr("Generate height profiles automatically from the horizontal spans of graphical profiles", "Автоматически создать профили высот по горизонтальным участкам графических профилей")).clicked() {
                let n = self.doc.generate_height_profiles_from_profiles();
                self.status = format!("{} ({n})", tr("Height profiles", "Профили высот"));
                changed = true;
            }
        });
        ui.add_space(4.0);
        for (i, hp) in self.doc.height_profiles.iter_mut().enumerate() {
            let sel = self.selected == Some(Selected::HeightProfile(i));
            let stroke = if sel { Stroke::new(1.5, Color32::YELLOW) } else { Stroke::new(1.0, pal().border) };
            let r = egui::Frame::new().fill(pal().field).stroke(stroke).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(sel, RichText::new(format!("{} #{i}", tr("Height profile", "Профиль высоты"))).strong()).clicked() {
                        self.selected = Some(Selected::HeightProfile(i));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                egui::Grid::new(("hp_grid", i)).num_columns(4).spacing(Vec2::new(6.0, 4.0)).show(ui, |ui| {
                    ui.label("X Start");
                    changed |= ui.add(egui::DragValue::new(&mut hp.x_start).speed(0.05).fixed_decimals(3).suffix(" m")).changed();
                    ui.label("X End");
                    changed |= ui.add(egui::DragValue::new(&mut hp.x_end).speed(0.05).fixed_decimals(3).suffix(" m")).changed();
                    ui.end_row();
                    ui.label("H Start");
                    changed |= ui.add(egui::DragValue::new(&mut hp.h_start).speed(0.01).fixed_decimals(3).suffix(" m")).changed();
                    ui.label("H End");
                    changed |= ui.add(egui::DragValue::new(&mut hp.h_end).speed(0.01).fixed_decimals(3).suffix(" m")).changed();
                    ui.end_row();
                });
            });
            if sel && self.scroll_to_selected {
                r.response.scroll_to_me(Some(egui::Align::Center));
            }
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            self.doc.height_profiles.remove(i);
            self.selected = None;
            changed = true;
        }
        if changed {
            self.commit_change();
        }
    }

    fn show_textures_tab(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        let mut changed = false;
        let mut remove = None;
        let ctx = ui.ctx().clone();
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture_for(&t.filename, roots, self.season)).collect();
        let has_winter: Vec<bool> = self.doc.textures.iter().map(|t| {
            let s = self.resolve_texture_for(&t.filename, roots, Season::Summer);
            let w = self.resolve_texture_for(&t.filename, roots, Season::Winter);
            w.is_some() && w != s
        }).collect();
        let has_snow: Vec<bool> = self.doc.textures.iter().map(|t| {
            let s = self.resolve_texture_for(&t.filename, roots, Season::Summer);
            let w = self.resolve_texture_for(&t.filename, roots, Season::Snow);
            w.is_some() && w != s
        }).collect();

        for (i, tex) in self.doc.textures.iter_mut().enumerate() {
            let active = self.active_tex == i;
            let stroke = if active { Stroke::new(1.5, Color32::from_rgb(0x58, 0xa6, 0xff)) } else { Stroke::new(1.0, pal().border) };
            egui::Frame::new().fill(pal().field).stroke(stroke).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(active, RichText::new(format!("{} #{i}", tr("Texture", "Текстура"))).strong()).clicked() {
                        self.active_tex = i;
                    }
                    if has_winter[i] {
                        ui.label(RichText::new(tr("Winter", "Зима")).small().color(Color32::from_rgb(0x79, 0xc0, 0xff)));
                    }
                    if has_snow[i] {
                        ui.label(RichText::new(tr("Snow", "Снег")).small().color(Color32::from_rgb(0xd2, 0xe8, 0xff)));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    let (trect, _) = ui.allocate_exact_size(Vec2::new(76.0, 48.0), Sense::hover());
                    let tp = ui.painter_at(trect);
                    let tid = resolved[i].as_deref().and_then(|p| self.pics.get(&ctx, p));
                    quad(&tp, tid, [trect.left_top(), trect.right_top(), trect.right_bottom(), trect.left_bottom()], [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)], Color32::from_gray(35));
                    tp.rect_stroke(trect, 2.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);

                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            changed |= ui.add(egui::TextEdit::singleline(&mut tex.filename).desired_width(170.0)).changed();
                            if ui.small_button(icons::labelled(Icon::Open, "…")).on_hover_text(tr("Browse texture file…", "Выбрать файл текстуры…")).clicked() {
                                if let Some(f) = rfd::FileDialog::new().add_filter(tr("Pictures", "Картинки"), &["png", "bmp", "dds", "tga", "jpg", "jpeg"]).pick_file() {
                                    if let Some(name) = f.file_name().map(|s| s.to_string_lossy().to_string()) {
                                        self.custom_textures.insert(name.to_ascii_lowercase(), f);
                                        tex.filename = name;
                                        changed = true;
                                    }
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr("Alpha", "Альфа"));
                            let alpha_label = |v: i32| match v {
                                1 => tr("1 – Full alpha", "1 – Полная альфа"),
                                2 => tr("2 – Partial alpha", "2 – Полупрозрачность"),
                                _ => tr("0 – Opaque", "0 – Непрозрачный"),
                            };
                            egui::ComboBox::from_id_salt(("sli_alpha", i)).width(160.0).selected_text(alpha_label(tex.matl_alpha)).show_ui(ui, |ui| {
                                for v in [0, 1, 2] {
                                    if ui.selectable_value(&mut tex.matl_alpha, v, alpha_label(v)).changed() {
                                        changed = true;
                                    }
                                }
                            });
                        });
                        changed |= ui.checkbox(&mut tex.scale_by_length, tr("Scale texture by length", "Растягивать текстуру по длине")).on_hover_text("[scaleTexByLength]").changed();
                    });
                });

                if let Some(pw) = &mut tex.patchwork {
                    ui.add_space(4.0);
                    let mut remove_pw = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("patchwork_chain").small().strong().color(pal().accent));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icons::small(ui, Icon::Delete, tr("Remove patchwork_chain", "Удалить patchwork_chain")).clicked() {
                                remove_pw = true;
                            }
                        });
                    });
                    egui::Grid::new(("pw_grid", i)).num_columns(2).spacing(Vec2::new(6.0, 4.0)).show(ui, |ui| {
                        ui.label(tr("Length", "Длина"));
                        changed |= ui.add(egui::DragValue::new(&mut pw.length).speed(0.1).range(0.1..=500.0).fixed_decimals(2).suffix(" m")).changed();
                        ui.end_row();
                        ui.label("Pattern");
                        changed |= ui.text_edit_singleline(&mut pw.pattern).changed();
                        ui.end_row();
                        ui.label("Mask 1");
                        changed |= ui.text_edit_singleline(&mut pw.mask1).changed();
                        ui.end_row();
                        ui.label("Mask 2");
                        changed |= ui.text_edit_singleline(&mut pw.mask2).changed();
                        ui.end_row();
                    });
                    if remove_pw {
                        tex.patchwork = None;
                        changed = true;
                    }
                } else if ui.small_button(icons::labelled(Icon::Add, "patchwork_chain")).clicked() {
                    tex.patchwork = Some(PatchworkChain::default());
                    changed = true;
                }
            });
            ui.add_space(4.0);
        }

        if let Some(i) = remove {
            self.doc.remove_texture(i);
            changed = true;
        }
        if ui.button(icons::labelled(Icon::Add, tr("Add texture", "Добавить текстуру"))).clicked() {
            self.doc.textures.push(SliTexture::default());
            changed = true;
        }
        if changed {
            self.commit_change();
        }
    }

    fn show_profiles_tab(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        let mut changed = false;
        let mut remove_prof = None;
        let mut dup_prof = None;
        let mut mirror_prof = None;
        let mut remap_req: Option<(usize, f64, f64)> = None;
        let mut uv_fit: Option<usize> = None;
        let mut uv_mirror: Option<usize> = None;
        let mut uv_nudge: Option<(usize, f64)> = None;
        let mut uv_scale_u: Option<(usize, f64)> = None;
        let mut uv_set_v: Option<(usize, f64, f64)> = None;

        let tex_names: Vec<String> = self.doc.textures.iter().enumerate().map(|(i, t)| format!("#{i} {}", t.filename)).collect();
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture_for(&t.filename, roots, self.season)).collect();
        let ctx = ui.ctx().clone();
        let lock_aspect = self.uv_lock_aspect;

        for pi in 0..self.doc.profiles.len() {
            let sel = self.selected == Some(Selected::Profile(pi));
            let stroke = if sel { Stroke::new(1.5, Color32::from_rgb(0x3b, 0x82, 0xf6)) } else { Stroke::new(1.0, pal().border) };
            let r = egui::Frame::new().fill(pal().field).stroke(stroke).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                let prof = &mut self.doc.profiles[pi];
                let width_m = if prof.points.len() >= 2 {
                    let lo = prof.points.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
                    let hi = prof.points.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
                    hi - lo
                } else {
                    0.0
                };
                ui.horizontal(|ui| {
                    if ui.selectable_label(sel, RichText::new(format!("{} #{pi}  ({width_m:.2} m)", tr("Profile", "Профиль"))).strong()).clicked() {
                        self.selected = Some(Selected::Profile(pi));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove_prof = Some(pi);
                        }
                        if icons::small(ui, Icon::Flip, tr("Mirror copy", "Зеркальная копия")).clicked() {
                            mirror_prof = Some(pi);
                        }
                        if icons::small(ui, Icon::Duplicate, tr("Duplicate", "Дублировать")).clicked() {
                            dup_prof = Some(pi);
                        }
                    });
                });

                ui.horizontal(|ui| {
                    ui.label(tr("Texture", "Текстура"));
                    let cur_label = tex_names.get(prof.texture_id).cloned().unwrap_or_else(|| format!("#{}", prof.texture_id));
                    egui::ComboBox::from_id_salt(("prof_tex", pi)).width(210.0).selected_text(cur_label).show_ui(ui, |ui| {
                        for (ti, name) in tex_names.iter().enumerate() {
                            if ui.selectable_value(&mut prof.texture_id, ti, name).changed() {
                                changed = true;
                            }
                        }
                    });
                });

                ui.add_space(4.0);
                let mut remove_pt = None;
                egui::Grid::new(("prof_pts", pi)).num_columns(5).spacing(Vec2::new(4.0, 3.0)).show(ui, |ui| {
                    ui.label(RichText::new("X").small().color(pal().text_dim));
                    ui.label(RichText::new("H").small().color(pal().text_dim));
                    ui.label(RichText::new("U").small().color(pal().text_dim));
                    ui.label(RichText::new("V").small().color(pal().text_dim));
                    ui.label("");
                    ui.end_row();
                    for (pti, pt) in prof.points.iter_mut().enumerate() {
                        changed |= ui.add(egui::DragValue::new(&mut pt.x).speed(0.01).fixed_decimals(3)).changed();
                        changed |= ui.add(egui::DragValue::new(&mut pt.y).speed(0.01).fixed_decimals(3)).changed();
                        changed |= ui.add(egui::DragValue::new(&mut pt.u).speed(0.005).fixed_decimals(3)).changed();
                        changed |= ui.add(egui::DragValue::new(&mut pt.v).speed(0.005).fixed_decimals(3)).changed();
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove_pt = Some(pti);
                        }
                        ui.end_row();
                    }
                });
                if let Some(pti) = remove_pt {
                    prof.points.remove(pti);
                    changed = true;
                }
                if ui.small_button(icons::labelled(Icon::Add, tr("Add point", "Добавить точку"))).clicked() {
                    let last = prof.points.last().cloned().unwrap_or(ProfilePnt { x: 0.0, y: 0.1, u: 0.0, v: 0.2 });
                    prof.points.push(ProfilePnt { x: last.x + 0.5, y: last.y, u: (last.u + 0.1).min(1.0), v: last.v });
                    changed = true;
                }

                // Fast UV Tools + Interactive Visual UV Range Picker
                if prof.points.len() >= 2 {
                    let u_min = prof.points.iter().map(|p| p.u).fold(f64::INFINITY, f64::min);
                    let u_max = prof.points.iter().map(|p| p.u).fold(f64::NEG_INFINITY, f64::max);
                    let cur_v = prof.points.first().map(|p| p.v).unwrap_or(0.2);

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(tr("Fit UVs", "Подогнать UV")).clicked() {
                            uv_fit = Some(pi);
                        }
                        if ui.small_button(tr("Mirror UVs", "Отразить UV")).clicked() {
                            uv_mirror = Some(pi);
                        }
                        if ui.small_button("←").on_hover_text("-0.05 U").clicked() {
                            uv_nudge = Some((pi, -0.05));
                        }
                        if ui.small_button("→").on_hover_text("+0.05 U").clicked() {
                            uv_nudge = Some((pi, 0.05));
                        }
                        if ui.small_button("U×½").clicked() {
                            uv_scale_u = Some((pi, 0.5));
                        }
                        if ui.small_button("U×2").clicked() {
                            uv_scale_u = Some((pi, 2.0));
                        }
                        ui.label(RichText::new("V").small().color(pal().text_dim));
                        let mut v_val = cur_v;
                        if ui.add(egui::DragValue::new(&mut v_val).speed(0.005).range(0.001..=20.0).fixed_decimals(3)).changed() {
                            uv_set_v = Some((pi, cur_v, v_val));
                        }
                        let lock_icon = if self.uv_lock_aspect { Icon::Lock } else { Icon::Unlock };
                        if ui.selectable_label(self.uv_lock_aspect, lock_icon.text(13.0)).on_hover_text(tr("Lock U/V ratio", "Связать масштаб U/V")).clicked() {
                            self.uv_lock_aspect = !self.uv_lock_aspect;
                        }
                    });

                    ui.label(RichText::new(tr("U range on texture (drag handles)", "Диапазон U на текстуре (перетаскивайте края)")).small().color(pal().text_dim));
                    let (uv_rect, uv_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(120.0), 54.0), Sense::click_and_drag());
                    let up = ui.painter_at(uv_rect);
                    let tid = resolved.get(prof.texture_id).and_then(|o| o.as_deref()).and_then(|p| self.pics.get(&ctx, p));
                    quad(&up, tid, [uv_rect.left_top(), uv_rect.right_top(), uv_rect.right_bottom(), uv_rect.left_bottom()], [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)], Color32::from_gray(35));
                    up.rect_stroke(uv_rect, 2.0, Stroke::new(1.0, pal().border), StrokeKind::Inside);

                    let lx = uv_rect.left() + (u_min.clamp(0.0, 1.0) as f32) * uv_rect.width();
                    let rx = uv_rect.left() + (u_max.clamp(0.0, 1.0) as f32) * uv_rect.width();
                    let band = Rect::from_min_max(Pos2::new(lx, uv_rect.top()), Pos2::new(rx.max(lx + 1.0), uv_rect.bottom()));
                    up.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(0x58, 0xa6, 0xff, 60));
                    let handle_col = Color32::from_rgb(0x58, 0xa6, 0xff);
                    up.line_segment([Pos2::new(lx, uv_rect.top()), Pos2::new(lx, uv_rect.bottom())], Stroke::new(3.0, handle_col));
                    up.line_segment([Pos2::new(rx, uv_rect.top()), Pos2::new(rx, uv_rect.bottom())], Stroke::new(3.0, handle_col));

                    if uv_resp.drag_started() {
                        if let Some(pos) = uv_resp.interact_pointer_pos() {
                            let side = if (pos.x - lx).abs() <= (pos.x - rx).abs() { UvSide::Left } else { UvSide::Right };
                            self.uv_drag = Some((pi, side));
                        }
                    }
                    if uv_resp.dragged() {
                        if let (Some((dpi, side)), Some(pos)) = (self.uv_drag, uv_resp.interact_pointer_pos()) {
                            if dpi == pi {
                                let u = ((pos.x - uv_rect.left()) / uv_rect.width()).clamp(0.0, 1.0) as f64;
                                match side {
                                    UvSide::Left if u < u_max - 0.002 => remap_req = Some((pi, u, u_max)),
                                    UvSide::Right if u > u_min + 0.002 => remap_req = Some((pi, u_min, u)),
                                    _ => {}
                                }
                            }
                        }
                    }
                    if uv_resp.drag_stopped() {
                        if self.uv_drag.map(|(dpi, _)| dpi) == Some(pi) {
                            self.uv_drag = None;
                            changed = true;
                        }
                    }

                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Start U: {u_min:.3}")).small().color(handle_col));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("End U: {u_max:.3}")).small().color(handle_col));
                        });
                    });
                }
            });
            if sel && self.scroll_to_selected {
                r.response.scroll_to_me(Some(egui::Align::Center));
            }
            ui.add_space(4.0);
        }

        if let Some((pi, u_min, u_max)) = remap_req {
            self.doc.remap_profile_u(pi, u_min, u_max);
            self.raw_text = self.doc.to_sli(false);
            self.dirty = true;
        }
        if let Some(pi) = uv_fit {
            self.doc.fit_profile_u(pi);
            changed = true;
        }
        if let Some(pi) = uv_mirror {
            self.doc.mirror_profile_u(pi);
            changed = true;
        }
        if let Some((pi, du)) = uv_nudge {
            self.doc.nudge_profile_u(pi, du);
            changed = true;
        }
        if let Some((pi, f)) = uv_scale_u {
            self.doc.scale_profile_u(pi, f);
            if lock_aspect {
                let v = self.doc.profiles[pi].points.first().map(|p| p.v).unwrap_or(0.2);
                self.doc.set_profile_v(pi, (v * f).clamp(0.001, 20.0));
            }
            changed = true;
        }
        if let Some((pi, old_v, new_v)) = uv_set_v {
            self.doc.set_profile_v(pi, new_v);
            if lock_aspect && old_v.abs() > 1e-6 {
                self.doc.scale_profile_u(pi, new_v / old_v);
            }
            changed = true;
        }
        if let Some(pi) = dup_prof {
            if let Some(copy) = self.doc.profiles.get(pi).cloned() {
                self.doc.profiles.push(copy);
                self.selected = Some(Selected::Profile(self.doc.profiles.len() - 1));
                changed = true;
            }
        }
        if let Some(pi) = mirror_prof {
            if let Some(idx) = self.doc.mirror_copy_profile(pi, self.keep_face_dir) {
                self.selected = Some(Selected::Profile(idx));
                changed = true;
            }
        }
        if let Some(pi) = remove_prof {
            self.doc.profiles.remove(pi);
            self.selected = None;
            changed = true;
        }
        if ui.button(icons::labelled(Icon::Add, tr("Add profile", "Добавить профиль"))).clicked() {
            let mut p = SliProfile::default();
            if self.active_tex < self.doc.textures.len() {
                p.texture_id = self.active_tex;
            }
            self.doc.profiles.push(p);
            self.selected = Some(Selected::Profile(self.doc.profiles.len() - 1));
            changed = true;
        }
        if changed {
            self.commit_change();
        }
    }

    fn show_paths_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut remove = None;
        let kind_label = |k: i32| match k {
            1 => tr("1 – Pedestrian", "1 – Пешеходный"),
            2 => tr("2 – Rail", "2 – Рельсовый"),
            3 => tr("3 – Aircraft", "3 – Авиа"),
            _ => tr("0 – Road", "0 – Дорога"),
        };
        let dir_label = |d: i32| match d {
            1 => tr("1 – Reverse", "1 – Обратно"),
            2 => tr("2 – Both", "2 – В обе стороны"),
            _ => tr("0 – Forward", "0 – Вперёд"),
        };

        for (i, path) in self.doc.paths.iter_mut().enumerate() {
            let sel = self.selected == Some(Selected::Path(i));
            let col = path_color(path.kind, sel);
            let stroke = if sel { Stroke::new(1.5, col) } else { Stroke::new(1.0, pal().border) };
            let r = egui::Frame::new().fill(pal().field).stroke(stroke).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(sel, RichText::new(format!("{} #{i}", tr("Path", "Путь"))).strong().color(col)).clicked() {
                        self.selected = Some(Selected::Path(i));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt(("path_kind", i)).width(135.0).selected_text(kind_label(path.kind)).show_ui(ui, |ui| {
                        for k in 0..=3 {
                            if ui.selectable_value(&mut path.kind, k, kind_label(k)).changed() {
                                changed = true;
                            }
                        }
                    });
                    egui::ComboBox::from_id_salt(("path_dir", i)).width(135.0).selected_text(dir_label(path.dir)).show_ui(ui, |ui| {
                        for d in 0..=2 {
                            if ui.selectable_value(&mut path.dir, d, dir_label(d)).changed() {
                                changed = true;
                            }
                        }
                    });
                });
                egui::Grid::new(("path_vals", i)).num_columns(6).spacing(Vec2::new(6.0, 4.0)).show(ui, |ui| {
                    ui.label("X");
                    changed |= ui.add(egui::DragValue::new(&mut path.x).speed(0.05).fixed_decimals(3).suffix(" m")).changed();
                    ui.label("Z");
                    changed |= ui.add(egui::DragValue::new(&mut path.z).speed(0.01).fixed_decimals(3).suffix(" m")).changed();
                    ui.label(tr("Width", "Ширина"));
                    changed |= ui.add(egui::DragValue::new(&mut path.width).speed(0.05).range(0.1..=50.0).fixed_decimals(2).suffix(" m")).changed();
                    ui.end_row();
                });
            });
            if sel && self.scroll_to_selected {
                r.response.scroll_to_me(Some(egui::Align::Center));
            }
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            self.doc.paths.remove(i);
            self.selected = None;
            changed = true;
        }
        if ui.button(icons::labelled(Icon::Add, tr("Add path", "Добавить путь"))).clicked() {
            self.doc.paths.push(SliPath::default());
            changed = true;
        }
        if changed {
            self.commit_change();
        }
    }

    fn show_shifter_tab(&mut self, ui: &mut egui::Ui) {
        let mut meta_changed = false;
        egui::Frame::new().fill(pal().field).stroke(Stroke::new(1.0, pal().border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new(tr("Spline properties", "Свойства сплайна")).strong());
            ui.add_space(4.0);
            let mut fname = self.doc.friendly_name.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(tr("Name", "Имя"));
                if ui.text_edit_singleline(&mut fname).changed() {
                    self.doc.friendly_name = (!fname.trim().is_empty()).then_some(fname);
                    meta_changed = true;
                }
            });
            meta_changed |= ui.checkbox(&mut self.doc.only_editor, tr("Editor only ([onlyeditor])", "Только в редакторе ([onlyeditor])")).changed();
        });
        if meta_changed {
            self.commit_change();
        }

        ui.add_space(6.0);
        egui::Frame::new().fill(pal().field).stroke(Stroke::new(1.0, pal().border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new(tr("Offset / Move", "Сдвиг / Перемещение")).strong());
            ui.add_space(4.0);
            egui::Grid::new("shifter_offset").num_columns(2).spacing(Vec2::new(8.0, 4.0)).show(ui, |ui| {
                ui.label("X Offset");
                ui.add(egui::DragValue::new(&mut self.shift_x).speed(0.1).fixed_decimals(3).suffix(" m"));
                ui.end_row();
                ui.label("Z Offset");
                ui.add(egui::DragValue::new(&mut self.shift_z).speed(0.01).fixed_decimals(3).suffix(" m"));
                ui.end_row();
            });
            ui.checkbox(&mut self.shift_paths, tr("Also shift / flip paths", "Также сдвигать / отражать пути"));
            ui.horizontal(|ui| {
                if ui.button(icons::labelled(Icon::Move, tr("Apply offset", "Применить сдвиг"))).clicked() {
                    self.doc.shift_points(self.shift_x, self.shift_z, self.shift_paths);
                    self.commit_change();
                }
                if ui.button(icons::labelled(Icon::Snap, tr("Centre origin", "Центрировать начало"))).on_hover_text(tr("Move the root origin (0, 0) to the horizontal centre of the spline", "Переместить начало координат (0, 0) в горизонтальный центр сплайна")).clicked() {
                    if let Some((lo, hi)) = self.doc.x_bounds() {
                        let mid = 0.5 * (lo + hi);
                        self.doc.move_origin(mid, 0.0);
                        self.commit_change();
                    }
                }
            });
        });

        ui.add_space(6.0);
        egui::Frame::new().fill(pal().field).stroke(Stroke::new(1.0, pal().border)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new(tr("Flip / Mirror profile", "Отразить профиль")).strong());
            ui.add_space(4.0);
            ui.checkbox(&mut self.keep_face_dir, tr("Keep face direction (swap U)", "Сохранять сторону грани (менять U)"));
            ui.label(RichText::new(tr("Mirrors profile points across the centre line (X -> -X) and swaps point pairs so texture facing stays valid.", "Отражает точки профиля относительно оси (X -> -X) и меняет пары точек местами, чтобы сохранилась правильная сторона текстуры.")).small().color(pal().text_dim));
            if ui.button(icons::labelled(Icon::Flip, tr("Flip / Mirror", "Отразить"))).clicked() {
                self.doc.flip_profile(self.keep_face_dir, self.shift_paths);
                self.commit_change();
            }
        });

        ui.add_space(6.0);
        egui::Frame::new().fill(pal().field).stroke(Stroke::new(1.0, Color32::from_rgb(0xf7, 0x81, 0x66))).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new(tr("Reset", "Сброс")).strong().color(Color32::from_rgb(0xf7, 0x81, 0x66)));
            if ui.add_enabled(self.original.is_some(), egui::Button::new(icons::labelled(Icon::Restart, tr("Reset to original", "Вернуть исходный")))).clicked() {
                if let Some(orig) = self.original.clone() {
                    self.doc = orig;
                    self.shift_x = 0.0;
                    self.shift_z = 0.0;
                    self.selected = None;
                    self.commit_change();
                }
            }
        });
    }

    fn show_raw_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(icons::labelled(Icon::Refresh, tr("Regenerate from editor", "Собрать из редактора"))).clicked() {
                self.raw_text = self.doc.to_sli(false);
            }
            if ui.button(icons::labelled(Icon::Build, tr("Apply raw text", "Применить текст"))).clicked() {
                self.doc = SliDoc::parse(&self.raw_text);
                self.selected = None;
                self.commit_change();
            }
        });
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::multiline(&mut self.raw_text)
                .font(egui::TextStyle::Monospace)
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(24),
        );
    }

    fn show_statusbar(&self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        let matched = self.doc.textures.iter().filter(|t| self.resolve_texture(&t.filename, roots).is_some()).count();
        let total = self.doc.textures.len();
        ui.horizontal(|ui| {
            ui.label(RichText::new(if self.status.is_empty() { tr("No file loaded", "Файл не загружен") } else { &self.status }).small());
            if total > 0 {
                let col = if matched == total { Color32::from_rgb(0x3f, 0xb9, 0x50) } else { Color32::from_rgb(0xf7, 0x81, 0x66) };
                ui.label(RichText::new(format!("({matched}/{total} {})", tr("textures", "текстур"))).small().color(col));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "HP:{}  Tex:{}  Profiles:{}  Paths:{}",
                        self.doc.height_profiles.len(),
                        self.doc.textures.len(),
                        self.doc.profiles.len(),
                        self.doc.paths.len()
                    ))
                    .small()
                    .color(pal().text_dim),
                );
            });
        });
    }
}

fn draw_dashed_vline(p: &egui::Painter, x: f32, y0: f32, y1: f32, col: Color32) {
    let mut y = y0;
    let stroke = Stroke::new(1.0, col);
    while y < y1 {
        let ny = (y + 4.0).min(y1);
        p.line_segment([Pos2::new(x, y), Pos2::new(x, ny)], stroke);
        y += 8.0;
    }
}

fn point_in_quad(pt: Pos2, q: [Pos2; 4]) -> bool {
    let in_tri = |a: Pos2, b: Pos2, c: Pos2| -> bool {
        let s1 = (b.x - a.x) * (pt.y - a.y) - (b.y - a.y) * (pt.x - a.x);
        let s2 = (c.x - b.x) * (pt.y - b.y) - (c.y - b.y) * (pt.x - b.x);
        let s3 = (a.x - c.x) * (pt.y - c.y) - (a.y - c.y) * (pt.x - c.x);
        let has_neg = s1 < 0.0 || s2 < 0.0 || s3 < 0.0;
        let has_pos = s1 > 0.0 || s2 > 0.0 || s3 > 0.0;
        !(has_neg && has_pos)
    };
    in_tri(q[0], q[1], q[2]) || in_tri(q[0], q[2], q[3])
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Where a spline is written: one of the OMSI 2 installation goes to the same place in
/// openOMSI's content folder instead (the game reads that first; the installation is never
/// written), anything else where it was asked for.
fn writable(path: &Path, roots: Option<&Roots>) -> PathBuf {
    let Some(r) = roots else { return path.to_path_buf() };
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let omsi = canon(&r.omsi);
    let full = path.parent().map(|d| canon(d).join(path.file_name().unwrap_or_default())).unwrap_or_else(|| path.to_path_buf());
    match full.strip_prefix(&omsi) {
        Ok(rel) => crate::doc::safe::own_path(&r.content, &rel.to_string_lossy()),
        Err(_) => path.to_path_buf(),
    }
}

#[cfg(test)]
mod writable_tests {
    use super::*;

    /// A spline of the installation is saved into the content folder at the same place;
    /// the installation itself is never written.
    #[test]
    fn a_spline_of_the_installation_is_saved_in_the_content_folder() {
        let base = std::env::temp_dir().join(format!("openmapper-spline-save-{}", std::process::id()));
        let (omsi, content) = (base.join("OMSI 2"), base.join("content"));
        std::fs::create_dir_all(omsi.join("Splines/Strassen")).unwrap();
        std::fs::create_dir_all(&content).unwrap();
        let roots = Roots { omsi: omsi.clone(), content: content.clone() };
        let to = writable(&omsi.join("Splines/Strassen/road.sli"), Some(&roots));
        assert!(to.starts_with(&content), "written into the content folder: {}", to.display());
        assert!(to.to_string_lossy().replace('\\', "/").to_lowercase().ends_with("splines/strassen/road.sli"));
        let own = content.join("Splines/mine.sli");
        assert_eq!(writable(&own, Some(&roots)), own, "the content folder's own stays where it is");
        let _ = std::fs::remove_dir_all(&base);
    }
}
