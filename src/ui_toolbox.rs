//! The toolbox: the presets kept in `<content>/openMapper/presets` (see `presets`) by
//! category with their pictures, searched, starred and the last used first, and the shapes
//! openMapper makes. A preset is picked to put down as often as clicked, or dragged onto the
//! map to put down there once. "Save as preset…" keeps the selection as a new one or as a new
//! version of one; a preset is renamed, put into another category, shared as one file and
//! taken in from one here.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Vec2};
use glam::DVec2;

use crate::assets::Assets;
use crate::editor::preset_tool::Placing;
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::library::Library;
use crate::presets::{self, thumb, Listed, Marks, Meta};
use crate::theme::pal;
use crate::ui::Action;

/// "Save as preset…": what the selection was when it opened, and what is typed.
struct SaveForm {
    name: String,
    category: String,
    tags: String,
    description: String,
    tile: omsi_map::Tile,
    entries: Vec<(i64, String)>,
    /// The picture: drawn from the plan once the models are read, or taken of the view.
    picture: Option<image::RgbaImage>,
    tex: Option<egui::TextureHandle>,
    from_view: bool,
    /// The preset this is a new version of (its folder); else a new one.
    update: Option<PathBuf>,
    /// Frames the plan's picture has waited for models to be read.
    waited: u32,
    shown: bool,
}

/// A preset's name, category, tags and description being changed.
struct EditForm {
    dir: PathBuf,
    meta: Meta,
    tags: String,
}

#[derive(Default)]
pub struct Toolbox {
    pub open: bool,
    list: Option<Vec<Listed>>,
    marks: Option<Marks>,
    search: String,
    pics: HashMap<String, Option<egui::TextureHandle>>,
    save: Option<SaveForm>,
    edit: Option<EditForm>,
    /// A preset to delete, once the user says so: (folder, name).
    delete: Option<(PathBuf, String)>,
    /// The preset dragged out of the toolbox.
    dragging: Option<String>,
    /// A picture of the view is to be taken for the preset being saved (the windows and the
    /// selection's tint kept out of it for that frame).
    want_view: bool,
    hidden_selection: Option<Vec<crate::doc::Sel>>,
    /// The groups of earlier versions were looked for (once a run).
    adopted: bool,
    last_category: String,
    /// The presets' folder, when not the content folder's (tests).
    root: Option<PathBuf>,
    /// `OPENMAPPER_TOOLBOX`'s steps still to run, and the cursor it holds where a preset is
    /// put down (checks without a person at the screen).
    script: Option<Vec<String>>,
    pin: Option<DVec2>,
    auto_save: bool,
}

/// The categories offered while none of the user's own exist.
fn default_categories() -> [&'static str; 8] {
    [tr("Stops", "Остановки"), tr("Junctions", "Перекрёстки"), tr("Crossings", "Переходы"), tr("Streets", "Улицы"), tr("Rail", "Рельсы"), tr("Buildings", "Здания"), tr("Nature", "Природа"), tr("Street furniture", "Уличное оборудование")]
}

/// Open "Save as preset…" for what is selected in the view (the view's right-click menu
/// calls this too). A toast says so when nothing is selected.
pub fn save_selection_dialog(st: &mut crate::ui::UiState, ed: &mut Editor, lib: &Library) {
    st.groups.save_selection(ed, lib, None);
}

/// What a file looks like in a preset's picture, read from the catalogue and the models;
/// `None` while a model is still being read.
fn look_of(assets: &mut Assets, lib: &Library, f: &str, spline: bool) -> Option<thumb::Look> {
    let a = lib.find(f);
    let category = a.map(|a| a.category);
    if spline {
        return Some(thumb::Look { category, half_width: a.map(|a| a.half_width as f64).filter(|w| *w > 0.0).unwrap_or(3.0), outline: None });
    }
    match assets.object(f) {
        Some(m) => Some(thumb::Look { category, half_width: 0.0, outline: Some((DVec2::new(m.lo.x as f64, m.lo.y as f64), DVec2::new(m.hi.x as f64, m.hi.y as f64))) }),
        None if assets.object_failed(f) || a.is_none() => Some(thumb::Look { category, ..Default::default() }),
        None => None,
    }
}

/// The picture of a tile, once every model in it is read (`force`: with what is read so far).
fn picture_of(assets: &mut Assets, lib: &Library, t: &omsi_map::Tile, force: bool) -> Option<image::RgbaImage> {
    let mut looks: HashMap<(String, bool), thumb::Look> = HashMap::new();
    let mut ready = true;
    for (f, spline) in t.splines.iter().filter(|s| !s.deleted).map(|s| (&s.file, true)).chain(t.objects.iter().map(|o| (&o.file, false))) {
        let key = (f.to_lowercase(), spline);
        if looks.contains_key(&key) {
            continue;
        }
        match look_of(assets, lib, f, spline) {
            Some(l) => {
                looks.insert(key, l);
            }
            None => ready = false,
        }
    }
    if !ready && !force {
        return None;
    }
    Some(thumb::draw(t, &|f, spline| looks.get(&(f.to_lowercase(), spline)).copied().unwrap_or_default()))
}

