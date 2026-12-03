//! Native OMSI `.sli` Spline Editor window: 2D interactive cross-section & 3D textured extruded
//! preview, Height Profiles, Textures (with auto-loading & patchwork_chain), Graphical Profiles
//! (with interactive visual UV range picker), Traffic Paths, Point Shifter (offset & mirror),
//! Raw `.sli` source editor, and Undo / Redo.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use glam::Vec3;

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::spline_edit::{HeightProfile, PatchworkChain, ProfilePnt, SliDoc, SliHistory, SliPath, SliProfile, SliTexture};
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

pub struct SplineEditor {
    pub open: bool,
    doc: SliDoc,
    original: Option<SliDoc>,
    history: SliHistory,
    /// Currently open `.sli` file path on disk, if any.
    current_path: Option<PathBuf>,
    /// All `.sli` files in the currently opened folder (for quick switching).
    folder_slis: Vec<PathBuf>,
    /// Basename (lowercase) -> file path for textures found in the opened folder / sibling `texture/`.
    folder_textures: HashMap<String, PathBuf>,
    /// Explicit per-texture filename overrides picked by the user.
    custom_textures: HashMap<String, PathBuf>,
    pics: TexCache,

    view: ViewMode,
    tab: EditorTab,
    selected: Option<Selected>,
    scroll_to_selected: bool,

    // 2D preview options
    show_paths: bool,
    show_profiles: bool,
    show_heights: bool,
    view_scale: f32,

    // 3D orbit camera
    orbit_theta: f32,
    orbit_phi: f32,
    orbit_dist: f32,

