//! The spline editor (Tools > Spline editor, or from a spline selected on the map): a
//! `.sli` road's cross-section edited as one mesh, in 2D and in 3D side by side.
//!
//! Corners (an edge along the road in 3D) and faces are picked with a click, a box or
//! Shift; they move, turn and scale with the handles or by numbers, and are duplicated,
//! mirrored, split, extended and deleted. A corner where two strips meet moves as one.
//! Textures are added, swapped and given to faces from the strip at the bottom, their
//! mapping set across the faces; lanes and height profiles are edited the same way. Every
//! edit is undone with Ctrl+Z. The file is kept whole (`crate::sli`): what the editor does
//! not show stays as it was written.

mod files;
mod panel;
mod strip;
mod view;
mod view2d;
mod view3d;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::{RichText, Vec2};

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::sli::edit::{self, Item, Selection};
use crate::sli::Sli;
use crate::theme::pal;
use crate::ui::Action;
use crate::ui_tex::TexCache;

/// What a click picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mode {
    /// Corners of the cross-section (edges along the road in 3D).
    #[default]
    Verts,
    Faces,
}

/// What the handles in the views do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    #[default]
    Move,
    Rotate,
    Scale,
}

/// Which views are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Views {
    #[default]
    Both,
    Flat,
    Solid,
    /// The file's text.
    Text,
}

/// Which pictures of the textures the 3D view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub(crate) enum Season {
    #[default]
    Summer,
    Winter,
    Snow,
    Snowfall,
}

impl Season {
    /// The folder OMSI looks in for the season's picture, beside the texture.
    pub(crate) fn folder(self) -> Option<&'static str> {
        match self {
            Season::Summer => None,
            Season::Winter => Some("Winter"),
            Season::Snow => Some("WinterSnow"),
            Season::Snowfall => Some("WinterSnowfall"),
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Season::Summer => tr("Summer", "Лето"),
            Season::Winter => tr("Winter", "Зима"),
            Season::Snow => tr("Snow", "Снег"),
            Season::Snowfall => tr("Snowfall", "Снегопад"),
        }
    }
}

/// Something asked while there are changes not saved.
#[derive(Debug, Clone)]
enum Pending {
    Open(PathBuf),
    New,
}

/// What a save writes besides the `.sli`: the textures' `.cfg`s and season pictures.
#[derive(Clone, PartialEq, Default)]
pub(crate) struct Extra {
    /// `.cfg`s by the texture's name in lower case.
    pub cfgs: BTreeMap<String, files::TexCfg>,
    /// Season pictures to copy in: (the texture's name in lower case, the season) → the picture.
    pub seasons: BTreeMap<(String, Season), PathBuf>,
}

impl Extra {
    fn is_empty(&self) -> bool {
        self.cfgs.is_empty() && self.seasons.is_empty()
    }
}

/// A step of the history: the file, what goes with it and what was selected.
#[derive(Clone, PartialEq)]
struct Step {
    doc: Sli,
    extra: Extra,
    sel: Selection,
}

