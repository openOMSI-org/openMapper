//! The import dialog: a model, picture or drawing shown as it will come out, with its options
//! (size and axes, geometry, materials, textures, where it goes), read, rebuilt and written on
//! threads of their own so a large model leaves the window responsive. The options are
//! remembered for each kind of file.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use egui::{RichText, Vec2};

use super::build::{build, Built};
use super::options::*;
use super::preview::Preview;
use super::scene::{Kind, Scene, Up};
use super::Progress;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::import::Report;
use crate::install::Roots;
use crate::theme::pal;
use crate::ui::{check, prop_row};

/// Work on another thread and what it hands back.
struct Job<T> {
    rx: Receiver<T>,
    progress: Arc<Progress>,
}

impl<T: Send + 'static> Job<T> {
    fn spawn(f: impl FnOnce(&Progress) -> T + Send + 'static) -> Job<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(&p));
        });
        Job { rx, progress }
    }

    /// What it handed back, once it has; Err when the thread went without a word.
    fn poll(&self) -> Option<Result<T, ()>> {
        match self.rx.try_recv() {
            Ok(v) => Some(Ok(v)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(())),
        }
    }
}

/// The file being looked at.
struct Current {
    path: PathBuf,
    format: &'static str,
    opts: Options,
    name: String,
    overrides: Vec<AlphaMode>,
    loading: Option<Job<anyhow::Result<Scene>>>,
    scene: Option<Arc<Scene>>,
    error: Option<String>,
    building: Option<(Job<Built>, Options, Vec<AlphaMode>)>,
    built: Option<(Arc<Built>, Options, Vec<AlphaMode>)>,
}

#[derive(Default)]
pub struct Importer {
    cur: Option<Current>,
    /// The files to look at after it.
    queue: Vec<PathBuf>,
    /// The rest of the files imported as the current one is.
    same_for_rest: bool,
    remembered: Option<Remembered>,
    writing: Option<Job<Vec<anyhow::Result<Report>>>>,
    finished: Vec<anyhow::Result<Report>>,
    preview: Preview,
    /// `OPENMAPPER_IMPORT` looked at (a check run opens the dialog on that file).
    env_seen: bool,
}

impl Importer {
    /// Look at these files, one after another.
    pub fn open(&mut self, files: Vec<PathBuf>) {
        self.queue.extend(files);
        self.same_for_rest = false;
    }

    /// What was imported since asked last.
    pub fn take_finished(&mut self) -> Vec<anyhow::Result<Report>> {
        std::mem::take(&mut self.finished)
    }

    fn next(&mut self) {
        self.cur = None;
        self.preview.clear();
        if self.queue.is_empty() {
            return;
        }
        let path = self.queue.remove(0);
        let format = super::format_of(&path);
        let opts = self.remembered.get_or_insert_with(Remembered::load).get(format);
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
        let p = path.clone();
        let loading = Some(Job::spawn(move |progress| super::load(&p, progress)));
        self.cur = Some(Current { path, format, opts, name, overrides: Vec::new(), loading, scene: None, error: None, building: None, built: None });
    }

