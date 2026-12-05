//! The window of File > Export a plan of the map: the plan's style (a preset, or one's own:
//! layers, colours, widths, text, background), the area and the page, a live preview, and
//! the SVG or PNG saved. The map is read for its plan in the background when the window
//! opens (see `plan::gather`); changing the style only lays the page out again.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, RichText, Sense, Stroke};
use glam::DVec2;

use crate::doc::{tile_of, TileKey};
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::plan::scene::{self, Area, Scene};
use crate::plan::style::{self, Background, Cover, Font, Kind, Layer, Orientation, Paper, PlanStyle, Rgba};
use crate::plan::{gather, raster, PlanData};
use crate::theme::pal;
use crate::ui::check;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Whole,
    Tiles,
    Rect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Page,
    Area,
}

struct Job {
    rx: Receiver<PlanData>,
    progress: Arc<AtomicU32>,
}

/// A picture of a scene shown in the window, and what it was made from.
struct Shown {
    key: u64,
    tex: egui::TextureHandle,
    scene: Scene,
    /// Its pixels a millimetre.
    k: f64,
}

pub struct PlanWindow {
    pub open: bool,
    style: PlanStyle,
    saved: Vec<PlanStyle>,
    save_name: String,
    mode: Mode,
    tiles: Vec<TileKey>,
    rect: Option<(DVec2, DVec2)>,
    drag_from: Option<DVec2>,
    tab: Tab,
    zoom: f32,
    dpi: f32,
    data: Option<Arc<PlanData>>,
    /// Counts the times the map was read (the pictures made from the last one are kept).
    data_rev: u64,
    /// The map the data is of; read again when the window opens.
    data_map: std::path::PathBuf,
    stale: bool,
    /// The window has been drawn since it opened (the map is read after that, so it shows
    /// at once: reading the lines' ways of a big map takes a moment).
    drawn: bool,
    job: Option<Job>,
    page: Option<Shown>,
    whole: Option<Shown>,
    /// The page last asked for and since when (it is drawn once it stays the same a moment).
    wanted: Option<(u64, Instant)>,
}

impl Default for PlanWindow {
    fn default() -> PlanWindow {
        PlanWindow {
            open: false,
            style: PlanStyle::default(),
            saved: Vec::new(),
            save_name: String::new(),
            mode: Mode::Whole,
            tiles: Vec::new(),
            rect: None,
            drag_from: None,
            tab: Tab::Page,
            zoom: 1.0,
            dpi: 200.0,
            data: None,
            data_rev: 0,
            data_map: Default::default(),
            stale: true,
            drawn: false,
            job: None,
            page: None,
            whole: None,
            wanted: None,
        }
    }
}

fn c32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0[0], c.0[1], c.0[2], c.0[3])
}

fn rgba(c: Color32) -> Rgba {
    Rgba(c.to_srgba_unmultiplied())
}

/// A colour button with its tooltip.
fn colour(ui: &mut egui::Ui, c: &mut Rgba, hint: &str) -> bool {
    let mut x = c32(*c);
    let changed = egui::widgets::color_picker::color_edit_button_srgba(ui, &mut x, egui::widgets::color_picker::Alpha::OnlyBlend).on_hover_text(hint).changed();
    if changed {
        *c = rgba(x);
    }
    changed
}