pub struct SplineEditor {
    pub open: bool,
    pub(crate) doc: Sli,
    pub(crate) extra: Extra,
    /// The file on disk (None: made here and not saved yet).
    pub(crate) path: Option<PathBuf>,
    /// The file as last opened or saved (changes are what differs from it).
    saved: Sli,
    pub(crate) sel: Selection,
    pub(crate) mode: Mode,
    pub(crate) tool: Tool,
    pub(crate) views: Views,
    /// Corners where strips meet move as one, and lanes and height profiles go with them.
    pub(crate) join: bool,
    /// A face made wider pushes the road beyond it along.
    pub(crate) push: bool,
    pub(crate) snap: bool,
    pub(crate) grid: f64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The state the last step of the history ends in.
    committed: Step,
    pub(crate) v2: view2d::Cam2,
    pub(crate) v3: view3d::Cam3,
    pub(crate) drag: Option<view::Drag>,
    /// The texture chosen in the strip (its properties are shown when no face is selected).
    pub(crate) active_tex: usize,
    pub(crate) season: Season,
    pub(crate) pics: TexCache,
    pub(crate) files: files::Files,
    pub(crate) show_heights: bool,
    pub(crate) show_paths: bool,
    pub(crate) uv_lock: bool,
    pub(crate) uv_step: f64,
    /// Numbers typed for turning and scaling.
    pub(crate) turn_by: f64,
    pub(crate) scale_by: [f64; 2],
    text: String,
    text_error: Option<String>,
    pending: Option<Pending>,
    status: String,
    /// The pointer is over the window or one of its fields has the keyboard: the map does
    /// not take the keys.
    pub takes_keys: bool,
    /// Sibling `.sli` files of the one open.
    siblings: Vec<PathBuf>,
    maximised: bool,
    /// What a right-click in a view was on: the item, the place across, how far along.
    pub(crate) menu_at: Option<(Option<Item>, (f64, f64), f32)>,
    /// How the views laid the cross-section out last frame (the tests find things by it).
    pub(crate) last_flat: Option<view2d::Flat>,
    pub(crate) last_eye: Option<view3d::Eye>,
}

impl Default for SplineEditor {
    fn default() -> Self {
        let doc = Sli::starter();
        SplineEditor {
            open: false,
            saved: doc.clone(),
            committed: Step { doc: doc.clone(), extra: Extra::default(), sel: Selection::new() },
            doc,
            extra: Extra::default(),
            path: None,
            sel: Selection::new(),
            mode: Mode::Verts,
            tool: Tool::Move,
            views: Views::Both,
            join: true,
            push: true,
            snap: true,
            grid: 0.05,
            undo: Vec::new(),
            redo: Vec::new(),
            v2: Default::default(),
            v3: Default::default(),
            drag: None,
            active_tex: 0,
            season: Season::Summer,
            pics: TexCache::default(),
            files: Default::default(),
            show_heights: true,
            show_paths: true,
            uv_lock: true,
            uv_step: 0.125,
            turn_by: 15.0,
            scale_by: [1.0, 1.0],
            text: String::new(),
            text_error: None,
            pending: None,
            status: String::new(),
            takes_keys: false,
            siblings: Vec::new(),
            maximised: false,
            menu_at: None,
            last_flat: None,
            last_eye: None,
        }
    }
}

/// How many steps back the history keeps.
const HISTORY: usize = 300;

impl SplineEditor {
    /// Open the window on a spline by the path a map gives it (`Splines\...\road.sli`).
    pub fn open_rel(&mut self, rel: &str, roots: Option<&Roots>) {
        self.open = true;
        let Some(roots) = roots else { return };
        let path = roots.resolve(rel);
        if !path.is_file() {
            self.status = format!("{}: {rel}", tr("Could not find the file", "Не найден файл"));
            return;
        }
        if self.path.as_deref().is_some_and(|p| same_file(p, &path)) {
            return;
        }
        self.ask(Pending::Open(path));
    }

    /// Open the window on a file.
    pub fn open_path(&mut self, path: &Path) {
        self.open = true;
        self.ask(Pending::Open(path.to_path_buf()));
        // (OPENMAPPER_SPLINE_PICK=f2.1,v0.0,p1: faces, corners and lanes picked, for checks
        // without a person at the screen)
        if let Ok(pick) = std::env::var("OPENMAPPER_SPLINE_PICK") {
            for it in pick.split(',') {
                let (k, rest) = it.split_at(it.len().min(1));
                let nums: Vec<usize> = rest.split('.').filter_map(|n| n.parse().ok()).collect();
                match (k, nums.as_slice()) {
                    ("f", [p, i]) => {
                        self.sel.insert(Item::Face(*p, *i));
                        self.mode = Mode::Faces;
                    }
                    ("v", [p, i]) => {
                        self.sel.insert(Item::Vert(*p, *i));
                    }
                    ("p", [k]) => {
                        self.sel.insert(Item::Path(*k));
                    }
                    _ => {}
                }
            }
            self.sel = edit::valid(&self.doc, &self.sel);
        }
    }