    // Shifter controls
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
            show_paths: true,
            show_profiles: true,
            show_heights: true,
            view_scale: 1.0,
            orbit_theta: 0.45,
            orbit_phi: 1.05,
            orbit_dist: 18.0,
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
                self.scan_dir(dir);
            }
        }
        self.doc = SliDoc::parse(&text);
        self.original = Some(self.doc.clone());
        self.history.reset(self.doc.clone());
        self.raw_text = text;
        self.current_path = Some(path.to_path_buf());
        self.selected = None;
        self.dirty = false;
        self.status = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    }

    /// Open a folder containing `.sli` files and a `texture/` subfolder.
    fn load_folder(&mut self, dir: &Path) {
        self.scan_dir(dir);
        if let Some(first) = self.folder_slis.first().cloned() {
            self.load_sli_path(&first, false);
        } else {
            self.status = tr("No .sli file found in the chosen folder", "В выбранной папке нет файлов .sli").to_string();
        }
    }

    /// Scan `dir` for `.sli` files and textures (including `texture/` subfolder).
    fn scan_dir(&mut self, dir: &Path) {
        self.folder_slis.clear();
        self.folder_textures.clear();
        let mut stack = vec![dir.to_path_buf()];
        let mut depth = 0usize;
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                    if depth < 2 && (name == "texture" || name == "textures") {
                        stack.push(p);
                    }
                } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                    let ext_l = ext.to_ascii_lowercase();
                    if ext_l == "sli" && d == dir {
                        self.folder_slis.push(p);
                    } else if matches!(ext_l.as_str(), "png" | "bmp" | "dds" | "tga" | "jpg" | "jpeg") {
                        if let Some(base) = p.file_name().map(|f| f.to_string_lossy().to_ascii_lowercase()) {
                            self.folder_textures.entry(base).or_insert(p);
                        }
                    }
                }
            }
            depth += 1;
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

    /// Resolve a texture filename referenced by this `.sli` to a concrete path on disk.
    fn resolve_texture(&self, filename: &str, roots: Option<&Roots>) -> Option<PathBuf> {
        let trimmed = filename.trim();
        if trimmed.is_empty() {
            return None;
        }
        let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).to_ascii_lowercase();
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

    fn save_to(&mut self, path: &Path, actions: &mut Vec<Action>) {
        let content = self.doc.to_sli(true);
        match std::fs::write(path, content.as_bytes()) {
            Ok(()) => {
                self.current_path = Some(path.to_path_buf());
                self.original = Some(self.doc.clone());
                self.dirty = false;
                let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                self.status = format!("{}: {name}", tr("Saved", "Сохранено"));
                actions.push(Action::SplineSaved(path.to_path_buf()));
            }
            Err(e) => {
                self.status = format!("{}: {e}", tr("Could not save", "Не удалось сохранить"));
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
            .default_size(Vec2::new(1080.0, 680.0))
            .min_size(Vec2::new(760.0, 480.0))
            .resizable(true)
            .show(ctx, |ui| {
                // Undo / Redo keyboard shortcuts while interacting inside the window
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
                let status_h = 22.0;
                let body_h = (avail.y - status_h - 8.0).max(200.0);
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
            if let Some(rel) = selected_spline_rel {
                if ui.button(icons::labelled(Icon::Road, tr("From map selection", "Из выделенного на карте"))).on_hover_text(rel).clicked() {
                    self.open_rel(rel, roots);
                }
            }
            if self.folder_slis.len() > 1 {
                let cur_name = self.current_path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let mut picked = None;
                egui::ComboBox::from_id_salt("sli_folder_picker").width(180.0).selected_text(cur_name).show_ui(ui, |ui| {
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
                    self.save_to(&path, actions);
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
                } else {
                    dlg = dlg.set_file_name("exported.sli");
                }
                if let Some(dest) = dlg.save_file() {
                    self.save_to(&dest, actions);
                }
            }
        });
    }

    fn show_preview_pane(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        ui.horizontal(|ui| {
            if ui.selectable_label(self.view == ViewMode::Preview2D, icons::labelled(Icon::Line, tr("2D preview", "2D просмотр"))).clicked() {
                self.view = ViewMode::Preview2D;
            }
            if ui.selectable_label(self.view == ViewMode::Preview3D, icons::labelled(Icon::Model3d, tr("3D preview", "3D просмотр"))).clicked() {
                self.view = ViewMode::Preview3D;
            }
            ui.separator();
            if self.view == ViewMode::Preview2D {
                ui.checkbox(&mut self.show_paths, tr("Paths", "Пути"));
                ui.checkbox(&mut self.show_profiles, tr("Profiles", "Профили"));
                ui.checkbox(&mut self.show_heights, tr("Height profiles", "Профили высот"));
                ui.add(egui::Slider::new(&mut self.view_scale, 0.2..=5.0).fixed_decimals(1).suffix("x"));
            } else {
                ui.label(RichText::new(tr("Drag to orbit · Scroll to zoom", "Перетаскивайте для вращения · Колесо для масштаба")).small().color(pal().text_dim));
                if ui.small_button(tr("Reset view", "Сбросить вид")).clicked() {
                    self.orbit_theta = 0.45;
                    self.orbit_phi = 1.05;
                    self.orbit_dist = 18.0;
                }
            }
        });
        ui.add_space(4.0);
        let size = ui.available_size().max(Vec2::new(200.0, 200.0));
        match self.view {
            ViewMode::Preview2D => self.draw_2d(ui, size),
            ViewMode::Preview3D => self.draw_3d(ui, size, roots),
        }
    }

    fn draw_2d(&mut self, ui: &mut egui::Ui, size: Vec2) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter_at(rect);
        p.rect(rect, 4.0, Color32::from_rgb(0x0d, 0x11, 0x17), Stroke::new(1.0, pal().border), StrokeKind::Inside);

        // Mouse wheel zoom
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let delta = if scroll > 0.0 { 0.15 } else { -0.15 };
                self.view_scale = (self.view_scale + delta).clamp(0.2, 5.0);
            }
        }

        if self.doc.height_profiles.is_empty() && self.doc.profiles.is_empty() && self.doc.paths.is_empty() {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, tr("Open a .sli file or click New to start", "Откройте .sli или нажмите «Новый»"), egui::FontId::proportional(14.0), pal().text_dim);
            return;
        }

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
            x_min = x_min.min(path.x);
            x_max = x_max.max(path.x);
            y_max = y_max.max(path.z.max(0.5));
        }
        if !x_min.is_finite() || (x_max - x_min).abs() < 1e-4 {
            x_min = -5.0;
            x_max = 5.0;
        }
        if !y_max.is_finite() || (y_max - y_min).abs() < 1e-4 {
            y_min = 0.0;
            y_max = 1.0;
        }

        let pad = 36.0_f64;
        let w = rect.width() as f64;
        let h = rect.height() as f64;
        let scaled_w = (w * self.view_scale as f64 - pad * 2.0).max(20.0);
        let scaled_h = (h * self.view_scale as f64 - pad * 2.0).max(20.0);
        let aspect = (scaled_w / (x_max - x_min)).min(scaled_h / (y_max - y_min));
        let view_w = (x_max - x_min) * aspect;
        let view_h = (y_max - y_min) * aspect;
        let ox0 = rect.left() as f64 + (w - view_w) * 0.5;
        let oy0 = rect.top() as f64 + (h - view_h) * 0.5;

        let wx = |x: f64| (ox0 + (x - x_min) * aspect) as f32;
        let wy = |y: f64| (oy0 + (y_max - y) * aspect) as f32;

        // Grid
        let grid_step = |range: f64| -> f64 {
            let raw = (range / 10.0).max(0.1);
            10.0_f64.powf(raw.log10().ceil())
        };
        let gx_step = grid_step(x_max - x_min);
        let gy_step = grid_step(y_max - y_min);
        let grid_col = Color32::from_rgb(0x1c, 0x22, 0x30);
        let label_col = Color32::from_rgb(0x8b, 0x94, 0x9e);

        let mut gx = (x_min / gx_step).ceil() * gx_step;
        while gx <= x_max + 1e-6 {
            let px = wx(gx);
            p.line_segment([Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())], Stroke::new(1.0, grid_col));
            if gx.abs() > 1e-6 {
                p.text(Pos2::new(px, rect.bottom() - 10.0), egui::Align2::CENTER_CENTER, format!("{gx:.1}m"), egui::FontId::proportional(10.0), label_col);
            }
            gx += gx_step;
        }
        let mut gy = (y_min / gy_step).ceil() * gy_step;
        while gy <= y_max + 1e-6 {
            let py = wy(gy);
            p.line_segment([Pos2::new(rect.left(), py), Pos2::new(rect.right(), py)], Stroke::new(1.0, grid_col));
            if gy.abs() > 1e-6 {
                p.text(Pos2::new(rect.left() + 6.0, py), egui::Align2::LEFT_CENTER, format!("{gy:.1}m"), egui::FontId::proportional(10.0), label_col);
            }
            gy += gy_step;
        }

        // X (green) and Y (red) axes + origin
        let origin_x = wx(0.0);
        let origin_y = wy(0.0);
        p.line_segment([Pos2::new(origin_x, rect.top()), Pos2::new(origin_x, rect.bottom())], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xff, 0x4b, 0x4b, 140)));
        p.line_segment([Pos2::new(rect.left(), origin_y), Pos2::new(rect.right(), origin_y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x2e, 0xcc, 0x71, 140)));
        p.circle_filled(Pos2::new(origin_x, origin_y), 3.5, Color32::from_rgb(0xe6, 0xed, 0xf3));
        p.text(Pos2::new(origin_x + 6.0, origin_y + 10.0), egui::Align2::LEFT_CENTER, "0", egui::FontId::proportional(10.0), Color32::from_rgb(0xe6, 0xed, 0xf3));

        // Height profiles
        if self.show_heights {
            for (hpi, hp) in self.doc.height_profiles.iter().enumerate() {
                let sel = self.selected == Some(Selected::HeightProfile(hpi));
                let col = if sel { Color32::YELLOW } else { Color32::from_rgb(0x99, 0x99, 0x99) };
                let width = if sel { 3.0 } else { 1.2 };
                p.line_segment([Pos2::new(wx(hp.x_start), wy(hp.h_start)), Pos2::new(wx(hp.x_end), wy(hp.h_end))], Stroke::new(width, col));
            }
        }

        // Graphical profiles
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
                let r = if sel { 5.0 } else { 3.5 };
                for &pt in &pts {
                    p.circle_filled(pt, r, col);
                }
                let mid = pts[pts.len() / 2];
                p.text(mid - Vec2::new(0.0, 10.0), egui::Align2::CENTER_CENTER, format!("T{tid}"), egui::FontId::proportional(10.0), col);
            }
        }

        // Paths (forward = white up arrow, reverse = red down arrow)
        if self.show_paths {
            for (pi, path) in self.doc.paths.iter().enumerate() {
                let bx = wx(path.x);
                let by = origin_y;
                let sel = self.selected == Some(Selected::Path(pi));
                if sel {
                    p.circle_stroke(Pos2::new(bx, by), 18.0, Stroke::new(2.0, Color32::from_rgb(0x58, 0xa6, 0xff)));
                }
                let arrow_h = 14.0;
                if path.dir == 0 || path.dir == 2 {
                    let c = if sel { Color32::from_rgb(0x58, 0xa6, 0xff) } else { Color32::WHITE };
                    p.add(egui::Shape::convex_polygon(
                        vec![Pos2::new(bx, by - arrow_h), Pos2::new(bx - 5.0, by - 4.0), Pos2::new(bx + 5.0, by - 4.0)],
                        c,
                        Stroke::NONE,
                    ));
                }
                if path.dir == 1 || path.dir == 2 {
                    p.add(egui::Shape::convex_polygon(
                        vec![Pos2::new(bx, by + arrow_h), Pos2::new(bx - 5.0, by + 4.0), Pos2::new(bx + 5.0, by + 4.0)],
                        Color32::from_rgb(0xff, 0x4b, 0x4b),
                        Stroke::NONE,
                    ));
                }
            }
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
                        let pt = Pos2::new(wx(path.x), origin_y);
                        if (click.x - pt.x).abs() < 10.0 && (click.y - pt.y).abs() < 18.0 {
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
        let (rect, resp) = ui.allocate_exact_size(size, Sense::drag());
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
                self.orbit_dist = (self.orbit_dist - scroll * 0.03).clamp(2.5, 80.0);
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

        if self.doc.profiles.is_empty() {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, tr("No profiles to preview in 3D", "Нет профилей для 3D просмотра"), egui::FontId::proportional(13.0), pal().text_dim);
            return;
        }

        // Resolve texture IDs up front
        let ctx = ui.ctx().clone();
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture(&t.filename, roots)).collect();
        let tex_ids: Vec<Option<egui::TextureId>> = resolved.into_iter().map(|opt| opt.and_then(|path| self.pics.get(&ctx, &path))).collect();

        // Build extruded textured quads along Z (-10..=10 m)
        const SPLINE_LEN: f32 = 20.0;
        const SEGS: usize = 16;
        struct DrawQuad {
            depth: f32,
            tex: Option<egui::TextureId>,
            corners: [Pos2; 4],
            uvs: [Pos2; 4],
            color: Color32,
        }
        let mut quads: Vec<DrawQuad> = Vec::new();
        let light_dir = Vec3::new(0.4, 0.85, 0.35).normalize();

        for (pi, prof) in self.doc.profiles.iter().enumerate() {
            if prof.points.len() < 2 {
                continue;
            }
            let tid = if !self.doc.textures.is_empty() { prof.texture_id.min(self.doc.textures.len() - 1) } else { 0 };
            let tex = tex_ids.get(tid).copied().flatten();
            let base_col = PROFILE_COLORS[pi % PROFILE_COLORS.len()];
            let pw = self.doc.textures.get(tid).and_then(|t| t.patchwork.as_ref());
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
                if let (Some(pw), false) = (pw, letters.is_empty()) {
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

            for zi in 0..SEGS {
                let z0_m = (zi as f32 / SEGS as f32) * SPLINE_LEN;
                let z1_m = ((zi + 1) as f32 / SEGS as f32) * SPLINE_LEN;
                let z0 = z0_m - SPLINE_LEN * 0.5;
                let z1 = z1_m - SPLINE_LEN * 0.5;
                let v0 = v_at(z0_m);
                let v1 = v_at(z1_m);

                for pair in prof.points.windows(2) {
                    let a3 = Vec3::new(pair[0].x as f32, pair[0].y as f32, z0);
                    let b3 = Vec3::new(pair[1].x as f32, pair[1].y as f32, z0);
                    let c3 = Vec3::new(pair[1].x as f32, pair[1].y as f32, z1);
                    let d3 = Vec3::new(pair[0].x as f32, pair[0].y as f32, z1);
                    let (Some((pa, za)), Some((pb, zb)), Some((pc, zc)), Some((pd, zd))) = (project(a3), project(b3), project(c3), project(d3)) else {
                        continue;
                    };
                    let n = (b3 - a3).cross(d3 - a3).normalize_or_zero();
                    let shade = (0.55 + 0.45 * n.dot(light_dir).abs()).clamp(0.45, 1.0);
                    let tint = if tex.is_some() {
                        let s = (255.0 * shade) as u8;
                        Color32::from_rgb(s, s, s)
                    } else {
                        Color32::from_rgb(
                            (base_col.r() as f32 * shade) as u8,
                            (base_col.g() as f32 * shade) as u8,
                            (base_col.b() as f32 * shade) as u8,
                        )
                    };
                    let u0 = pair[0].u as f32;
                    let u1 = pair[1].u as f32;
                    quads.push(DrawQuad {
                        depth: (za + zb + zc + zd) * 0.25,
                        tex,
                        corners: [pa, pb, pc, pd],
                        uvs: [Pos2::new(u0, v0), Pos2::new(u1, v0), Pos2::new(u1, v1), Pos2::new(u0, v1)],
                        color: tint,
                    });
                }
            }
        }

        // Painter's sort back-to-front
        quads.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        for q in quads {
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
        if ui.button(icons::labelled(Icon::Add, tr("Add height profile", "Добавить профиль высоты"))).clicked() {
            self.doc.height_profiles.push(HeightProfile::default());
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
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture(&t.filename, roots)).collect();

        for (i, tex) in self.doc.textures.iter_mut().enumerate() {
            egui::Frame::new().fill(pal().field).stroke(Stroke::new(1.0, pal().border)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} #{i}", tr("Texture", "Текстура"))).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    // Thumbnail preview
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
        let mut remap_req: Option<(usize, f64, f64)> = None;
        let tex_names: Vec<String> = self.doc.textures.iter().enumerate().map(|(i, t)| format!("#{i} {}", t.filename)).collect();
        let resolved: Vec<Option<PathBuf>> = self.doc.textures.iter().map(|t| self.resolve_texture(&t.filename, roots)).collect();
        let ctx = ui.ctx().clone();

        for pi in 0..self.doc.profiles.len() {
            let sel = self.selected == Some(Selected::Profile(pi));
            let stroke = if sel { Stroke::new(1.5, Color32::from_rgb(0x3b, 0x82, 0xf6)) } else { Stroke::new(1.0, pal().border) };
            let r = egui::Frame::new().fill(pal().field).stroke(stroke).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                let prof = &mut self.doc.profiles[pi];
                ui.horizontal(|ui| {
                    if ui.selectable_label(sel, RichText::new(format!("{} #{pi}", tr("Profile", "Профиль"))).strong()).clicked() {
                        self.selected = Some(Selected::Profile(pi));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                            remove_prof = Some(pi);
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

                // Interactive visual UV Range Picker
                if prof.points.len() >= 2 {
                    let u_min = prof.points.iter().map(|p| p.u).fold(f64::INFINITY, f64::min);
                    let u_max = prof.points.iter().map(|p| p.u).fold(f64::NEG_INFINITY, f64::max);
                    ui.add_space(4.0);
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
        if let Some(pi) = remove_prof {
            self.doc.profiles.remove(pi);
            self.selected = None;
            changed = true;
        }
        if ui.button(icons::labelled(Icon::Add, tr("Add profile", "Добавить профиль"))).clicked() {
            self.doc.profiles.push(SliProfile::default());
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
            let stroke = if sel { Stroke::new(1.5, Color32::from_rgb(0x58, 0xa6, 0xff)) } else { Stroke::new(1.0, pal().border) };
            let r = egui::Frame::new().fill(pal().field).stroke(stroke).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(sel, RichText::new(format!("{} #{i}", tr("Path", "Путь"))).strong()).clicked() {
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
            if ui.button(icons::labelled(Icon::Move, tr("Apply offset", "Применить сдвиг"))).clicked() {
                self.doc.shift_points(self.shift_x, self.shift_z, self.shift_paths);
                self.commit_change();
            }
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
                .desired_rows(26),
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

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}