fn hash_of(v: &impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl PlanWindow {
    pub fn show(&mut self) {
        self.open = true;
        // (the map as it is now: read again each time the window opens)
        self.stale = true;
        self.drawn = false;
        if self.saved.is_empty() {
            self.saved = style::load_saved();
        }
    }

    fn area(&self) -> Area {
        match self.mode {
            Mode::Whole => Area::Whole,
            Mode::Tiles if !self.tiles.is_empty() => Area::Tiles(self.tiles.clone()),
            Mode::Rect => self.rect.map(|(a, b)| Area::Rect(a, b)).unwrap_or(Area::Whole),
            _ => Area::Whole,
        }
    }

    /// Read the map for its plan in the background: when the window opens, when asked to,
    /// and when another map is open than the one read.
    fn gather(&mut self, ed: &Editor) {
        let Some(doc) = &ed.doc else { return };
        if self.job.is_some() || !(self.stale || self.data_map != doc.dir) {
            return;
        }
        self.stale = false;
        self.data_map = doc.dir.clone();
        let t0 = Instant::now();
        let inp = gather::Input::of(doc, &omsi_cfg::content_roots());
        log::info!("plan: the map taken in {:.2} s ({} splines, {} objects)", t0.elapsed().as_secs_f64(), inp.splines.len(), inp.objects.len());
        let (tx, rx) = std::sync::mpsc::channel();
        let progress = Arc::new(AtomicU32::new(0));
        let p = progress.clone();
        std::thread::spawn(move || {
            let d = gather::build(&inp, &|f| p.store((f * 1000.0) as u32, Ordering::Relaxed));
            let _ = tx.send(d);
        });
        self.job = Some(Job { rx, progress });
    }

    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor) {
        if !self.open || ed.doc.is_none() {
            return;
        }
        if self.drawn {
            self.gather(ed);
        } else {
            self.drawn = true;
            ctx.request_repaint();
        }
        if let Some(j) = &self.job {
            match j.rx.try_recv() {
                Ok(d) => {
                    self.data_rev += 1;
                    self.data = Some(Arc::new(d));
                    self.job = None;
                    self.page = None;
                    self.whole = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(_) => self.job = None,
            }
        }
        let mut open = self.open;
        egui::Window::new(icons::labelled(Icon::Map, tr("Plan of the map", "План карты")))
            .id(egui::Id::new("plan of the map"))
            .open(&mut open)
            .default_size([1120.0, 720.0])
            .min_size([760.0, 420.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(372.0);
                        egui::ScrollArea::vertical().id_salt("plan settings").auto_shrink([false, false]).show(ui, |ui| self.settings(ui, ed));
                    });
                    ui.separator();
                    ui.vertical(|ui| self.preview(ui));
                });
            });
        self.open = open;
    }

    fn settings(&mut self, ui: &mut egui::Ui, ed: &mut Editor) {
        ui.label(RichText::new(tr("The map seen from above, as it is built: each road at its width with its pavements, the junctions and streets made of objects, houses, water, tracks, the lines and the stops. Saved as an SVG with a layer for each kind of thing, or as a PNG.", "Карта сверху, как она построена: каждая дорога в свою ширину с тротуарами, перекрёстки и улицы из объектов, дома, вода, пути, линии и остановки. Сохраняется как SVG со слоем для каждого вида объектов или как PNG.")).small().color(pal().text_dim));
        ui.add_space(4.0);
        self.styles(ui);
        ui.separator();
        self.export(ui, ed);
        ui.separator();
        egui::CollapsingHeader::new(icons::labelled(Icon::Fit, tr("Area and page", "Область и страница"))).default_open(true).show(ui, |ui| self.area_page(ui));
        egui::CollapsingHeader::new(icons::labelled(Icon::Tiles, tr("Background", "Фон"))).default_open(true).show(ui, |ui| self.background(ui));
        egui::CollapsingHeader::new(icons::labelled(Icon::Layers, tr("Layers", "Слои"))).default_open(true).show(ui, |ui| self.layers(ui));
        egui::CollapsingHeader::new(icons::labelled(Icon::Route, tr("Line colours", "Цвета линий"))).default_open(false).show(ui, |ui| self.line_colours(ui));
        egui::CollapsingHeader::new(icons::labelled(Icon::TextSize, tr("Text", "Текст"))).default_open(false).show(ui, |ui| self.text(ui));
    }

    fn styles(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(icons::labelled(Icon::Tune, tr("Style", "Стиль")));
            let mut pick: Option<PlanStyle> = None;
            egui::ComboBox::from_id_salt("plan style").selected_text(self.style.name.clone()).width(220.0).show_ui(ui, |ui| {
                for s in style::presets() {
                    if ui.selectable_label(self.style.name == s.name, &s.name).on_hover_text(tr("A style that comes with openMapper", "Стиль, входящий в openMapper")).clicked() {
                        pick = Some(s);
                    }
                }
                if !self.saved.is_empty() {
                    ui.separator();
                }
                for s in &self.saved {
                    if ui.selectable_label(self.style.name == s.name, icons::labelled(Icon::Bookmark, &s.name)).on_hover_text(tr("A style you saved", "Сохранённый вами стиль")).clicked() {
                        pick = Some(s.clone());
                    }
                }
            })
            .response
            .on_hover_text(tr("Start from a ready style: every setting below changes to it (the area stays)", "Начать с готового стиля: все настройки ниже меняются на его (область остаётся)"));
            if let Some(s) = pick {
                self.style = s;
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.save_name).hint_text(tr("Name of your style", "Название вашего стиля")).desired_width(170.0)).on_hover_text(tr("The name the style is saved under", "Имя, под которым сохраняется стиль"));
            let name = self.save_name.trim().to_string();
            if ui.add_enabled(!name.is_empty(), egui::Button::new(icons::labelled(Icon::Save, tr("Save style", "Сохранить стиль")))).on_hover_text(tr("Keep these settings as a style of your own, offered in the list from now on (one of the same name is replaced)", "Сохранить эти настройки как свой стиль, он появится в списке (стиль с тем же именем заменяется)")).clicked() {
                let mut s = self.style.clone();
                s.name = name.clone();
                self.saved.retain(|x| x.name != name);
                self.saved.push(s.clone());
                self.style = s;
                if let Err(e) = style::store_saved(&self.saved) {
                    log::warn!("plan styles: {e}");
                }
            }
            let own = self.saved.iter().any(|s| s.name == self.style.name);
            if ui.add_enabled(own, egui::Button::new(icons::labelled(Icon::Delete, tr("Delete", "Удалить")))).on_hover_text(tr("Delete this style of yours from the list", "Удалить этот ваш стиль из списка")).clicked() {
                let name = self.style.name.clone();
                self.saved.retain(|s| s.name != name);
                if let Err(e) = style::store_saved(&self.saved) {
                    log::warn!("plan styles: {e}");
                }
            }
        });
    }

    fn export(&mut self, ui: &mut egui::Ui, ed: &mut Editor) {
        let ready = self.data.is_some();
        let name = ed.doc.as_ref().and_then(|d| d.dir.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new(icons::labelled(Icon::UploadFile, tr("Save SVG…", "Сохранить SVG…")))).on_hover_text(tr("Save the plan as an SVG drawing: each layer a group of its own to edit in Inkscape or Illustrator, at its size on paper", "Сохранить план как рисунок SVG: каждый слой своей группой для правки в Inkscape или Illustrator, в размер на бумаге")).clicked()
                && let Some(out) = rfd::FileDialog::new().add_filter("SVG", &["svg"]).set_file_name(format!("{name} plan.svg")).set_title(tr("Export a plan of the map", "Экспорт плана карты")).save_file()
            {
                let sc = self.scene();
                self.saved_to(ed, &out, std::fs::write(&out, crate::plan::svg::write(&sc)).map_err(|e| e.to_string()));
            }
            if ui.add_enabled(ready, egui::Button::new(icons::labelled(Icon::Image, tr("Save PNG…", "Сохранить PNG…")))).on_hover_text(tr("Save the plan as a picture at the resolution beside", "Сохранить план как картинку в разрешении справа")).clicked()
                && let Some(out) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{name} plan.png")).set_title(tr("Export a plan of the map", "Экспорт плана карты")).save_file()
            {
                let sc = self.scene();
                let r = raster::png(&sc, self.dpi as f64).and_then(|b| std::fs::write(&out, b).map_err(|e| e.to_string()));
                self.saved_to(ed, &out, r);
            }
            ui.add(egui::DragValue::new(&mut self.dpi).range(36.0..=600.0).speed(2.0).suffix(" dpi")).on_hover_text(tr("Dots per inch of the PNG: 96 for a screen, 300 for print", "Точек на дюйм для PNG: 96 для экрана, 300 для печати"));
        });
        if let Some(s) = &self.page {
            let px = |dpi: f64| ((s.scene.w.max(s.scene.h) * dpi / 25.4).round() as u32).min(raster::MAX_SIDE);
            ui.label(RichText::new(format!("{} {:.0} × {:.0} mm, 1:{} · PNG {} px", tr("Page", "Страница"), s.scene.w, s.scene.h, scene::nice_scale(s.scene.scale), px(self.dpi as f64))).small().color(pal().text_dim)).on_hover_text(tr("The page's size on paper and its scale; the PNG's longer side in pixels (at most 14000: a bigger page is made at a lower resolution)", "Размер страницы на бумаге и масштаб; длинная сторона PNG в пикселях (не больше 14000: большая страница делается с меньшим разрешением)"));
        }
    }

    fn saved_to(&self, ed: &mut Editor, out: &std::path::Path, r: Result<(), String>) {
        match r {
            Ok(()) => {
                ed.toast(format!("{} {}", tr("Plan saved:", "План сохранён:"), out.display()));
                crate::app::reveal(out);
            }
            Err(e) => ed.error(format!("{}: {e}", out.display())),
        }
    }

    fn area_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (m, icon, name, hint) in [
                (Mode::Whole, Icon::Map, tr("Whole map", "Вся карта"), tr("Every tile of the map", "Все тайлы карты")),
                (Mode::Tiles, Icon::Tiles, tr("Tiles", "Тайлы"), tr("Only the tiles you pick: click them on the Map area tab of the preview", "Только выбранные тайлы: щёлкайте по ним на вкладке «Область карты» предпросмотра")),
                (Mode::Rect, Icon::Polygon, tr("Rectangle", "Прямоугольник"), tr("A rectangle you draw: drag it out on the Map area tab of the preview", "Прямоугольник, который вы рисуете: протяните его на вкладке «Область карты» предпросмотра")),
            ] {
                if ui.selectable_label(self.mode == m, icons::labelled(icon, name)).on_hover_text(hint).clicked() {
                    self.mode = m;
                    if m != Mode::Whole {
                        self.tab = Tab::Area;
                    }
                }
            }
        });
        match self.mode {
            Mode::Tiles => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} {}", tr("Tiles picked:", "Выбрано тайлов:"), self.tiles.len())).small());
                    if ui.small_button(icons::labelled(Icon::Deselect, tr("Clear", "Сбросить"))).on_hover_text(tr("Pick no tile (the whole map is shown until you pick one)", "Не выбирать тайлы (пока ни один не выбран, показана вся карта)")).clicked() {
                        self.tiles.clear();
                    }
                });
            }
            Mode::Rect => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(match self.rect {
                        Some((a, b)) => format!("{:.0} × {:.0} m", (b.x - a.x).abs(), (b.y - a.y).abs()),
                        None => tr("Drag a rectangle on the Map area tab", "Протяните прямоугольник на вкладке «Область карты»").into(),
                    }).small());
                    if ui.small_button(icons::labelled(Icon::Deselect, tr("Clear", "Сбросить"))).on_hover_text(tr("Forget the rectangle (the whole map is shown until you draw one)", "Забыть прямоугольник (пока его нет, показана вся карта)")).clicked() {
                        self.rect = None;
                    }
                });
            }
            Mode::Whole => {}
        }
        let s = &mut self.style;
        egui::Grid::new("plan page").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label(tr("Paper", "Бумага"));
            egui::ComboBox::from_id_salt("plan paper").selected_text(s.page.name()).show_ui(ui, |ui| {
                for p in Paper::ALL {
                    ui.selectable_value(&mut s.page, p, p.name());
                }
            }).response.on_hover_text(tr("The page's size: as big as the area at the scale, or a paper size the plan is fitted onto", "Размер страницы: по области в выбранном масштабе или формат бумаги, на который вписывается план"));
            ui.end_row();
            if s.page != Paper::Fit {
                ui.label(tr("Orientation", "Ориентация"));
                egui::ComboBox::from_id_salt("plan orientation").selected_text(s.orientation.name()).show_ui(ui, |ui| {
                    for o in Orientation::ALL {
                        ui.selectable_value(&mut s.orientation, o, o.name());
                    }
                }).response.on_hover_text(tr("Which way the paper lies; Automatic turns it to suit the area", "Как лежит лист; «Автоматически» поворачивает его по области"));
                ui.end_row();
            }
            ui.label(tr("Plan scale", "Масштаб плана"));
            ui.horizontal(|ui| {
                let mut fit = s.scale == 0;
                if check(ui, &mut fit, if s.page == Paper::Fit { tr("Automatic (1:5000)", "Автоматически (1:5000)") } else { tr("Fit to the paper", "Вписать в лист") }).on_hover_text(tr("On: the area fills the paper (with Fit to the area: 1:5000). Off: the scale you give, the page centred on the area", "Вкл.: область заполняет лист (при «По размеру области»: 1:5000). Выкл.: заданный масштаб, страница по центру области")).changed() {
                    s.scale = if fit { 0 } else { 5000 };
                }
                if s.scale != 0 {
                    ui.label("1:");
                    ui.add(egui::DragValue::new(&mut s.scale).range(50..=500000).speed(50.0)).on_hover_text(tr("How many times smaller the plan is than the map (1:1000: a metre is a millimetre on paper; 1:5000: a fifth of one)", "Во сколько раз план меньше карты (1:1000: метр — миллиметр на бумаге; 1:5000 — пятая часть миллиметра)"));
                    egui::ComboBox::from_id_salt("plan scales").selected_text("").width(18.0).show_ui(ui, |ui| {
                        for n in [500u32, 1000, 2000, 2500, 5000, 10000, 25000] {
                            ui.selectable_value(&mut s.scale, n, format!("1:{n}"));
                        }
                    }).response.on_hover_text(tr("Common scales", "Обычные масштабы"));
                }
            });
            ui.end_row();
            ui.label(tr("Margin", "Поля"));
            ui.add(egui::DragValue::new(&mut s.margin).range(0.0..=60.0).speed(0.5).suffix(" mm")).on_hover_text(tr("The empty border round the plan", "Пустая кайма вокруг плана"));
            ui.end_row();
            ui.label(tr("Title", "Заголовок"));
            ui.add(egui::TextEdit::singleline(&mut s.title).hint_text(tr("The map's name", "Название карты")).desired_width(200.0)).on_hover_text(tr("The words above the plan (the map's name when left empty)", "Текст над планом (название карты, если пусто)"));
            ui.end_row();
        });
    }

    fn background(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.style;
        ui.horizontal(|ui| {
            for b in Background::ALL {
                let hint = match b {
                    Background::None => tr("No background: the plan on a transparent page, to lay over something else", "Без фона: план на прозрачной странице, чтобы наложить на что-то другое"),
                    Background::Solid => tr("The paper's colour all over, the tiles not marked", "Цвет бумаги везде, тайлы не выделены"),
                    Background::TileFill => tr("The paper's colour, and the map's tiles filled with a colour of their own", "Цвет бумаги, и тайлы карты залиты своим цветом"),
                };
                ui.selectable_value(&mut s.background, b, b.name()).on_hover_text(hint);
            }
        });
        if s.background != Background::None {
            ui.horizontal(|ui| {
                colour(ui, &mut s.paper, tr("The paper's colour (also the halo round the words)", "Цвет бумаги (и ореол вокруг надписей)"));
                ui.label(tr("Paper", "Бумага"));
                if s.background == Background::TileFill {
                    colour(ui, &mut s.tile_fill, tr("The colour the tiles are filled with", "Цвет заливки тайлов"));
                    ui.label(tr("Tiles", "Тайлы"));
                    colour(ui, &mut s.tile_edge, tr("The colour of the tiles' edges", "Цвет краёв тайлов"));
                    ui.label(tr("Edges", "Края"));
                }
            });
        }
        if s.background == Background::TileFill {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.cover, Cover::Physical, tr("Only the map's tiles", "Только тайлы карты")).on_hover_text(tr("Fill the tiles the map has; where it has none stays paper", "Залить тайлы, которые есть у карты; где их нет, остаётся бумага"));
                ui.selectable_value(&mut s.cover, Cover::All, tr("The whole rectangle", "Весь прямоугольник")).on_hover_text(tr("Fill every tile of the rectangle round the map, the gaps too", "Залить все тайлы прямоугольника вокруг карты, и пропуски тоже"));
            });
        }
    }

    fn layers(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.style;
        egui::Grid::new("plan layers").num_columns(4).spacing([6.0, 3.0]).striped(true).show(ui, |ui| {
            for l in Layer::ALL {
                let mut ls = s.get(l);
                check(ui, &mut ls.on, icons::labelled(l.icon(), l.name())).on_hover_text(l.hint());
                let (fill_hint, stroke_hint, width_hint) = match l.kind() {
                    Kind::Area => (tr("Fill colour", "Цвет заливки"), tr("Edge colour", "Цвет контура"), tr("Edge width on paper (0: none)", "Толщина контура на бумаге (0 — без него)")),
                    Kind::Line => ("", tr("Line colour", "Цвет линии"), tr("Line width on paper", "Толщина линии на бумаге")),
                    Kind::Point => (tr("Fill colour", "Цвет заливки"), tr("Edge colour", "Цвет контура"), tr("Edge width on paper (0: none)", "Толщина контура на бумаге (0 — без него)")),
                    Kind::Text => (tr("Text colour", "Цвет текста"), "", ""),
                    Kind::Furniture => match l {
                        Layer::Legend => (tr("The legend's panel", "Фон легенды"), tr("Its words and edge", "Её текст и рамка"), tr("Edge width on paper", "Толщина рамки на бумаге")),
                        Layer::Title => (tr("Text colour", "Цвет текста"), "", ""),
                        _ => (tr("Colour", "Цвет"), tr("Edge colour", "Цвет контура"), tr("Edge width on paper", "Толщина контура на бумаге")),
                    },
                };
                ui.horizontal(|ui| {
                    // (each colour in its own column: a layer without a fill leaves the gap)
                    let w = ui.spacing().interact_size;
                    for (c, hint) in [(&mut ls.fill, fill_hint), (&mut ls.stroke, stroke_hint)] {
                        if hint.is_empty() {
                            ui.allocate_space(w);
                        } else {
                            colour(ui, c, hint);
                        }
                    }
                });
                if width_hint.is_empty() {
                    ui.label("");
                } else {
                    ui.add(egui::DragValue::new(&mut ls.width).range(0.0..=10.0).speed(0.01).max_decimals(2).suffix(" mm")).on_hover_text(width_hint);
                }
                match l.kind() {
                    Kind::Point => {
                        ui.add(egui::DragValue::new(&mut ls.size).range(0.2..=20.0).speed(0.05).max_decimals(1).prefix("⌀ ").suffix(" mm")).on_hover_text(if l == Layer::Trees { tr("The smallest a tree is drawn (bigger crowns at their size)", "Наименьший размер дерева (большие кроны в свой размер)") } else { tr("The dot's size on paper", "Размер точки на бумаге") });
                    }
                    Kind::Text | Kind::Furniture => {
                        ui.add(egui::DragValue::new(&mut ls.size).range(3.0..=72.0).speed(0.2).max_decimals(1).suffix(" pt")).on_hover_text(tr("Text size in points", "Размер текста в пунктах"));
                    }
                    _ => {
                        ui.label("");
                    }
                }
                ui.end_row();
                if ls != s.get(l) {
                    *s.get_mut(l) = ls;
                }
            }
        });
        check(ui, &mut s.casing, tr("One edge round all the carriageways", "Общий контур проезжей части")).on_hover_text(tr("On: the carriageways' edge is drawn under all of them, so pieces and junctions join without seams. Off: each piece has its own edge", "Вкл.: контур проезжей части рисуется под всеми кусками, и они с перекрёстками стыкуются без швов. Выкл.: у каждого куска свой контур"));
    }

    fn line_colours(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self.data.as_ref().map(|d| d.lines.iter().map(|l| l.0.clone()).collect()).unwrap_or_default();
        let s = &mut self.style;
        if s.line_colours.is_empty() {
            s.line_colours = style::LINE_COLOURS.iter().map(|c| Rgba::rgb(*c)).collect();
        }
        let n = s.line_colours.len();
        ui.horizontal_wrapped(|ui| {
            for (i, c) in s.line_colours.iter_mut().enumerate() {
                let who: Vec<&str> = names.iter().enumerate().filter(|(j, _)| j % n == i).map(|(_, n)| n.as_str()).collect();
                let hint = if who.is_empty() { tr("A line's colour (taken in turn)", "Цвет линии (по очереди)").to_string() } else { format!("{} {}", tr("Colour of line", "Цвет линии"), who.join(", ")) };
                colour(ui, c, &hint);
            }
        });
        if ui.small_button(icons::labelled(Icon::Restart, tr("Default colours", "Цвета по умолчанию"))).on_hover_text(tr("Give the lines the twenty colours they start with", "Вернуть линиям двадцать исходных цветов")).clicked() {
            s.line_colours = style::LINE_COLOURS.iter().map(|c| Rgba::rgb(*c)).collect();
        }
    }

    fn text(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.style;
        ui.horizontal(|ui| {
            ui.label(tr("Font", "Шрифт"));
            egui::ComboBox::from_id_salt("plan font").selected_text(s.font.name()).show_ui(ui, |ui| {
                for f in Font::ALL {
                    ui.selectable_value(&mut s.font, f, f.name());
                }
            }).response.on_hover_text(tr("The typeface the SVG asks for (the preview and the PNG use the editor's own)", "Гарнитура, которую задаёт SVG (предпросмотр и PNG используют шрифт редактора)"));
        });
        check(ui, &mut s.bold_names, tr("Stop names in bold", "Названия остановок жирным")).on_hover_text(tr("Write the stops' names in bold letters", "Писать названия остановок жирным"));
        check(ui, &mut s.declutter, tr("Leave out labels that overlap", "Убирать наложенные надписи")).on_hover_text(tr("On: a name that would cover one already written (or a stop) is moved or left out. Off: every name is written", "Вкл.: надпись, которая закрыла бы уже написанную (или остановку), сдвигается или убирается. Выкл.: пишутся все"));
    }

    fn scene(&self) -> Scene {
        let d = self.data.as_deref().cloned().unwrap_or_default();
        scene::compose(&d, &self.style, &self.area())
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Page, icons::labelled(Icon::Visible, tr("Page", "Страница"))).on_hover_text(tr("The plan as it will be saved", "План в том виде, как он будет сохранён"));
            ui.selectable_value(&mut self.tab, Tab::Area, icons::labelled(Icon::Fit, tr("Map area", "Область карты"))).on_hover_text(tr("The whole map: pick tiles or drag a rectangle to say what goes on the page", "Вся карта: выберите тайлы или протяните прямоугольник, чтобы задать, что попадёт на страницу"));
            if self.tab == Tab::Page {
                ui.add(egui::DragValue::new(&mut self.zoom).range(1.0..=8.0).speed(0.02).fixed_decimals(1).prefix(format!("{} ", Icon::ZoomIn.ch())).suffix("×")).on_hover_text(tr("Look closer at the page (scroll to move about)", "Рассмотреть страницу ближе (прокрутка для перемещения)"));
            }
            if ui.add_enabled(self.job.is_none(), egui::Button::new(icons::labelled(Icon::Refresh, tr("Read the map again", "Перечитать карту")))).on_hover_text(tr("Read the map again for its plan (after editing it with the window open)", "Перечитать карту для плана (после правок при открытом окне)")).clicked() {
                self.stale = true;
            }
        });
        if let Some(j) = &self.job {
            let f = j.progress.load(Ordering::Relaxed) as f32 / 1000.0;
            ui.add(egui::ProgressBar::new(f).show_percentage().text(tr("Reading the map's roads, objects and houses…", "Чтение дорог, объектов и домов карты…")));
        }
        let Some(data) = self.data.clone() else {
            if self.job.is_none() {
                ui.label(tr("Opening…", "Открытие…"));
            }
            return;
        };
        let avail = ui.available_size();
        match self.tab {
            Tab::Page => self.page_view(ui, &data, avail),
            Tab::Area => self.area_view(ui, &data, avail),
        }
    }

    fn page_view(&mut self, ui: &mut egui::Ui, data: &PlanData, avail: egui::Vec2) {
        let area = self.area();
        let key = hash_of(&(serde_json::to_string(&self.style).unwrap_or_default(), format!("{area:?}"), self.data_rev, (avail.x as i32 / 16, avail.y as i32 / 16), (self.zoom * 20.0) as i32));
        let now = Instant::now();
        let stale = self.page.as_ref().is_none_or(|p| p.key != key);
        if stale {
            // (drawn once the settings rest a moment: a slider dragged does not lay the page out
            // at every step)
            let since = match self.wanted {
                Some((k, t)) if k == key => t,
                _ => {
                    self.wanted = Some((key, now));
                    now
                }
            };
            if self.page.is_none() || now.duration_since(since).as_secs_f32() > 0.15 {
                let sc = scene::compose(data, &self.style, &area);
                let fit = ((avail.x as f64 - 8.0) / sc.w).min((avail.y as f64 - 8.0) / sc.h).max(0.05);
                let k = fit * self.zoom as f64 * ui.ctx().pixels_per_point() as f64;
                if let Some(px) = raster::render(&sc, k) {
                    let img = egui::ColorImage::from_rgba_premultiplied([px.width() as usize, px.height() as usize], px.data());
                    let tex = ui.ctx().load_texture("plan page", img, egui::TextureOptions::LINEAR);
                    self.page = Some(Shown { key, tex, scene: sc, k: k / ui.ctx().pixels_per_point() as f64 });
                }
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        let Some(p) = &self.page else { return };
        let size = egui::vec2((p.scene.w * p.k) as f32, (p.scene.h * p.k) as f32);
        egui::ScrollArea::both().id_salt("plan page view").auto_shrink([false, false]).show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter_at(rect);
            // (a chequer under a transparent page)
            if p.scene.paper.is_none() {
                painter.rect_filled(rect, 0.0, Color32::from_gray(200));
            } else {
                painter.rect_filled(rect.translate(egui::vec2(3.0, 3.0)), 0.0, Color32::from_black_alpha(60));
            }
            painter.image(p.tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        });
    }

    fn area_view(&mut self, ui: &mut egui::Ui, data: &PlanData, avail: egui::Vec2) {
        // the whole map, without the title and the like, to pick from
        let mut st = self.style.clone();
        for l in [Layer::Legend, Layer::Scale, Layer::North, Layer::Title, Layer::StopNames, Layer::StreetNames] {
            st.get_mut(l).on = false;
        }
        st.page = Paper::Fit;
        st.scale = 0;
        st.margin = 2.0;
        if st.background == Background::None {
            st.background = Background::Solid;
        }
        let key = hash_of(&(serde_json::to_string(&st).unwrap_or_default(), self.data_rev, (avail.x as i32 / 16, avail.y as i32 / 16)));
        if self.whole.as_ref().is_none_or(|w| w.key != key) {
            let sc = scene::compose(data, &st, &Area::Whole);
            let k = ((avail.x as f64 - 8.0) / sc.w).min((avail.y as f64 - 30.0) / sc.h).max(0.05);
            if let Some(px) = raster::render(&sc, k * ui.ctx().pixels_per_point() as f64) {
                let img = egui::ColorImage::from_rgba_premultiplied([px.width() as usize, px.height() as usize], px.data());
                let tex = ui.ctx().load_texture("plan area", img, egui::TextureOptions::LINEAR);
                self.whole = Some(Shown { key, tex, scene: sc, k });
            }
        }
        let Some(w) = &self.whole else { return };
        ui.label(RichText::new(match self.mode {
            Mode::Whole => tr("The whole map goes on the page. Choose Tiles or Rectangle to pick a part of it.", "На страницу идёт вся карта. Выберите «Тайлы» или «Прямоугольник», чтобы взять её часть."),
            Mode::Tiles => tr("Click tiles to add them to the plan or take them away.", "Щёлкайте по тайлам, чтобы добавить их в план или убрать."),
            Mode::Rect => tr("Drag a rectangle round what goes on the page.", "Протяните прямоугольник вокруг того, что попадёт на страницу."),
        }).small().color(pal().text_dim));
        let size = egui::vec2((w.scene.w * w.k) as f32, (w.scene.h * w.k) as f32);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.image(w.tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        let to_world = |p: egui::Pos2| w.scene.to_world(DVec2::new(((p.x - rect.min.x) as f64) / w.k, ((p.y - rect.min.y) as f64) / w.k));
        let to_screen = |q: DVec2| {
            let p = w.scene.to_page(q);
            egui::pos2(rect.min.x + (p.x * w.k) as f32, rect.min.y + (p.y * w.k) as f32)
        };
        let accent = pal().accent;
        let ts = data.ts;
        match self.mode {
            Mode::Tiles => {
                for k in &self.tiles {
                    let o = crate::doc::tile_origin(*k);
                    let r = egui::Rect::from_two_pos(to_screen(o), to_screen(o + DVec2::splat(ts)));
                    painter.rect_filled(r, 0.0, accent.gamma_multiply(0.25));
                    painter.rect_stroke(r, 0.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                }
                if let Some(p) = resp.hover_pos() {
                    let k = tile_of(to_world(p));
                    if data.tiles.contains(&k) {
                        let o = crate::doc::tile_origin(k);
                        painter.rect_stroke(egui::Rect::from_two_pos(to_screen(o), to_screen(o + DVec2::splat(ts))), 0.0, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
                    }
                }
                if resp.clicked()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let k = tile_of(to_world(p));
                    if data.tiles.contains(&k) {
                        match self.tiles.iter().position(|t| *t == k) {
                            Some(i) => {
                                self.tiles.remove(i);
                            }
                            None => self.tiles.push(k),
                        }
                    }
                }
            }
            Mode::Rect => {
                if resp.drag_started() {
                    self.drag_from = resp.interact_pointer_pos().map(to_world);
                }
                if let (Some(a), Some(p)) = (self.drag_from, resp.interact_pointer_pos())
                    && resp.dragged()
                {
                    self.rect = Some((a.min(to_world(p)), a.max(to_world(p))));
                }
                if resp.drag_stopped() {
                    self.drag_from = None;
                }
                if let Some((a, b)) = self.rect {
                    let r = egui::Rect::from_two_pos(to_screen(a), to_screen(b));
                    painter.rect_filled(r, 0.0, accent.gamma_multiply(0.15));
                    painter.rect_stroke(r, 0.0, Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                }
            }
            Mode::Whole => {}
        }
        resp.on_hover_text(match self.mode {
            Mode::Tiles => tr("Click a tile to pick it or let it go", "Щелчок по тайлу выбирает его или снимает выбор"),
            Mode::Rect => tr("Drag to draw the rectangle", "Протяните, чтобы нарисовать прямоугольник"),
            Mode::Whole => tr("The whole map", "Вся карта"),
        });
    }
}