    fn dirty(&self) -> bool {
        self.doc != self.saved || !self.extra.is_empty()
    }

    /// Do it now, or ask first when there are changes not saved.
    fn ask(&mut self, p: Pending) {
        if self.dirty() {
            self.pending = Some(p);
        } else {
            self.run(p);
        }
    }

    fn run(&mut self, p: Pending) {
        match p {
            Pending::Open(path) => self.load(&path),
            Pending::New => {
                self.reset(Sli::starter(), None);
                self.status = tr("A new spline", "Новый сплайн").to_string();
            }
        }
    }

    fn load(&mut self, path: &Path) {
        match std::fs::read(path) {
            Ok(bytes) => {
                self.reset(Sli::from_bytes(&bytes), Some(path.to_path_buf()));
                self.status = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            }
            Err(e) => self.status = format!("{}: {e}", tr("Could not read the file", "Не удалось прочитать файл")),
        }
    }

    fn reset(&mut self, doc: Sli, path: Option<PathBuf>) {
        self.saved = doc.clone();
        self.committed = Step { doc: doc.clone(), extra: Extra::default(), sel: Selection::new() };
        self.doc = doc;
        self.extra = Extra::default();
        self.path = path;
        self.sel.clear();
        self.undo.clear();
        self.redo.clear();
        self.drag = None;
        self.active_tex = 0;
        self.text_error = None;
        self.v2.fitted = false;
        self.v3.fitted = false;
        self.files.clear();
        self.siblings = self.path.as_ref().and_then(|p| p.parent()).map(sibling_slis).unwrap_or_default();
    }