fn texture(ctx: &egui::Context, name: String, img: &image::RgbaImage) -> egui::TextureHandle {
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

impl Toolbox {
    fn root(&self) -> PathBuf {
        self.root.clone().unwrap_or_else(presets::root)
    }

    /// The preset is being dragged onto the map (the view follows the pointer meanwhile).
    pub fn dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// A picture of the view is wanted this frame.
    pub fn wants_view(&self) -> bool {
        self.want_view && self.save.is_some()
    }

    /// The window's picture taken: the view's part of it (`crop`: x, y, width, height in
    /// pixels) becomes the picture of the preset being saved.
    pub fn take_view(&mut self, img: image::RgbaImage, crop: [u32; 4]) {
        self.want_view = false;
        let (w, h) = (crop[2].min(img.width().saturating_sub(crop[0])), crop[3].min(img.height().saturating_sub(crop[1])));
        let Some(f) = self.save.as_mut() else { return };
        if w < 16 || h < 16 {
            return;
        }
        let view = image::imageops::crop_imm(&img, crop[0], crop[1], w, h).to_image();
        let png = thumb::from_view(&view);
        if let Ok(pic) = image::load_from_memory(&png) {
            f.picture = Some(pic.to_rgba8());
            f.tex = None;
            f.from_view = true;
        }
    }

    /// Each frame, with the models at hand: the plan's picture of the preset being saved, and
    /// the groups of earlier versions made presets (once).
    pub fn frame(&mut self, assets: &mut Assets, lib: &Library) {
        if !self.adopted && !lib.scanning {
            self.adopted = true;
            let old = crate::install::content_dir().join("openMapper").join("groups");
            if old.is_dir() {
                let n = presets::adopt_groups(&old, &self.root(), tr("Groups", "Группы"), |t| picture_of(assets, lib, t, true).map(|i| thumb::png(&i)));
                if n > 0 {
                    log::info!("{n} kept groups made presets");
                    self.list = None;
                }
            }
        }
        if let Some(f) = self.save.as_mut().filter(|f| f.picture.is_none() && !f.from_view) {
            f.waited += 1;
            if let Some(img) = picture_of(assets, lib, &f.tile, f.waited > 120) {
                f.picture = Some(img);
                f.tex = None;
            }
        }
    }

    /// Open the save form for the selection; `update`: as a new version of that preset.
    pub fn save_selection(&mut self, ed: &mut Editor, lib: &Library, update: Option<(PathBuf, Meta)>) {
        let sels = ed.selection();
        let Some(doc) = ed.doc.as_ref() else { return };
        let clip = crate::clipboard::copy(doc, &sels, |f| lib.find(f).map(|a| a.abs_height).unwrap_or(false));
        if clip.is_empty() {
            ed.toast(tr("Select what to keep as a preset in the view first", "Сначала выделите в окне вида то, что сохранить как пресет"));
            return;
        }
        let mut tile = clip.to_tile();
        presets::place::own_links_only(&mut tile);
        // (a group of the map gives its name)
        let group = sels.first().and_then(|s| crate::mapgroups::group_of(ed.groups(), crate::mapgroups::id_of(*s))).map(|g| ed.groups()[g].name.clone());
        let (name, category, tags, description) = match &update {
            Some((_, m)) => (m.name.clone(), m.category.clone(), m.tags.join(", "), m.description.clone()),
            None => (group.unwrap_or_default(), self.guess_category(&tile, lib), String::new(), String::new()),
        };
        self.save = Some(SaveForm { name, category, tags, description, tile, entries: clip.entries(), picture: None, tex: None, from_view: false, update: update.map(|u| u.0), waited: 0, shown: false });
    }

    /// The category last saved into, else one by what the selection holds.
    fn guess_category(&self, t: &omsi_map::Tile, lib: &Library) -> String {
        use crate::library::Category;
        if !self.last_category.is_empty() {
            return self.last_category.clone();
        }
        let cats: Vec<Category> = t.objects.iter().filter_map(|o| lib.find(&o.file).map(|a| a.category)).collect();
        let c = if cats.contains(&Category::Stops) {
            tr("Stops", "Остановки")
        } else if cats.contains(&Category::Junctions) {
            tr("Junctions", "Перекрёстки")
        } else if t.objects.is_empty() && !t.splines.is_empty() {
            tr("Streets", "Улицы")
        } else if !cats.is_empty() && cats.iter().all(|c| *c == Category::Trees) {
            tr("Nature", "Природа")
        } else {
            tr("Buildings", "Здания")
        };
        c.to_string()
    }

    fn reread(&mut self) {
        self.list = None;
        self.pics.clear();
    }

    fn marks(&mut self) -> &mut Marks {
        let root = self.root();
        self.marks.get_or_insert_with(|| Marks::load(&root))
    }

    fn save_marks(&mut self, ed: &mut Editor) {
        let m = self.marks().clone();
        if let Err(e) = m.save(&self.root()) {
            ed.error(format!("toolbox.json: {e}"));
        }
    }

    /// A preset's picture, read once from its folder.
    fn pic(&mut self, ctx: &egui::Context, p: &Listed) -> Option<egui::TextureHandle> {
        self.pics
            .entry(p.id.clone())
            .or_insert_with(|| {
                let bytes = std::fs::read(p.dir.join("thumb.png")).ok()?;
                let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
                Some(texture(ctx, format!("preset {}", p.id), &img))
            })
            .clone()
    }

    /// Pick a preset to put down (`once`: dropped from the toolbox, put down once).
    fn pick(&mut self, p: &Listed, ed: &mut Editor, lib: &Library, once: bool) {
        match presets::read_content(&p.dir) {
            Ok(tile) => {
                // (while the catalogue is still read nothing can be said to be missing)
                let missing = if lib.scanning { Vec::new() } else { presets::missing(&p.meta.files, |f| lib.find(f).is_some()) };
                let mut placing = Placing::new(&p.id, p.meta.clone(), tile, missing);
                placing.once = once;
                ed.start_placing(placing);
                self.marks().used(&p.id);
                self.save_marks(ed);
            }
            Err(e) => ed.error(format!("{}: {e}", p.dir.display())),
        }
    }

    /// `OPENMAPPER_TOOLBOX=save:x,y,r:Name;place:Name:x,y[,turn][;click]`: what is within r m
    /// of (x, y) saved as a preset (in the category "Checks"; `form:` only opens the form for
    /// it), a preset picked and its ghost
    /// held at a point, turned, and put down there. One step a frame, each once its turn
    /// comes (a save waits for its picture).
    fn run_script(&mut self, ed: &mut Editor, lib: &Library) {
        if self.script.is_none() {
            self.script = Some(std::env::var("OPENMAPPER_TOOLBOX").map(|s| s.split(';').map(str::to_string).collect()).unwrap_or_default());
        }
        if let (Some(p), Some(doc)) = (self.pin, ed.doc.as_ref()) {
            ed.cursor = Some(glam::DVec3::new(p.x, p.y, doc.ground(p)));
            ed.cursor_in_view = true;
        }
        if ed.doc.is_none() || self.save.is_some() || self.script.as_ref().is_none_or(|s| s.is_empty()) {
            return;
        }
        let step = self.script.as_mut().unwrap().remove(0);
        let nums = |s: &str| s.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>();
        let parts: Vec<&str> = step.splitn(3, ':').collect();
        match parts.as_slice() {
            [kind @ ("save" | "form"), at, name] => {
                let v = nums(at);
                let (Some(doc), [x, y, r]) = (ed.doc.as_ref(), v.as_slice()) else { return };
                let c = DVec2::new(*x, *y);
                let sels: Vec<crate::doc::Sel> = doc
                    .tiles
                    .iter()
                    .flat_map(|(k, t)| {
                        let org = crate::doc::tile_origin(*k);
                        let near = move |p: [f64; 3]| (org + DVec2::new(p[0], p[1]) - c).length() <= *r;
                        t.tile.objects.iter().filter(move |o| near(o.pos)).map(move |o| crate::doc::Sel::Object(*k, o.id)).chain(t.tile.splines.iter().filter(move |s| !s.deleted && near(s.pos)).map(move |s| crate::doc::Sel::Spline(*k, s.id)))
                    })
                    .collect();
                ed.set_selection(sels);
                self.save_selection(ed, lib, None);
                if let Some(f) = self.save.as_mut() {
                    f.name = name.to_string();
                    f.category = "Checks".into();
                    self.auto_save = *kind == "save";
                }
            }
            ["place", name, at] => {
                let list = presets::list(&self.root());
                if let Some(p) = list.iter().find(|p| p.meta.name == *name) {
                    self.pick(p, ed, lib, false);
                }
                let v = nums(at);
                if v.len() >= 2 {
                    self.pin = Some(DVec2::new(v[0], v[1]));
                }
                if let (Some(t), Some(p)) = (v.get(2), ed.placing.as_mut()) {
                    p.turn = *t;
                }
            }
            ["click"] => ed.drop_preset(lib),
            _ => {}
        }
    }

    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor, lib: &Library, actions: &mut Vec<Action>) {
        self.run_script(ed, lib);
        if self.auto_save && self.save.as_ref().is_some_and(|f| f.picture.is_some()) {
            self.auto_save = false;
            self.finish_save(ed);
        }
        if let Some(s) = self.hidden_selection.take() {
            if !self.want_view {
                ed.set_selection(s);
            } else {
                self.hidden_selection = Some(s);
            }
        }
        // (the picture of the view is taken with nothing of the toolbox over it, and nothing
        // tinted as selected)
        if self.wants_view() {
            if self.hidden_selection.is_none() {
                self.hidden_selection = Some(ed.selection());
                ed.set_selection(Vec::new());
            }
            return;
        }
        self.save_window(ctx, ed, lib);
        self.edit_window(ctx, ed);
        self.delete_window(ctx, ed);
        self.drop_dragged(ctx, ed, lib);
        if !self.open {
            return;
        }
        if self.list.is_none() {
            let list = presets::list(&self.root());
            let ids: Vec<&str> = list.iter().map(|p| p.id.as_str()).collect();
            let m = self.marks();
            let before = m.clone();
            m.keep_only(&ids);
            if *m != before {
                self.save_marks(ed);
            }
            self.list = Some(list);
        }
        let mut open = self.open;
        egui::Window::new(icons::labelled(Icon::Inventory, tr("Toolbox", "Инструментарий"))).id(egui::Id::new("toolbox")).open(&mut open).default_pos([330.0, 110.0]).default_size([330.0, 520.0]).resizable(true).show(ctx, |ui| {
            self.body(ui, ed, lib, actions);
        });
        self.open = open;
    }

    fn body(&mut self, ui: &mut egui::Ui, ed: &mut Editor, lib: &Library, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            let n = ed.selection().len();
            if ui.add_enabled(n > 0 && ed.doc.is_some(), egui::Button::new(icons::labelled(Icon::Add, tr("Save as preset…", "Сохранить как пресет…")))).on_hover_text(tr("Keep what is selected in the view as a preset: objects, roads with their links, crossings, signals and paths", "Сохранить выделенное в окне вида как пресет: объекты, дороги с их связями, переходы, светофоры и пути")).on_disabled_hover_text(tr("Select what to keep in the view first", "Сначала выделите в окне вида то, что сохранить")).clicked() {
                self.save_selection(ed, lib, None);
            }
            let import = icons::button(ui, Icon::Import, tr("Take in presets shared as .ompreset files", "Взять пресеты из файлов .ompreset")).clicked();
            let files = if import { rfd::FileDialog::new().add_filter(tr("openMapper preset", "Пресет openMapper"), &[presets::EXT]).pick_files() } else { None };
            if let Some(files) = files {
                let mut n = 0;
                for f in files {
                    match presets::import(&f, &self.root()) {
                        Ok(_) => n += 1,
                        Err(e) => ed.error(format!("{}: {e}", f.display())),
                    }
                }
                if n > 0 {
                    ed.toast(format!("{} {n}", tr("Presets taken in:", "Пресетов добавлено:")));
                }
                self.reread();
            }
            if icons::button(ui, Icon::Refresh, tr("Read the presets folder again", "Перечитать папку пресетов")).clicked() {
                self.reread();
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tr("Search by name, category or tag", "Поиск по названию, категории или метке")).desired_width(f32::INFINITY));
        self.placing_banner(ui, ed);
        ui.add_space(4.0);
        let list = self.list.clone().unwrap_or_default();
        let q = self.search.trim().to_string();
        let shown: Vec<&Listed> = list.iter().filter(|p| q.is_empty() || p.meta.matches(&q)).collect();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if list.is_empty() {
                ui.label(RichText::new(tr("No presets yet: select things in the view (a stop with its shelter, a crossing with its lights) and save them as a preset.", "Пресетов пока нет: выделите что-нибудь в окне вида (остановку с павильоном, перекрёсток со светофорами) и сохраните как пресет.")).color(pal().text_dim));
            } else if shown.is_empty() {
                ui.label(RichText::new(tr("Nothing found", "Ничего не найдено")).color(pal().text_dim));
            }
            let marks = self.marks().clone();
            if q.is_empty() {
                let favs: Vec<&Listed> = marks.favourites.iter().filter_map(|id| list.iter().find(|p| &p.id == id)).collect();
                if !favs.is_empty() {
                    self.section(ui, ed, lib, Icon::Star, tr("Favourites", "Избранное"), "fav", &favs, &marks);
                }
                let recent: Vec<&Listed> = marks.recent.iter().filter_map(|id| list.iter().find(|p| &p.id == id)).collect();
                if !recent.is_empty() {
                    self.section(ui, ed, lib, Icon::History, tr("Recently used", "Недавние"), "recent", &recent, &marks);
                }
            }
            // by category, in the order the list has them
            let mut cats: Vec<String> = Vec::new();
            for p in &shown {
                if !cats.contains(&p.meta.category) {
                    cats.push(p.meta.category.clone());
                }
            }
            for c in cats {
                let these: Vec<&Listed> = shown.iter().copied().filter(|p| p.meta.category == c).collect();
                let title = if c.is_empty() { tr("Other", "Прочее").to_string() } else { c.clone() };
                self.section(ui, ed, lib, Icon::Folder, &format!("{title}  ({})", these.len()), &format!("cat {c}"), &these, &marks);
            }
            ui.add_space(6.0);
            egui::CollapsingHeader::new(icons::heading(Icon::Shapes, tr("Shapes", "Фигуры"))).id_salt("toolbox shapes").default_open(false).show(ui, |ui| {
                ui.label(RichText::new(tr("Made by openMapper as objects of the map, to change after", "Создаются openMapper как объекты карты, их можно менять потом")).small().color(pal().text_dim));
                crate::ui_mesh::primitives_grid(ui, actions);
                crate::ui_shape::makers(ui, actions);
            });
        });
    }

    /// What is being put down, what it lacks, and the way to stop.
    fn placing_banner(&mut self, ui: &mut egui::Ui, ed: &mut Editor) {
        if ed.placing.is_none() {
            return;
        }
        egui::Frame::new().fill(pal().field).stroke(egui::Stroke::new(1.0, pal().accent)).inner_margin(egui::Margin::same(6)).corner_radius(CornerRadius::same(4)).show(ui, |ui| {
            let Some(p) = ed.placing.as_ref() else { return };
            let what = format!("{} «{}» · {:.0}°", tr("Putting down", "Ставится"), p.meta.name, p.turn);
            ui.horizontal(|ui| {
                ui.label(icons::labelled(Icon::Paste, &what));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::small(ui, Icon::Close, tr("Stop putting it down (Esc)", "Больше не ставить (Esc)")).clicked() {
                        ed.placing = None;
                    }
                });
            });
            let Some(p) = ed.placing.as_mut() else { return };
            ui.label(RichText::new(tr("Click in the view to put it down. R / Shift+R or Ctrl+wheel turn it; a free road end it comes near catches it (Shift: put it freely)", "Кликните в окне вида, чтобы поставить. R / Shift+R или Ctrl+колесо поворачивают; свободный конец дороги рядом притягивает его (Shift: ставить свободно)")).small().color(pal().text_dim));
            if !p.missing.is_empty() {
                ui.label(RichText::new(format!("{} {}", tr("Missing on this install:", "Нет в этой установке:"), p.missing.len())).color(pal().warn));
                egui::ScrollArea::vertical().id_salt("missing").max_height(90.0).show(ui, |ui| {
                    for f in &p.missing {
                        ui.label(RichText::new(f).small().monospace());
                    }
                });
                ui.checkbox(&mut p.leave_out_missing, tr("Leave out what uses them", "Не ставить то, что их использует")).on_hover_text(tr("Otherwise they go into the map all the same, shown as markers, and appear once the files are installed", "Иначе они попадут на карту всё равно, показанные маркерами, и появятся, когда файлы будут установлены"));
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn section(&mut self, ui: &mut egui::Ui, ed: &mut Editor, lib: &Library, icon: Icon, title: &str, salt: &str, items: &[&Listed], marks: &Marks) {
        egui::CollapsingHeader::new(icons::heading(icon, title)).id_salt(("toolbox", salt)).default_open(true).show(ui, |ui| {
            let cell = Vec2::new(92.0, 112.0);
            let per_row = ((ui.available_width() / cell.x).floor() as usize).max(1);
            for row in items.chunks(per_row) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for p in row {
                        self.cell(ui, ed, lib, p, cell, marks.favourites.contains(&p.id));
                    }
                });
            }
        });
    }

    fn cell(&mut self, ui: &mut egui::Ui, ed: &mut Editor, lib: &Library, p: &Listed, cell: Vec2, fav: bool) {
        let (rect, resp) = ui.allocate_exact_size(cell, Sense::click_and_drag());
        let on = ed.placing.as_ref().is_some_and(|x| x.id == p.id);
        let bg = if on { pal().selection } else if resp.hovered() { pal().hover } else { pal().field };
        ui.painter().rect_filled(rect.shrink(2.0), CornerRadius::same(4), bg);
        let img = Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::splat(cell.x - 12.0));
        match self.pic(ui.ctx(), p) {
            Some(t) => {
                ui.painter().image(t.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => icons::paint(ui.painter(), Icon::Inventory, img.center(), 28.0, pal().text_off),
        }
        if fav {
            icons::paint(ui.painter(), Icon::Star, img.right_top() + Vec2::new(-9.0, 9.0), 14.0, pal().accent);
        }
        let missing = if lib.scanning { 0 } else { presets::missing(&p.meta.files, |f| lib.find(f).is_some()).len() };
        if missing > 0 {
            icons::paint(ui.painter(), Icon::Warning, img.left_top() + Vec2::new(9.0, 9.0), 14.0, pal().warn);
        }
        let text_rect = Rect::from_min_max(Pos2::new(rect.left() + 4.0, img.bottom() + 2.0), rect.right_bottom() - Vec2::new(4.0, 2.0));
        let galley = ui.painter().layout(p.meta.name.clone(), egui::FontId::proportional(11.0), pal().row_text(on), text_rect.width());
        ui.painter().with_clip_rect(text_rect).galley(text_rect.min, galley, pal().row_text(on));
        let mut tip = format!("{}\n{}", p.meta.name, if p.meta.category.is_empty() { tr("Other", "Прочее") } else { &p.meta.category });
        if !p.meta.tags.is_empty() {
            tip += &format!("\n{} {}", tr("Tags:", "Метки:"), p.meta.tags.join(", "));
        }
        if !p.meta.description.is_empty() {
            tip += &format!("\n{}", p.meta.description);
        }
        tip += &format!("\n{} {} · {} {} · {:.0} × {:.0} m", tr("objects:", "объектов:"), p.meta.objects, tr("splines:", "сплайнов:"), p.meta.splines, p.meta.size[0], p.meta.size[1]);
        if missing > 0 {
            tip += &format!("\n{} {missing}", tr("Files missing on this install:", "Файлов нет в этой установке:"));
        }
        tip += &format!("\n\n{}", tr("Click: put it down where you click. Drag onto the map: put it there. Right-click: more", "Клик: ставить, куда кликнете. Перетащить на карту: поставить туда. Правый клик: ещё"));
        let resp = resp.on_hover_text(tip);
        if resp.clicked() {
            if on {
                ed.placing = None;
            } else {
                self.pick(p, ed, lib, false);
            }
        }
        if resp.drag_started() && ed.doc.is_some() {
            self.pick(p, ed, lib, true);
            self.dragging = Some(p.id.clone());
        }
        resp.context_menu(|ui| {
            if ui.button(icons::labelled(Icon::Paste, tr("Put down", "Поставить"))).on_hover_text(tr("Click in the view to put it down, as often as wanted", "Кликайте в окне вида, чтобы ставить, сколько угодно раз")).clicked() {
                self.pick(p, ed, lib, false);
                ui.close();
            }
            if ui.button(icons::labelled(Icon::Star, if fav { tr("Not a favourite", "Убрать из избранного") } else { tr("Favourite", "В избранное") })).on_hover_text(tr("Favourites are listed first", "Избранное показывается первым")).clicked() {
                self.marks().toggle_favourite(&p.id);
                self.save_marks(ed);
                ui.close();
            }
            if ui.button(icons::labelled(Icon::Edit, tr("Rename, category, tags…", "Название, категория, метки…"))).on_hover_text(tr("Change its name, category, tags and description", "Изменить название, категорию, метки и описание")).clicked() {
                self.edit = Some(EditForm { dir: p.dir.clone(), meta: p.meta.clone(), tags: p.meta.tags.join(", ") });
                ui.close();
            }
            let n = ed.selection().len();
            if ui.add_enabled(n > 0, egui::Button::new(icons::labelled(Icon::Refresh, tr("Update from the selection…", "Обновить из выделения…")))).on_hover_text(tr("What is selected in the view becomes this preset's content (its name and category stay)", "Выделенное в окне вида становится содержимым этого пресета (название и категория остаются)")).on_disabled_hover_text(tr("Select what it should hold in the view first", "Сначала выделите в окне вида, что он должен содержать")).clicked() {
                self.save_selection(ed, lib, Some((p.dir.clone(), p.meta.clone())));
                ui.close();
            }
            if ui.button(icons::labelled(Icon::Share, tr("Export…", "Экспорт…"))).on_hover_text(tr("Save it as one .ompreset file to share", "Сохранить одним файлом .ompreset, чтобы поделиться")).clicked() {
                ui.close();
                let name = format!("{}.{}", presets::folder_name(&p.meta.name), presets::EXT);
                if let Some(out) = rfd::FileDialog::new().set_file_name(&name).add_filter(tr("openMapper preset", "Пресет openMapper"), &[presets::EXT]).save_file() {
                    match presets::export(&p.dir, &out) {
                        Ok(()) => ed.toast(format!("{} {}", tr("Preset saved:", "Пресет сохранён:"), out.display())),
                        Err(e) => ed.error(format!("{}: {e}", out.display())),
                    }
                }
            }
            ui.separator();
            if ui.button(icons::labelled(Icon::Delete, tr("Delete…", "Удалить…"))).on_hover_text(tr("Move it to openMapper's bin", "Переместить в корзину openMapper")).clicked() {
                self.delete = Some((p.dir.clone(), p.meta.name.clone()));
                ui.close();
            }
        });
    }

    /// A preset dragged out of the toolbox and let go: over the view it goes down where its
    /// ghost is, elsewhere it is not put down.
    fn drop_dragged(&mut self, ctx: &egui::Context, ed: &mut Editor, lib: &Library) {
        let Some(id) = self.dragging.clone() else { return };
        if ctx.input(|i| i.pointer.any_down()) {
            if let Some(p) = ctx.pointer_latest_pos() {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("preset drag")));
                let name = ed.placing.as_ref().map(|x| x.meta.name.clone()).unwrap_or(id);
                crate::theme::view_label(&painter, p + Vec2::new(14.0, 4.0), name, 13.0);
            }
            return;
        }
        self.dragging = None;
        if ed.cursor_in_view && ed.placing.as_ref().is_some_and(|p| p.once) {
            ed.drop_preset(lib);
        } else {
            ed.placing = None;
        }
    }

    fn save_window(&mut self, ctx: &egui::Context, ed: &mut Editor, lib: &Library) {
        let Some(f) = self.save.as_mut() else { return };
        let just_opened = !std::mem::replace(&mut f.shown, true);
        if let (None, Some(img)) = (&f.tex, &f.picture) {
            f.tex = Some(texture(ctx, "preset being saved".into(), img));
        }
        let mut cats: Vec<String> = self.list.iter().flatten().map(|p| p.meta.category.clone()).filter(|c| !c.is_empty()).collect();
        cats.extend(default_categories().iter().map(|c| c.to_string()));
        let mut seen = Vec::new();
        cats.retain(|c| {
            let k = c.to_lowercase();
            let new = !seen.contains(&k);
            seen.push(k);
            new
        });
        let mut open = true;
        let mut done = false;
        let mut view = false;
        let title = if f.update.is_some() { tr("Update preset", "Обновить пресет") } else { tr("Save as preset", "Сохранить как пресет") };
        egui::Window::new(icons::labelled(Icon::Inventory, title)).id(egui::Id::new("save preset")).open(&mut open).collapsible(false).resizable(false).default_pos([420.0, 140.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let side = 128.0;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                match &f.tex {
                    Some(t) => {
                        ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(r, CornerRadius::same(4), pal().field);
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, tr("drawing…", "рисуется…"), egui::FontId::proportional(11.0), pal().text_dim);
                    }
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(format!("{} {} · {} {}", tr("objects:", "объектов:"), f.tile.objects.len() + f.tile.attach_objects.len() + f.tile.spline_attachments.len(), tr("splines:", "сплайнов:"), f.tile.splines.len())).small().color(pal().text_dim));
                    if ui.button(icons::labelled(Icon::Camera, tr("Picture from the view", "Картинка из вида"))).on_hover_text(tr("Take the middle of the 3D view as the picture (frame the selection first: F looks at it)", "Взять середину 3D-вида как картинку (сначала наведите вид на выделенное: F)")).clicked() {
                        view = true;
                    }
                    if f.from_view && ui.button(icons::labelled(Icon::Map, tr("Plan picture", "Картинка-план"))).on_hover_text(tr("Draw the picture from above again, as a plan", "Снова нарисовать картинку сверху, как план")).clicked() {
                        f.from_view = false;
                        f.picture = None;
                        f.tex = None;
                        f.waited = 0;
                    }
                });
            });
            ui.add_space(6.0);
            egui::Grid::new("preset form").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
                ui.label(tr("Name", "Название"));
                let r = ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(220.0).hint_text(tr("Bus stop with shelter", "Остановка с павильоном")));
                if just_opened {
                    r.request_focus();
                }
                ui.end_row();
                ui.label(tr("Category", "Категория"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.category).desired_width(190.0));
                    ui.menu_button(Icon::ExpandMore.text(15.0), |ui| {
                        for c in &cats {
                            if ui.button(c).clicked() {
                                f.category = c.clone();
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr("Choose a category the toolbox has", "Выбрать категорию, которая уже есть"));
                });
                ui.end_row();
                ui.label(tr("Tags", "Метки"));
                ui.add(egui::TextEdit::singleline(&mut f.tags).desired_width(220.0).hint_text(tr("tram, shelter, city", "трамвай, павильон, город"))).on_hover_text(tr("Words to find it by, separated by commas", "Слова для поиска, через запятую"));
                ui.end_row();
                ui.label(tr("Description", "Описание"));
                ui.add(egui::TextEdit::multiline(&mut f.description).desired_rows(2).desired_width(220.0));
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let ok = !f.name.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(icons::labelled(Icon::Save, tr("Save", "Сохранить")))).on_hover_text(tr("Keep it in the toolbox, for every map", "Сохранить в инструментарий, для любой карты")).on_disabled_hover_text(tr("Give it a name first", "Сначала дайте ему название")).clicked() {
                    done = true;
                }
            });
        });
        if view {
            self.want_view = true;
        }
        if done {
            self.finish_save(ed);
        } else if !open {
            self.save = None;
        }
        let _ = lib;
    }

    fn finish_save(&mut self, ed: &mut Editor) {
        let Some(f) = self.save.take() else { return };
        let mut meta = Meta::new(&f.name, &f.category, std::slice::from_ref(&f.tags));
        meta.description = f.description.trim().to_string();
        meta.describe(&f.tile, &f.entries);
        let png = f.picture.as_ref().map(thumb::png);
        let done = match &f.update {
            Some(dir) => presets::write(dir, &meta, Some(&f.tile), png.as_deref()).map(|_| dir.clone()),
            None => presets::save_new(&self.root(), &meta, &f.tile, png.as_deref()),
        };
        match done {
            Ok(dir) => {
                ed.toast(format!("{} «{}»", if f.update.is_some() { tr("Preset updated", "Пресет обновлён") } else { tr("Preset saved", "Пресет сохранён") }, meta.name));
                self.last_category = meta.category.clone();
                self.open = true;
                self.reread();
                let _ = dir;
            }
            Err(e) => {
                ed.error(format!("{}: {e}", tr("The preset could not be saved", "Не удалось сохранить пресет")));
                self.save = Some(f);
            }
        }
    }

    fn edit_window(&mut self, ctx: &egui::Context, ed: &mut Editor) {
        let Some(f) = self.edit.as_mut() else { return };
        let mut open = true;
        let mut done = false;
        egui::Window::new(icons::labelled(Icon::Edit, tr("Preset", "Пресет"))).id(egui::Id::new("edit preset")).open(&mut open).collapsible(false).resizable(false).default_pos([420.0, 160.0]).show(ctx, |ui| {
            egui::Grid::new("preset edit").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
                ui.label(tr("Name", "Название"));
                ui.add(egui::TextEdit::singleline(&mut f.meta.name).desired_width(220.0));
                ui.end_row();
                ui.label(tr("Category", "Категория"));
                ui.add(egui::TextEdit::singleline(&mut f.meta.category).desired_width(220.0)).on_hover_text(tr("Presets of one category are listed together", "Пресеты одной категории показываются вместе"));
                ui.end_row();
                ui.label(tr("Tags", "Метки"));
                ui.add(egui::TextEdit::singleline(&mut f.tags).desired_width(220.0)).on_hover_text(tr("Words to find it by, separated by commas", "Слова для поиска, через запятую"));
                ui.end_row();
                ui.label(tr("Description", "Описание"));
                ui.add(egui::TextEdit::multiline(&mut f.meta.description).desired_rows(2).desired_width(220.0));
                ui.end_row();
            });
            ui.add_space(6.0);
            if ui.add_enabled(!f.meta.name.trim().is_empty(), egui::Button::new(icons::labelled(Icon::Save, tr("Save", "Сохранить")))).on_hover_text(tr("Keep the changes", "Сохранить изменения")).clicked() {
                done = true;
            }
        });
        if done {
            let mut meta = f.meta.clone();
            meta.name = meta.name.trim().to_string();
            meta.category = meta.category.trim().to_string();
            meta.description = meta.description.trim().to_string();
            meta.tags = presets::clean_tags(std::slice::from_ref(&f.tags));
            match presets::write(&f.dir, &meta, None, None) {
                Ok(()) => {
                    self.edit = None;
                    self.reread();
                }
                Err(e) => ed.error(format!("{}: {e}", f.dir.display())),
            }
        } else if !open {
            self.edit = None;
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context, ed: &mut Editor) {
        let Some((dir, name)) = self.delete.clone() else { return };
        let mut answer = None;
        egui::Window::new(icons::labelled(Icon::Delete, tr("Delete preset", "Удалить пресет"))).id(egui::Id::new("delete preset")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.label(format!("«{name}» {}", tr("goes to openMapper's bin (content/openMapper/bin/presets), where it can be taken back from.", "переместится в корзину openMapper (content/openMapper/bin/presets), откуда его можно вернуть.")));
            ui.horizontal(|ui| {
                if ui.button(icons::labelled(Icon::Delete, tr("Delete", "Удалить"))).on_hover_text(tr("Move the preset to the bin", "Переместить пресет в корзину")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel", "Отмена")).on_hover_text(tr("Keep the preset", "Оставить пресет")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                self.delete = None;
                match presets::delete(&dir) {
                    Ok(()) => {
                        if ed.placing.as_ref().is_some_and(|p| Some(p.id.as_str()) == dir.file_name().and_then(|f| f.to_str())) {
                            ed.placing = None;
                        }
                        self.reread();
                    }
                    Err(e) => ed.error(format!("{}: {e}", dir.display())),
                }
            }
            Some(false) => self.delete = None,
            None => {}
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Sel;
    use crate::selection::tests::{add_object, add_spline, flat_map};

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("openmapper-toolbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn editor() -> Editor {
        let mut doc = flat_map(1);
        add_object(&mut doc, (0, 0), 1, 100.0, 100.0);
        add_spline(&mut doc, (0, 0), 2, 90.0, 80.0, 0.0, 20.0, 0, 3);
        add_spline(&mut doc, (0, 0), 3, 90.0, 100.0, 0.0, 20.0, 2, 0);
        let mut ed = Editor::default();
        ed.open(doc);
        ed
    }

    /// One frame of the toolbox's windows, drawn without a screen.
    fn frame(tb: &mut Toolbox, ed: &mut Editor, lib: &Library) -> Vec<Action> {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::icons::fonts());
        let mut actions = Vec::new();
        let _ = ctx.run_ui(Default::default(), |ui| tb.window(ui.ctx(), ed, lib, &mut actions));
        actions
    }

    /// Saved from the selection, listed under its category, picked (the recently used
    /// remember it), updated from another selection in its own folder, renamed: all in the
    /// toolbox's folder.
    #[test]
    fn a_selection_saved_is_listed_picked_and_updated() {
        let root = temp("flow");
        let mut tb = Toolbox { open: true, root: Some(root.clone()), ..Default::default() };
        let mut ed = editor();
        let lib = Library::default();
        // nothing selected: nothing to save
        tb.save_selection(&mut ed, &lib, None);
        assert!(tb.save.is_none());
        ed.set_selection(vec![Sel::Object((0, 0), 1), Sel::Spline((0, 0), 2), Sel::Spline((0, 0), 3)]);
        tb.save_selection(&mut ed, &lib, None);
        let f = tb.save.as_mut().expect("the form opens");
        assert_eq!((f.tile.objects.len(), f.tile.splines.len()), (1, 2));
        f.name = "Corner".into();
        f.category = "Streets".into();
        f.tags = "corner, kerb".into();
        f.picture = Some(image::RgbaImage::new(4, 4));
        frame(&mut tb, &mut ed, &lib);
        tb.finish_save(&mut ed);
        assert!(tb.save.is_none());
        frame(&mut tb, &mut ed, &lib);
        let list = tb.list.clone().expect("read again after the save");
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].meta.name.as_str(), list[0].meta.category.as_str()), ("Corner", "Streets"));
        assert_eq!(list[0].meta.tags, ["corner", "kerb"]);
        assert!(list[0].dir.join("thumb.png").is_file());
        // picked: being put down, and remembered as used
        tb.pick(&list[0], &mut ed, &lib, false);
        assert_eq!(ed.placing().map(|p| p.id.as_str()), Some(list[0].id.as_str()));
        assert_eq!(Marks::load(&root).recent, [list[0].id.clone()]);
        frame(&mut tb, &mut ed, &lib);
        ed.placing = None;
        // updated from another selection: the same folder, the same name, new content
        ed.set_selection(vec![Sel::Object((0, 0), 1)]);
        tb.save_selection(&mut ed, &lib, Some((list[0].dir.clone(), list[0].meta.clone())));
        assert_eq!(tb.save.as_ref().map(|f| f.name.as_str()), Some("Corner"));
        tb.finish_save(&mut ed);
        frame(&mut tb, &mut ed, &lib);
        let list = tb.list.clone().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].meta.objects, list[0].meta.splines), (1, 0));
        // renamed and put into another category
        let mut meta = list[0].meta.clone();
        meta.name = "Lamp".into();
        tb.edit = Some(EditForm { dir: list[0].dir.clone(), meta, tags: "light".into() });
        frame(&mut tb, &mut ed, &lib);
        assert!(tb.edit.is_some(), "kept open until saved");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// While the picture of the view is taken, the toolbox's windows are not drawn and the
    /// selection is let go; it comes back once the picture is taken.
    #[test]
    fn the_view_picture_is_taken_without_the_windows_or_the_tint() {
        let mut tb = Toolbox { open: true, root: Some(temp("view")), ..Default::default() };
        let mut ed = editor();
        let lib = Library::default();
        ed.set_selection(vec![Sel::Object((0, 0), 1)]);
        tb.save_selection(&mut ed, &lib, None);
        tb.want_view = true;
        assert!(tb.wants_view());
        frame(&mut tb, &mut ed, &lib);
        assert!(ed.selection().is_empty());
        let mut img = image::RgbaImage::new(400, 300);
        for p in img.pixels_mut() {
            *p = image::Rgba([10, 200, 30, 255]);
        }
        tb.take_view(img, [50, 0, 300, 300]);
        assert!(!tb.wants_view());
        let f = tb.save.as_ref().unwrap();
        assert!(f.from_view);
        let pic = f.picture.as_ref().unwrap();
        assert_eq!(pic.dimensions(), (thumb::SIZE, thumb::SIZE));
        assert_eq!(pic.get_pixel(10, 10).0[1], 200);
        frame(&mut tb, &mut ed, &lib);
        assert_eq!(ed.selection(), [Sel::Object((0, 0), 1)], "the selection is back");
    }
}