    pub fn window(&mut self, ctx: &egui::Context, roots: Option<&Roots>) {
        if !self.env_seen {
            self.env_seen = true;
            if let Some(f) = std::env::var_os("OPENMAPPER_IMPORT") {
                self.open(vec![f.into()]);
            }
        }
        self.poll();
        if self.cur.is_none() && self.writing.is_none() && !self.queue.is_empty() {
            self.next();
        }
        if self.writing.is_some() || self.cur.as_ref().map(|c| c.loading.is_some() || c.building.is_some()).unwrap_or(false) {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        let Some(content) = roots.map(|r| r.content.clone()) else { return };
        if let Some(w) = &self.writing {
            let (what, f) = w.progress.get();
            egui::Window::new(icons::labelled(Icon::Import, tr("Importing", "Импорт"))).id(egui::Id::new("import progress")).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(what);
                ui.add(egui::ProgressBar::new(f).desired_width(320.0).show_percentage());
            });
            return;
        }
        let Some(cur) = self.cur.as_mut() else { return };
        let mut open = true;
        let mut action = None;
        let file = cur.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        egui::Window::new(icons::labelled(Icon::Import, &format!("{} {file}", tr("Import:", "Импорт:"))))
            .id(egui::Id::new("import dialog"))
            .open(&mut open)
            .default_size([880.0, 580.0])
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                action = dialog(ui, cur, &mut self.preview, self.queue.len(), &mut self.same_for_rest);
            });
        if !open {
            action = Some(Do::Cancel);
        }
        match action {
            Some(Do::Import) => self.import(content),
            Some(Do::Skip) => self.next(),
            Some(Do::Cancel) => {
                if let Some(j) = cur.loading.as_ref() {
                    j.progress.cancel();
                }
                self.queue.clear();
                self.cur = None;
                self.preview.clear();
            }
            None => {}
        }
    }

    /// Results of the threads, and a new build where the options changed.
    fn poll(&mut self) {
        if let Some(w) = &self.writing
            && let Some(r) = w.poll()
        {
            self.writing = None;
            match r {
                Ok(list) => self.finished.extend(list),
                Err(()) => self.finished.push(Err(anyhow::anyhow!("{}", tr("The import stopped unexpectedly", "Импорт неожиданно прервался")))),
            }
            self.next();
        }
        let Some(cur) = self.cur.as_mut() else { return };
        if let Some(r) = cur.loading.as_ref().and_then(|j| j.poll()) {
            cur.loading = None;
            match r {
                Ok(Ok(s)) => {
                    cur.overrides = vec![AlphaMode::Auto; s.mats.len()];
                    cur.scene = Some(Arc::new(s));
                }
                Ok(Err(e)) => cur.error = Some(e.to_string()),
                Err(()) => cur.error = Some(tr("The file could not be read", "Файл не удалось прочитать").to_string()),
            }
        }
        if let Some((j, o, ov)) = &cur.building
            && let Some(r) = j.poll()
        {
            if let Ok(b) = r {
                cur.built = Some((Arc::new(b), o.clone(), ov.clone()));
            }
            cur.building = None;
        }
        // (one build at a time: the latest options are built once it is done)
        if let (Some(s), None) = (&cur.scene, &cur.building) {
            let stale = cur.built.as_ref().map(|(_, o, ov)| *o != cur.opts || *ov != cur.overrides).unwrap_or(true);
            if stale {
                let (s, o, ov) = (s.clone(), cur.opts.clone(), cur.overrides.clone());
                let (o2, ov2) = (o.clone(), ov.clone());
                cur.building = Some((Job::spawn(move |_| build(&s, &o2, &ov2)), o, ov));
            }
        }
    }

    fn import(&mut self, content: PathBuf) {
        let Some(cur) = self.cur.take() else { return };
        let Some((built, opts, _)) = cur.built else { return };
        let remembered = self.remembered.get_or_insert_with(Remembered::load);
        remembered.keep(cur.format, &opts);
        // (the files still to come: with their kind's options, this one's just kept)
        let rest: Vec<PathBuf> = if self.same_for_rest { std::mem::take(&mut self.queue) } else { Vec::new() };
        let rest_opts: Vec<Options> = rest.iter().map(|p| remembered.get(super::format_of(p))).collect();
        let name = cur.name.trim().to_string();
        let name = if name.is_empty() { "Object".to_string() } else { name };
        self.preview.clear();
        self.writing = Some(Job::spawn(move |progress| {
            let rel = super::target_rel(&content, &opts.folder, &name);
            let mut out = vec![super::write(&built, &content, &rel, &name, &opts, progress)];
            for (i, (p, o)) in rest.iter().zip(&rest_opts).enumerate() {
                progress.set(&format!("{} {} / {}", tr("Importing", "Импорт"), i + 2, rest.len() + 1), (i + 1) as f32 / (rest.len() + 1) as f32);
                out.push(super::import_file(p, &content, o).map_err(|e| anyhow::anyhow!("{}: {e}", p.display())));
            }
            out
        }));
    }
}

enum Do {
    Import,
    Skip,
    Cancel,
}