    /// Close the history step when the file or the selection changed and nothing is held
    /// (a drag, a number being typed): a drag and a typed number are one step each.
    fn settle(&mut self, ctx: &egui::Context) {
        let held = self.drag.is_some() || ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some());
        if held {
            return;
        }
        if self.committed.doc != self.doc || self.committed.extra != self.extra {
            let now = Step { doc: self.doc.clone(), extra: self.extra.clone(), sel: self.sel.clone() };
            self.undo.push(std::mem::replace(&mut self.committed, now));
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
            self.redo.clear();
        } else {
            self.committed.sel = self.sel.clone();
        }
    }

    pub(crate) fn undo(&mut self) {
        // (an edit not yet closed is undone first)
        if self.committed.doc != self.doc || self.committed.extra != self.extra {
            self.doc = self.committed.doc.clone();
            self.extra = self.committed.extra.clone();
            self.sel = edit::valid(&self.doc, &self.committed.sel);
            return;
        }
        if let Some(s) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.committed, s.clone()));
            self.doc = s.doc;
            self.extra = s.extra;
            self.sel = edit::valid(&self.doc, &s.sel);
            self.drag = None;
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.committed, s.clone()));
            self.doc = s.doc;
            self.extra = s.extra;
            self.sel = edit::valid(&self.doc, &s.sel);
            self.drag = None;
        }
    }

    /// Where a save goes: a spline of the OMSI 2 installation into the content folder, at
    /// the same place (the installation is never written).
    fn save_to(&mut self, path: &Path, roots: Option<&Roots>, actions: &mut Vec<Action>) -> bool {
        let path = writable(path, roots);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::doc::safe::write_atomic(&path, &self.doc.to_bytes()) {
            Ok(()) => {
                self.files.place_waiting(&path, roots);
                let errors = self.write_extra(&path, roots);
                // (read back as written: the next save of an untouched block is line for line)
                if let Ok(bytes) = std::fs::read(&path) {
                    let sel = self.sel.clone();
                    let extra = std::mem::take(&mut self.extra);
                    let (undo, redo) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.redo));
                    let (v2, v3) = (self.v2.clone(), self.v3.clone());
                    let tex = self.active_tex;
                    self.reset(Sli::from_bytes(&bytes), Some(path.clone()));
                    self.sel = edit::valid(&self.doc, &sel);
                    self.committed.sel = self.sel.clone();
                    (self.undo, self.redo) = (undo, redo);
                    (self.v2, self.v3) = (v2, v3);
                    self.active_tex = tex;
                    self.extra = extra;
                }
                self.status = format!("{}: {}", tr("Saved", "Сохранено"), path.display());
                if !errors.is_empty() {
                    self.status = format!("{}. {}: {}", self.status, tr("Not written", "Не записано"), errors.join("; "));
                }
                actions.push(Action::SplineSaved(path));
                true
            }
            Err(e) => {
                self.status = format!("{}: {e}", tr("Could not save", "Не удалось сохранить"));
                false
            }
        }
    }

    /// Write the textures' `.cfg`s and copy their season pictures in. What could not be
    /// written stays to be written at the next save.
    fn write_extra(&mut self, sli: &Path, roots: Option<&Roots>) -> Vec<String> {
        let mut left = Extra::default();
        let mut errors: Vec<String> = Vec::new();
        for (name, c) in std::mem::take(&mut self.extra.cfgs) {
            if let Err(e) = self.files.write_cfg(&name, Some(sli), roots, &c) {
                errors.push(format!("{name}.cfg: {e}"));
                left.cfgs.insert(name, c);
            }
        }
        for ((name, season), pic) in std::mem::take(&mut self.extra.seasons) {
            if let Err(e) = self.files.set_season(&name, Some(sli), roots, season, &pic) {
                errors.push(format!("{name} ({}): {e}", season.label()));
                left.seasons.insert((name, season), pic);
            }
        }
        self.extra = left;
        errors
    }

    fn save(&mut self, roots: Option<&Roots>, actions: &mut Vec<Action>) -> bool {
        match self.path.clone() {
            Some(p) => self.save_to(&p, roots, actions),
            None => self.save_as(roots, actions),
        }
    }

    fn save_as(&mut self, roots: Option<&Roots>, actions: &mut Vec<Action>) -> bool {
        let mut d = rfd::FileDialog::new().set_title(tr("Save the spline", "Сохранить сплайн")).add_filter("OMSI spline", &["sli"]);
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).or_else(|| roots.map(|r| r.content.join("Splines"))) {
            d = d.set_directory(dir);
        }
        d = d.set_file_name(self.path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "my_spline.sli".into()));
        match d.save_file() {
            Some(p) => {
                let p = if p.extension().is_none() { p.with_extension("sli") } else { p };
                self.save_to(&p, roots, actions)
            }
            None => false,
        }
    }

    /// The window. `selected` is the spline selected on the map, if any.
    pub fn window(&mut self, ctx: &egui::Context, roots: Option<&Roots>, selected: Option<&str>, actions: &mut Vec<Action>) {
        self.takes_keys = false;
        if !self.open {
            return;
        }
        let mut open = true;
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| tr("new spline", "новый сплайн").to_string());
        let title = format!("{} · {name}{}", tr("Spline editor", "Редактор сплайнов"), if self.dirty() { " •" } else { "" });
        let screen = ctx.content_rect();
        let mut w = egui::Window::new(title).id(egui::Id::new("spline_editor")).open(&mut open).collapsible(false).resizable(true).min_size(Vec2::new(760.0, 480.0));
        if self.maximised {
            w = w.fixed_rect(screen.shrink(4.0));
        } else {
            let size = Vec2::new((screen.width() * 0.9).min(1560.0), (screen.height() - 80.0).min(940.0));
            w = w.default_size(size).default_pos(egui::pos2(screen.center().x - size.x * 0.5, screen.top() + 34.0));
        }
        let shown = w.show(ctx, |ui| {
            self.keys(ui);
            self.toolbar(ui, roots, selected, actions);
            ui.separator();
            // (the parts are laid into the room the window has, never asking for more: a
            // window whose content asks a few pixels more grows every frame, and everything
            // in it slides away under the pointer)
            let area = ui.available_rect_before_wrap();
            let (panel_w, strip_h, status_h, gap) = (300.0, 112.0, 18.0, 8.0);
            let body_bottom = (area.bottom() - strip_h - status_h - gap).max(area.top() + 200.0);
            let views_rect = egui::Rect::from_min_max(area.min, egui::pos2((area.right() - panel_w - gap).max(area.left() + 300.0), body_bottom));
            let panel_rect = egui::Rect::from_min_max(egui::pos2(views_rect.right() + gap, area.top()), egui::pos2(area.right(), body_bottom));
            let strip_rect = egui::Rect::from_min_max(egui::pos2(area.left(), body_bottom + gap), egui::pos2(area.right(), body_bottom + gap + strip_h));
            let status_rect = egui::Rect::from_min_max(egui::pos2(area.left(), strip_rect.bottom()), egui::pos2(area.right(), strip_rect.bottom() + status_h));
            self.views(&mut part(ui, views_rect), roots);
            {
                let mut c = part(ui, panel_rect);
                egui::ScrollArea::vertical().id_salt("spline_panel").auto_shrink([false, false]).show(&mut c, |ui| {
                    ui.set_width(panel_w - 14.0);
                    panel::panel(self, ui, roots, actions);
                });
            }
            ui.painter().hline(area.x_range(), body_bottom + gap * 0.5, egui::Stroke::new(1.0, pal().separator));
            strip::strip(self, &mut part(ui, strip_rect), roots);
            part(ui, status_rect).label(RichText::new(&self.status).small().color(pal().text_dim));
            ui.allocate_rect(egui::Rect::from_min_max(area.min, status_rect.max), egui::Sense::hover());
            self.prompt(ui, roots, actions);
        });
        if let Some(r) = &shown {
            let over = ctx.pointer_hover_pos().is_some_and(|p| r.response.rect.contains(p));
            self.takes_keys = over || ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input();
        }
        self.settle(ctx);
        if !open {
            self.open = false;
            self.drag = None;
        }
    }

    /// The editor's keys, while the pointer is over the window and no field is typed in.
    fn keys(&mut self, ui: &mut egui::Ui) {
        let over = ui.ctx().pointer_hover_pos().is_some_and(|p| ui.max_rect().contains(p) || ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
        if !over || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (cmd, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: egui::Key| ui.input(|i| i.key_pressed(k));
        if cmd && pressed(egui::Key::Z) && !shift {
            self.undo();
        } else if cmd && (pressed(egui::Key::Y) || (pressed(egui::Key::Z) && shift)) {
            self.redo();
        } else if cmd && pressed(egui::Key::D) {
            self.duplicate(false);
        } else if cmd && pressed(egui::Key::A) {
            self.sel = edit::select_all(&self.doc, self.mode == Mode::Faces);
        } else if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            self.delete();
        } else if pressed(egui::Key::Escape) {
            self.sel.clear();
            self.drag = None;
        } else if !cmd && pressed(egui::Key::Num1) {
            self.set_mode(Mode::Verts);
        } else if !cmd && pressed(egui::Key::Num2) {
            self.set_mode(Mode::Faces);
        } else if !cmd && pressed(egui::Key::W) {
            self.tool = Tool::Move;
        } else if !cmd && pressed(egui::Key::E) {
            self.tool = Tool::Rotate;
        } else if !cmd && pressed(egui::Key::R) {
            self.tool = Tool::Scale;
        } else if !cmd && pressed(egui::Key::F) {
            self.v2.fitted = false;
            self.v3.fitted = false;
        } else if !cmd && pressed(egui::Key::M) {
            self.mirror_in_place();
        } else if !cmd && pressed(egui::Key::L) {
            self.sel = edit::select_strips(&self.doc, &self.sel);
            self.mode = Mode::Faces;
        }
    }

    /// Switch what a click picks, keeping what was picked (corners become the faces between
    /// them, faces their corners).
    pub(crate) fn set_mode(&mut self, m: Mode) {
        if m == self.mode {
            return;
        }
        let mut sel = Selection::new();
        for it in &self.sel {
            match (*it, m) {
                (Item::Face(p, i), Mode::Verts) => {
                    sel.insert(Item::Vert(p, i));
                    sel.insert(Item::Vert(p, i + 1));
                }
                (Item::Vert(..), Mode::Faces) => {}
                (it, _) => {
                    sel.insert(it);
                }
            }
        }
        if m == Mode::Faces {
            sel.extend(edit::faces(&self.doc, &self.sel).into_iter().map(|(p, i)| Item::Face(p, i)));
        }
        self.sel = sel;
        self.mode = m;
    }

    pub(crate) fn delete(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        edit::delete(&mut self.doc, &self.sel, self.join);
        self.sel.clear();
    }

    /// A copy beside the selection (to its right), or mirrored to the other side of the
    /// spline's middle.
    pub(crate) fn duplicate(&mut self, mirrored: bool) {
        if self.sel.is_empty() {
            return;
        }
        let dx = edit::width_of(&self.doc, &self.sel);
        let new = edit::duplicate(&mut self.doc, &self.sel, dx, mirrored);
        if !new.is_empty() {
            self.sel = new;
            if self.mode == Mode::Verts && self.sel.iter().any(|i| matches!(i, Item::Face(..))) {
                self.mode = Mode::Faces;
            }
        }
    }

    pub(crate) fn mirror_in_place(&mut self) {
        let hs = edit::handles(&self.doc, &self.sel, self.join);
        if let Some(c) = edit::centre(&self.doc, &hs) {
            edit::mirror(&mut self.doc, &hs, c.0, false);
        }
    }

    /// The texture the panel shows: that of the first selected face, else the one chosen.
    pub(crate) fn current_tex(&self) -> Option<usize> {
        let from_sel = self.sel.iter().find_map(|i| match *i {
            Item::Face(p, _) | Item::Vert(p, _) => self.doc.profiles.get(p).map(|p| p.tex),
            _ => None,
        });
        from_sel.or(Some(self.active_tex)).filter(|t| *t < self.doc.textures.len())
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>, selected: Option<&str>, actions: &mut Vec<Action>) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(icons::labelled(Icon::NewFile, tr("New", "Новый"))).on_hover_text(tr("Start a new spline: one face 3 m wide with a lane", "Начать новый сплайн: одна грань 3 м шириной с полосой")).clicked() {
                self.ask(Pending::New);
            }
            if ui.button(icons::labelled(Icon::Open, tr("Open…", "Открыть…"))).on_hover_text(tr("Open a .sli file", "Открыть файл .sli")).clicked() {
                let mut d = rfd::FileDialog::new().add_filter("OMSI spline", &["sli"]);
                if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).or_else(|| roots.map(|r| r.omsi.join("Splines"))) {
                    d = d.set_directory(dir);
                }
                if let Some(p) = d.pick_file() {
                    self.ask(Pending::Open(p));
                }
            }
            if let Some(rel) = selected {
                let r = ui.button(icons::labelled(Icon::Road, tr("Selected road", "Выбранная дорога")));
                if r.on_hover_text(format!("{} {rel}", tr("Open the spline selected on the map:", "Открыть сплайн, выбранный на карте:"))).clicked() {
                    self.open_rel(rel, roots);
                }
            }
            if self.siblings.len() > 1 {
                let cur = self.path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let mut pick = None;
                egui::ComboBox::from_id_salt("spline_siblings")
                    .selected_text(RichText::new(&cur).small())
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            for p in &self.siblings {
                                let n = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                                if ui.selectable_label(n == cur, n).clicked() {
                                    pick = Some(p.clone());
                                }
                            }
                        });
                    })
                    .response
                    .on_hover_text(tr("The other splines of this folder: pick one to open it", "Другие сплайны этой папки: выберите, чтобы открыть"));
                if let Some(p) = pick {
                    self.ask(Pending::Open(p));
                }
            }
            let save = ui.button(icons::labelled(Icon::Save, tr("Save", "Сохранить")));
            if save.on_hover_text(tr("Save the .sli (Ctrl+S). A spline of the OMSI 2 installation is saved into the content folder, at the same place", "Сохранить .sli (Ctrl+S). Сплайн из установки OMSI 2 сохраняется в папку контента, по тому же пути")).clicked() {
                self.save(roots, actions);
            }
            if ui.button(tr("Save as…", "Сохранить как…")).on_hover_text(tr("Save the .sli under another name", "Сохранить .sli под другим именем")).clicked() {
                self.save_as(roots, actions);
            }
            let r = ui.button(icons::labelled(Icon::Road, tr("Use on map", "Уложить на карту")));
            if r.on_hover_text(tr("Save, then lay this road on the map with the Roads tool", "Сохранить и укладывать эту дорогу инструментом «Дороги»")).clicked() && self.save(roots, actions) && let Some(p) = &self.path {
                actions.push(Action::SplineUseOnMap(p.clone()));
            }
            if ui.button(icons::labelled(Icon::Merge, tr("Insert .sli…", "Вставить .sli…"))).on_hover_text(tr("Bring another spline's faces, textures and lanes in, beside this one on the right", "Добавить грани, текстуры и полосы другого сплайна справа от этого")).clicked() {
                let mut d = rfd::FileDialog::new().add_filter("OMSI spline", &["sli"]);
                if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
                    d = d.set_directory(dir);
                }
                if let Some(bytes) = d.pick_file().and_then(|p| std::fs::read(p).ok()) {
                    let other = Sli::from_bytes(&bytes);
                    self.sel = edit::merge(&mut self.doc, &other);
                    self.mode = Mode::Faces;
                }
            }
            ui.separator();
            if ui.add_enabled(!self.undo.is_empty() || self.committed.doc != self.doc, egui::Button::new(Icon::Undo.text(17.0))).on_hover_text(tr("Undo (Ctrl+Z)", "Отменить (Ctrl+Z)")).clicked() {
                self.undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(Icon::Redo.text(17.0))).on_hover_text(tr("Redo (Ctrl+Y)", "Повторить (Ctrl+Y)")).clicked() {
                self.redo();
            }
            ui.separator();
            for (v, label, hint) in [
                (Views::Both, tr("2D + 3D", "2D + 3D"), tr("The cross-section and the road in 3D side by side", "Сечение и дорога в 3D рядом")),
                (Views::Flat, "2D", tr("Only the cross-section", "Только сечение")),
                (Views::Solid, "3D", tr("Only the road in 3D", "Только дорога в 3D")),
                (Views::Text, tr("Text", "Текст"), tr("The file's text, to read or edit by hand", "Текст файла, прочитать или править вручную")),
            ] {
                if ui.selectable_label(self.views == v, label).on_hover_text(hint).clicked() {
                    if v == Views::Text {
                        self.text = self.doc.to_text();
                        self.text_error = None;
                    }
                    self.views = v;
                }
            }
            ui.separator();
            let r = ui.selectable_label(self.maximised, Icon::Fit.text(17.0));
            if r.on_hover_text(if self.maximised { tr("Back to a window", "Вернуть окно") } else { tr("Fill the screen", "Во весь экран") }).clicked() {
                self.maximised = !self.maximised;
            }
        });
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) && self.takes_keys_now(ui) {
            self.save(roots, actions);
        }
    }

    fn takes_keys_now(&self, ui: &egui::Ui) -> bool {
        ui.ctx().pointer_hover_pos().is_some_and(|p| ui.ctx().layer_id_at(p) == Some(ui.layer_id()))
    }

    fn views(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>) {
        let size = ui.available_size();
        match self.views {
            Views::Both => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let w = (size.x - 6.0) * 0.5;
                    view2d::show(self, ui, Vec2::new(w, size.y));
                    view3d::show(self, ui, Vec2::new(w, size.y), roots);
                });
            }
            Views::Flat => view2d::show(self, ui, size),
            Views::Solid => view3d::show(self, ui, size, roots),
            Views::Text => self.text_view(ui, size),
        }
    }

    fn text_view(&mut self, ui: &mut egui::Ui, size: Vec2) {
        ui.horizontal(|ui| {
            if ui.button(icons::labelled(Icon::Check, tr("Apply", "Применить"))).on_hover_text(tr("Read the text as the spline (one step of the history)", "Прочитать текст как сплайн (один шаг истории)")).clicked() {
                let s = Sli::parse(&self.text);
                if s.profiles.is_empty() && s.paths.is_empty() && s.textures.is_empty() {
                    self.text_error = Some(tr("The text has no [texture], [profile] or [path]", "В тексте нет [texture], [profile] или [path]").to_string());
                } else {
                    let enc = self.doc.encoding;
                    self.doc = s;
                    self.doc.encoding = enc;
                    self.sel = edit::valid(&self.doc, &self.sel);
                    self.text_error = None;
                }
            }
            if ui.button(icons::labelled(Icon::Refresh, tr("Reload", "Обновить"))).on_hover_text(tr("Show the text as the spline is now", "Показать текст сплайна как он сейчас")).clicked() {
                self.text = self.doc.to_text();
                self.text_error = None;
            }
            if let Some(e) = &self.text_error {
                ui.label(RichText::new(e).color(pal().error));
            }
        });
        egui::ScrollArea::vertical().max_height(size.y - 30.0).show(ui, |ui| {
            ui.add_sized(Vec2::new(size.x, (size.y - 34.0).max(100.0)), egui::TextEdit::multiline(&mut self.text).code_editor().desired_width(size.x));
        });
    }

    /// The question asked when there are changes not saved.
    fn prompt(&mut self, ui: &mut egui::Ui, roots: Option<&Roots>, actions: &mut Vec<Action>) {
        let Some(p) = self.pending.clone() else { return };
        let mut answer: Option<bool> = None;
        let mut cancel = false;
        egui::Window::new(tr("Changes not saved", "Изменения не сохранены"))
            .id(egui::Id::new("spline_editor_prompt"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                ui.label(tr("This spline has changes that are not saved.", "В этом сплайне есть несохранённые изменения."));
                ui.horizontal(|ui| {
                    if ui.button(icons::labelled(Icon::Save, tr("Save", "Сохранить"))).on_hover_text(tr("Save them, then go on", "Сохранить их и продолжить")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(tr("Discard", "Не сохранять")).on_hover_text(tr("Drop the changes and go on", "Отбросить изменения и продолжить")).clicked() {
                        answer = Some(false);
                    }
                    if ui.button(tr("Cancel", "Отмена")).on_hover_text(tr("Stay with this spline", "Остаться в этом сплайне")).clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.pending = None;
        } else if let Some(save) = answer {
            self.pending = None;
            if !save || self.save(roots, actions) {
                self.run(p);
            }
        }
    }
}

/// A part of the window laid into `r`, drawn only there.
fn part(ui: &mut egui::Ui, r: egui::Rect) -> egui::Ui {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
    c.set_clip_rect(r.intersect(ui.clip_rect()));
    c
}

fn same_file(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    c(a) == c(b)
}

/// The `.sli` files of a folder, by name.
fn sibling_slis(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sli"))).collect()).unwrap_or_default();
    v.sort_by_key(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()));
    v
}

/// Where a file of the OMSI 2 installation is written: the same place in the content
/// folder.
pub(crate) fn writable(path: &Path, roots: Option<&Roots>) -> PathBuf {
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