/// A drop-down of `items`; whether it changed.
fn combo<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, value: &mut T, items: &[(T, &str)], hover: &str) -> bool {
    let shown = items.iter().find(|(v, _)| v == value).map(|(_, l)| *l).unwrap_or("");
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(200.0)
        .show_ui(ui, |ui| {
            for (v, l) in items {
                changed |= ui.selectable_value(value, *v, *l).changed();
            }
        })
        .response
        .on_hover_text(hover);
    changed
}

fn metres(ui: &mut egui::Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, hover: &str) -> bool {
    ui.add(egui::DragValue::new(v).range(range).speed(0.01).max_decimals(3).suffix(tr(" m", " м"))).on_hover_text(hover).changed()
}

fn section(ui: &mut egui::Ui, icon: Icon, title: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(icons::labelled(icon, title)).id_salt(title).default_open(open).show(ui, |ui| {
        egui::Grid::new(format!("{title} grid")).num_columns(2).spacing(Vec2::new(10.0, 6.0)).show(ui, add);
    });
}

fn dialog(ui: &mut egui::Ui, cur: &mut Current, preview: &mut Preview, more: usize, same_for_rest: &mut bool) -> Option<Do> {
    let mut action = None;
    if let Some(e) = &cur.error {
        ui.horizontal(|ui| {
            icons::paint(ui.painter(), Icon::Error, ui.cursor().min + Vec2::new(9.0, 9.0), 18.0, pal().error);
            ui.add_space(22.0);
            ui.label(RichText::new(e).color(pal().error));
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if more > 0 && ui.button(icons::labelled(Icon::ChevronRight, tr("Next file", "Следующий файл"))).on_hover_text(tr("Go on with the next file", "Перейти к следующему файлу")).clicked() {
                action = Some(Do::Skip);
            }
            if ui.button(icons::labelled(Icon::Close, tr("Close", "Закрыть"))).on_hover_text(tr("Close the import", "Закрыть импорт")).clicked() {
                action = Some(Do::Cancel);
            }
        });
        return action;
    }
    let Some(scene) = cur.scene.clone() else {
        let (what, f) = cur.loading.as_ref().map(|j| j.progress.get()).unwrap_or_default();
        ui.label(if what.is_empty() { tr("Reading the file", "Чтение файла").to_string() } else { what });
        ui.add(egui::ProgressBar::new(f).desired_width(360.0).animate(true));
        if ui.button(icons::labelled(Icon::Close, tr("Cancel", "Отмена"))).on_hover_text(tr("Stop and close the import", "Остановить и закрыть импорт")).clicked() {
            action = Some(Do::Cancel);
        }
        return action;
    };
    let built = cur.built.as_ref().map(|b| b.0.clone());
    let side = 400.0;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            preview.show(ui, built.as_ref(), Vec2::splat(side)).on_hover_text(tr("Drag to turn it, scroll to come closer, double-click to look again from the front. Faces seen from behind are not drawn, as in the game.", "Тяните, чтобы повернуть, колесо приближает, двойной щелчок возвращает вид спереди. Грани, видимые с изнанки, не рисуются, как и в игре."));
            if let Some(b) = &built {
                ui.label(RichText::new(format!("{} {:.2} × {:.2} × {:.2} {}", tr("Size:", "Размер:"), b.size.x, b.size.y, b.size.z, tr("m", "м"))).strong()).on_hover_text(tr("Width (east), depth (north) and height of the object as it will come out", "Ширина (восток), глубина (север) и высота объекта после импорта"));
                ui.label(RichText::new(format!("{} {} · {} {} · {} {}", tr("Triangles:", "Треугольников:"), b.triangles, tr("meshes:", "мешей:"), b.model.parts.len(), tr("materials:", "материалов:"), b.model.materials.len())).color(pal().text_dim));
                // (a house of 600 m was drawn in centimetres)
                let longest = b.size.max_element();
                if matches!(scene.kind, Kind::Model) && longest > 250.0 {
                    ui.label(RichText::new(format!("⚠ {}", tr("Very large: is the file in centimetres or millimetres? Choose its unit.", "Очень большой: может, файл в сантиметрах или миллиметрах? Выберите единицу."))).color(pal().warn));
                } else if matches!(scene.kind, Kind::Model) && longest > 0.0 && longest < 0.05 {
                    ui.label(RichText::new(format!("⚠ {}", tr("Very small: is the file in metres while the unit says less? Choose its unit.", "Очень маленький: может, файл в метрах, а единица меньше? Выберите единицу."))).color(pal().warn));
                }
                for w in &b.warnings {
                    ui.label(RichText::new(format!("⚠ {w}")).color(pal().warn));
                }
            } else {
                ui.spinner();
            }
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            egui::ScrollArea::vertical().max_height(side + 70.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(430.0);
                options_ui(ui, cur, &scene);
            });
        });
    });
    ui.separator();
    ui.horizontal(|ui| {
        let ready = cur.built.as_ref().map(|(_, o, ov)| *o == cur.opts && *ov == cur.overrides).unwrap_or(false);
        if ui.add_enabled(ready, egui::Button::new(icons::labelled(Icon::Import, tr("Import", "Импортировать")))).on_hover_text(tr("Write the object into the content folder and pick it to place on the map", "Записать объект в папку контента и выбрать его для установки на карту")).clicked() {
            action = Some(Do::Import);
        }
        if ui.button(icons::labelled(Icon::Close, tr("Cancel", "Отмена"))).on_hover_text(tr("Close without importing", "Закрыть без импорта")).clicked() {
            action = Some(Do::Cancel);
        }
        if more > 0 {
            if ui.button(icons::labelled(Icon::ChevronRight, tr("Skip", "Пропустить"))).on_hover_text(tr("Leave this file out and go on with the next", "Пропустить этот файл и перейти к следующему")).clicked() {
                action = Some(Do::Skip);
            }
            check(ui, same_for_rest, format!("{} ({more})", tr("the same way for the other files", "так же для остальных файлов"))).on_hover_text(tr("Import the files still to come at once, each with the options last used for its kind of file", "Сразу импортировать оставшиеся файлы, каждый с настройками, использованными последними для его типа"));
        }
        if !ready {
            ui.spinner();
        }
    });
    action
}

fn options_ui(ui: &mut egui::Ui, cur: &mut Current, scene: &Scene) {
    let o = &mut cur.opts;
    section(ui, Icon::Objects, tr("Object", "Объект"), true, |ui| {
        prop_row(ui, tr("Name", "Имя"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut cur.name).desired_width(200.0)).on_hover_text(tr("The object's name: its folder and files are named after it (Latin letters, as OMSI 2 needs)", "Имя объекта: по нему называются его папка и файлы (латиницей, как нужно OMSI 2)"));
        });
        prop_row(ui, tr("Folder", "Папка"), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sceneryobjects\\").color(pal().text_dim));
                ui.add(egui::TextEdit::singleline(&mut o.folder).desired_width(150.0)).on_hover_text(tr("Where in the content folder's Sceneryobjects the object goes", "Куда в Sceneryobjects папки контента ляжет объект"));
                if icons::small(ui, Icon::Restart, tr("Back to openMapper\\Imported", "Вернуть openMapper\\Imported")).clicked() {
                    o.folder = DEFAULT_FOLDER.to_string();
                }
            });
        });
        prop_row(ui, tr("Collision", "Столкновения"), |ui| {
            check(ui, &mut o.collision, tr("buses and cars hit it", "автобусы и машины в него врезаются")).on_hover_text(tr("Its meshes are its collision mesh too, and it stands fixed: for walls, kiosks, barriers. Off for what vehicles pass through or over (signs high up, decals).", "Его меши служат и сеткой столкновений, и он закреплён: для стен, киосков, ограждений. Выключите для того, сквозь что проезжают (высокие знаки, декали)."));
        });
    });
    match &scene.kind {
        Kind::Model => model_ui(ui, cur, scene),
        Kind::Picture(t) => picture_ui(ui, &mut cur.opts, t),
        Kind::Drawing(_) => drawing_ui(ui, &mut cur.opts),
    }
    let o = &mut cur.opts;
    section(ui, Icon::Texture, tr("Textures", "Текстуры"), false, |ui| {
        prop_row(ui, tr("Format", "Формат"), |ui| {
            combo(ui, "tex format", &mut o.tex_format, &[(TexFormat::Keep, tr("as they are (PNG if OMSI 2 cannot read them)", "как есть (PNG, если OMSI 2 их не читает)")), (TexFormat::Png, "PNG"), (TexFormat::Dds, tr("DDS, compressed", "DDS, сжатые"))], tr("Copied as they are where OMSI 2 reads their format (.dds .bmp .tga .jpg .png), the others written as PNG; or all as PNG, or as compressed DDS with mipmaps (smallest, loads fastest in OMSI 2)", "Копируются как есть, если OMSI 2 читает их формат (.dds .bmp .tga .jpg .png), остальные пишутся в PNG; или все в PNG, или в сжатый DDS с мип-уровнями (меньше всего места, быстрее грузится в OMSI 2)"));
        });
        prop_row(ui, tr("Power of two", "Степень двойки"), |ui| {
            combo(ui, "pot", &mut o.power_of_two, &[(PowerOfTwo::Off, tr("keep the size", "оставить размер")), (PowerOfTwo::Nearest, tr("nearest", "ближайшая")), (PowerOfTwo::Up, tr("up", "вверх")), (PowerOfTwo::Down, tr("down", "вниз"))], tr("Sides of 256, 512, 1024 ... texels: what OMSI 2 shows sharpest and every graphics card takes", "Стороны 256, 512, 1024 ... текселей: так OMSI 2 показывает чётче всего, и это примет любая видеокарта"));
        });
        prop_row(ui, tr("Largest side", "Наибольшая сторона"), |ui| {
            combo(ui, "max size", &mut o.max_size, &[(0, tr("any", "любая")), (512, "512"), (1024, "1024"), (2048, "2048"), (4096, "4096")], tr("Larger textures are brought down to this size", "Текстуры больше этого размера уменьшаются до него"));
        });
    });
}

fn model_ui(ui: &mut egui::Ui, cur: &mut Current, scene: &Scene) {
    let o = &mut cur.opts;
    section(ui, Icon::Scale, tr("Size and axes", "Размер и оси"), true, |ui| {
        prop_row(ui, tr("Unit", "Единица"), |ui| {
            let auto = match scene.metres_per_unit {
                Some(_) => tr("as the file says", "как в файле"),
                None => tr("metres (the file does not say)", "метры (файл не говорит)"),
            };
            combo(ui, "unit", &mut o.unit, &[(Unit::Auto, auto), (Unit::M, tr("metres", "метры")), (Unit::Cm, tr("centimetres", "сантиметры")), (Unit::Mm, tr("millimetres", "миллиметры")), (Unit::Inch, tr("inches", "дюймы")), (Unit::Foot, tr("feet", "футы"))], tr("What one unit of the file is: the size under the preview shows what comes out", "Чему равна единица файла: размер слева показывает, что получится"));
        });
        prop_row(ui, tr("Scale", "Масштаб"), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut o.scale).range(0.0001..=10000.0).speed(0.01).max_decimals(4).prefix("× ")).on_hover_text(tr("Made this many times larger after the unit", "Увеличивается во столько раз после пересчёта единиц"));
                if icons::small(ui, Icon::Restart, tr("Scale 1", "Масштаб 1")).clicked() {
                    o.scale = 1.0;
                }
            });
        });
        prop_row(ui, tr("Up", "Вверх"), |ui| {
            let file = match scene.up {
                Up::Y => tr("as the file says (Y)", "как в файле (Y)"),
                Up::Z => tr("as the file says (Z)", "как в файле (Z)"),
            };
            combo(ui, "up", &mut o.up, &[(None, file), (Some(Up::Y), tr("Y up (glTF, Maya, most tools)", "Y вверх (glTF, Maya, большинство программ)")), (Some(Up::Z), tr("Z up (Blender, 3ds Max, SketchUp, CAD)", "Z вверх (Blender, 3ds Max, SketchUp, CAD)"))], tr("Which of the file's axes points up: a model lying on its back stands up with the other", "Какая ось файла смотрит вверх: модель, лежащая на спине, встанет при другой"));
        });
        prop_row(ui, tr("Front", "Перед"), |ui| {
            let up = match o.up.unwrap_or(scene.up) {
                Up::Y => glam::Vec3::Y,
                Up::Z => glam::Vec3::Z,
            };
            let mut items: Vec<(Option<Dir>, &str)> = vec![(None, tr("the usual one", "обычный"))];
            items.extend(Dir::ALL.iter().filter(|d| d.vec().dot(up).abs() < 0.5).map(|d| (Some(*d), d.label())));
            combo(ui, "front", &mut o.front, &items, tr("The axis the model's front looks along in the file: it is turned to look south, as an object placed unturned does (the arrow in the preview)", "Ось, вдоль которой в файле смотрит перед модели: модель поворачивается передом на юг, как неповёрнутый объект (стрелка в превью)"));
        });
        prop_row(ui, tr("Origin", "Начало"), |ui| {
            combo(ui, "pivot", &mut o.pivot, &[(Pivot::BottomCentre, tr("bottom centre: stands on the ground", "низ по центру: стоит на земле")), (Pivot::Centre, tr("centre", "центр")), (Pivot::Keep, tr("as in the file", "как в файле"))], tr("Where the object's origin is: the point that is placed where you click and that it turns about", "Где начало координат объекта: точка, которая ставится в место щелчка и вокруг которой он поворачивается"));
        });
        if scene.has_transforms() {
            prop_row(ui, tr("Node transforms", "Трансформы узлов"), |ui| {
                check(ui, &mut o.transforms, tr("apply", "применить")).on_hover_text(tr("Each piece where the file puts it; off: every piece at the origin as it was modelled", "Каждая часть там, куда её ставит файл; выключено: все части в начале координат, как смоделированы"));
            });
        }
    });
    section(ui, Icon::Cube, tr("Geometry", "Геометрия"), true, |ui| {
        prop_row(ui, tr("Meshes", "Меши"), |ui| {
            combo(ui, "grouping", &mut o.grouping, &[(Grouping::Separate, tr("one for each piece", "по одному на часть")), (Grouping::Merge, tr("all in one", "всё в одном")), (Grouping::ByMaterial, tr("one for each material", "по одному на материал"))], tr("How the file's pieces become the object's meshes: separate ones can be hidden, edited and animated on their own; one mesh draws fastest", "Как части файла становятся мешами объекта: отдельные можно скрывать, править и анимировать по одному; один меш рисуется быстрее всего"));
        });
        prop_row(ui, tr("Normals", "Нормали"), |ui| {
            combo(ui, "normals", &mut o.normals, &[(Normals::File, tr("from the file", "из файла")), (Normals::Smooth, tr("recompute smooth", "пересчитать гладкие")), (Normals::Flat, tr("recompute flat", "пересчитать плоские"))], tr("From the file: smooth where its normals are, faces turned to agree with them. Recomputed: from the faces as they wind, smooth up to 60° or all flat.", "Из файла: гладко там, где гладкие его нормали, грани развёрнуты по ним. Пересчитать: по обходу граней, гладко до 60° или всё плоско."));
        });
        prop_row(ui, tr("Faces", "Грани"), |ui| {
            ui.vertical(|ui| {
                check(ui, &mut o.flip_faces, tr("turn inside out", "вывернуть")).on_hover_text(tr("Every face turned round: for a model that shows its inside", "Каждая грань развёрнута: для модели, которая показывает изнанку"));
                check(ui, &mut o.double_sided, tr("both sides", "с двух сторон")).on_hover_text(tr("Every face drawn from both sides (OMSI draws a face only from its front)", "Каждая грань видна с обеих сторон (OMSI рисует грань только с лицевой стороны)"));
            });
        });
        if scene.uv_sets() > 1 {
            prop_row(ui, tr("UV set", "UV-набор"), |ui| {
                let mut items: Vec<(Option<usize>, String)> = vec![(None, tr("the one each texture uses", "тот, что у текстуры").to_string())];
                items.extend((0..scene.uv_sets()).map(|i| (Some(i), format!("UV {i}"))));
                let items: Vec<(Option<usize>, &str)> = items.iter().map(|(v, l)| (*v, l.as_str())).collect();
                combo(ui, "uv set", &mut o.uv_set, &items, tr("The file has several texture layouts; OMSI uses one", "В файле несколько развёрток; OMSI использует одну"));
            });
        }
        if scene.has_colors() {
            prop_row(ui, tr("Vertex colours", "Цвета вершин"), |ui| {
                check(ui, &mut o.vertex_colors, tr("as a colour texture", "как цветная текстура")).on_hover_text(tr("OMSI does not show vertex colours: untextured faces get their colour from a small texture made of the colours used", "OMSI не показывает цвета вершин: нетекстурированные грани берут цвет из маленькой текстуры с используемыми цветами"));
            });
        }
    });
    if !scene.mats.is_empty() {
        egui::CollapsingHeader::new(icons::labelled(Icon::Paint, tr("Materials", "Материалы"))).id_salt("import materials").default_open(scene.mats.len() <= 6).show(ui, |ui| {
            egui::Grid::new("import materials grid").num_columns(3).striped(true).spacing(Vec2::new(10.0, 4.0)).show(ui, |ui| {
                for (i, m) in scene.mats.iter().enumerate() {
                    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0) as u8;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(c(m.color[0]), c(m.color[1]), c(m.color[2])));
                    let tex = m.base.as_ref().map(|t| t.file.as_ref().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| format!("{} ({})", t.stem, tr("in the file", "в файле"))));
                    ui.label(&m.name).on_hover_text(tex.clone().unwrap_or_else(|| tr("no texture", "без текстуры").to_string()));
                    if let Some(v) = cur.overrides.get_mut(i) {
                        let auto = tr("transparency: auto", "прозрачность: авто");
                        combo(ui, &format!("alpha {i}"), v, &[(AlphaMode::Auto, auto), (AlphaMode::Opaque, tr("opaque", "непрозрачный")), (AlphaMode::CutOut, tr("cut out (leaves, fences)", "вырез (листья, заборы)")), (AlphaMode::Blend, tr("see-through (glass)", "полупрозрачный (стекло)"))], tr("How the game treats the material's transparency ([matl_alpha]): auto takes what the file or the texture's alpha says", "Как игра понимает прозрачность материала ([matl_alpha]): авто берёт то, что говорит файл или альфа текстуры"));
                    }
                    ui.end_row();
                }
            });
        });
    }
}

fn alpha_row(ui: &mut egui::Ui, v: &mut AlphaMode) {
    prop_row(ui, tr("Transparency", "Прозрачность"), |ui| {
        combo(ui, "picture alpha", v, &[(AlphaMode::Auto, tr("auto (from the picture)", "авто (по картинке)")), (AlphaMode::Opaque, tr("opaque", "непрозрачный")), (AlphaMode::CutOut, tr("cut out (leaves, fences)", "вырез (листья, заборы)")), (AlphaMode::Blend, tr("see-through (glass)", "полупрозрачный (стекло)"))], tr("How the game treats the picture's alpha: cut out draws a texel or not (sharp edges, no sorting trouble), see-through blends it", "Как игра понимает альфу картинки: вырез либо рисует тексель, либо нет (чёткие края, без проблем сортировки), полупрозрачность смешивает"));
    });
}

fn picture_ui(ui: &mut egui::Ui, o: &mut Options, tex: &super::scene::Texture) {
    let p = &mut o.picture;
    section(ui, Icon::Image, tr("Picture", "Картинка"), true, |ui| {
        prop_row(ui, tr("Made into", "Сделать"), |ui| {
            combo(ui, "picture mode", &mut p.mode, &[(PictureMode::Sign, tr("a sign standing upright", "вертикальную табличку")), (PictureMode::Decal, tr("a decal on the ground", "декаль на земле")), (PictureMode::Standee, tr("a standee cut to its outline", "фигуру по контуру"))], tr("A sign or billboard stands up; a decal lies on the ground (markings, a manhole); a standee is cut to the picture's see-through outline and has a thickness", "Табличка или билборд стоят вертикально; декаль лежит на земле (разметка, люк); фигура вырезана по прозрачному контуру картинки и имеет толщину"));
        });
        let aspect = tex.img.width().max(1) as f32 / tex.img.height().max(1) as f32;
        prop_row(ui, tr("Width", "Ширина"), |ui| {
            if metres(ui, &mut p.width, 0.01..=500.0, tr("Its width in metres", "Ширина в метрах")) && p.keep_aspect {
                p.height = p.width / aspect;
            }
        });
        if p.keep_aspect {
            p.height = p.width / aspect;
        }
        prop_row(ui, tr("Height", "Высота"), |ui| {
            if metres(ui, &mut p.height, 0.01..=500.0, tr("Its height in metres (its depth for a decal)", "Высота в метрах (для декали: глубина)")) && p.keep_aspect {
                p.width = p.height * aspect;
            }
        });
        prop_row(ui, "", |ui| {
            check(ui, &mut p.keep_aspect, tr("keep the picture's proportions", "сохранять пропорции картинки")).on_hover_text(format!("{} {}×{}", tr("The height follows the width as the picture is:", "Высота следует за шириной, как у картинки:"), tex.img.width(), tex.img.height()));
        });
        alpha_row(ui, &mut p.alpha);
        match p.mode {
            PictureMode::Standee => {
                prop_row(ui, tr("Thickness", "Толщина"), |ui| {
                    metres(ui, &mut p.thickness, 0.005..=2.0, tr("How thick the standee is", "Толщина фигуры"));
                });
            }
            _ => {
                prop_row(ui, tr("Sides", "Стороны"), |ui| {
                    check(ui, &mut p.double_sided, tr("seen from both sides", "видна с обеих сторон")).on_hover_text(tr("Its back shows the picture too (mirrored); off: seen from the front only", "С обратной стороны тоже видна картинка (зеркально); выключено: видна только спереди"));
                });
            }
        }
        if p.mode != PictureMode::Decal {
            prop_row(ui, tr("Above the ground", "Над землёй"), |ui| {
                metres(ui, &mut p.lift, 0.0..=100.0, tr("How high its lower edge is: a billboard on its posts", "Высота нижнего края: билборд на столбах"));
            });
        }
    });
}

fn drawing_ui(ui: &mut egui::Ui, o: &mut Options) {
    let d = &mut o.drawing;
    section(ui, Icon::Shapes, tr("Drawing", "Рисунок"), true, |ui| {
        prop_row(ui, tr("Lies", "Положение"), |ui| {
            combo(ui, "drawing mode", &mut d.mode, &[(DrawingMode::Upright, tr("standing up, as a sign", "стоя, как табличка")), (DrawingMode::Flat, tr("flat on the ground", "на земле"))], tr("Standing up faces south; on the ground its top looks north", "Стоя смотрит на юг; на земле верх рисунка смотрит на север"));
        });
        prop_row(ui, tr("Width", "Ширина"), |ui| {
            metres(ui, &mut d.width, 0.01..=1000.0, tr("The drawing's width in metres: its height follows", "Ширина рисунка в метрах: высота следует за ней"));
        });
        prop_row(ui, tr("Thickness", "Толщина"), |ui| {
            metres(ui, &mut d.thickness, 0.0..=50.0, tr("Extruded this thick, holes kept, with walls round each shape; 0: flat", "Выдавливается на эту толщину с сохранением отверстий и стенками вокруг фигур; 0: плоский"));
        });
        prop_row(ui, tr("Lines", "Линии"), |ui| {
            check(ui, &mut d.strokes, tr("the outlines too", "и обводки")).on_hover_text(tr("The drawing's lines (strokes) as well as its filled shapes", "Линии рисунка (обводки), а не только залитые фигуры"));
        });
        if d.thickness <= 0.0 {
            prop_row(ui, tr("Sides", "Стороны"), |ui| {
                check(ui, &mut d.double_sided, tr("seen from both sides", "видна с обеих сторон")).on_hover_text(tr("Its back shows the drawing too (mirrored); off: seen from the front only", "С обратной стороны тоже виден рисунок (зеркально); выключено: виден только спереди"));
            });
        }
    });
}
