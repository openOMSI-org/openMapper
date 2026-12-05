//! The window of a trolleybus wire set: the map maker's own files for each of its roles (the
//! wire spline, a mast or a span wire, a frog, a section insulator, a crossing piece), picked
//! from the content folder's catalogue, from the map or from a file; what is missing said
//! plainly; how far apart supports stand. The set is seen as it will be laid, with those very
//! models, on a straight, a bend, a frog, a crossing and a junction. Saved, the map's wire can
//! be laid again with it.

use egui::{RichText, Vec2};

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::library::{Kind, Library};
use crate::theme::pal;
use crate::trolley_kit::{KitDef, KitRef, Role, Scope};
use crate::trolley_preview::{Models, Orbit, Parts, Scene, Thumbs};
use crate::trolley_style::Suspension;

/// The width of the form beside the view.
const FORM: f32 = 380.0;

/// What the window asks of the one that keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Save,
    /// Save, and lay the map's wire again with it.
    Renew,
    Reveal,
}

/// A wire set being made or changed.
pub struct SetEditor {
    pub r: Option<KitRef>,
    pub scope: Scope,
    pub def: KitDef,
    pub saved: KitDef,
    /// The set's file as text, edited as it is (None: the form is shown).
    pub text: Option<String>,
    scene: Scene,
    orbit: Orbit,
    thumbs: Thumbs,
    models: Models,
    /// The big view's look, kept while the set (and what of it is read) and the scene are the
    /// same.
    big: Option<(String, Scene, crate::trolley_preview::Look)>,
    /// The role whose file is being chosen from the catalogue, and what is searched.
    picking: Option<Role>,
    search: String,
    /// The window's place on the screen and its buttons' (tests).
    pub last_rect: Option<egui::Rect>,
    buttons_rect: Option<egui::Rect>,
}

impl SetEditor {
    pub fn new(r: Option<KitRef>, scope: Scope, def: KitDef) -> SetEditor {
        SetEditor { r, scope, saved: def.clone(), def, text: None, scene: Scene::Straight, orbit: Orbit::default(), thumbs: Thumbs::default(), models: Models::default(), big: None, picking: None, search: String::new(), last_rect: None, buttons_rect: None }
    }

    /// A new set: its files still to be chosen.
    pub fn fresh(name: &str) -> SetEditor {
        let mut e = SetEditor::new(None, Scope::Map, KitDef { name: name.to_string(), ..KitDef::default() });
        // (the wire spline first)
        e.picking = Some(Role::Wire);
        // (nothing saved yet: Save is there to press)
        e.saved = KitDef::default();
        e
    }

    pub fn dirty(&self) -> bool {
        self.def != self.saved || self.r.as_ref().map(|r| r.scope != self.scope).unwrap_or(true)
    }

    /// The window; what it asks for, and whether it is still open. `selected` is the file of
    /// the object or spline selected on the map (and whether it is a spline); `uses` whether
    /// the map's wire is laid with this set.
    #[allow(clippy::too_many_arguments)]
    pub fn window(&mut self, ctx: &egui::Context, roots: &Roots, lib: &Library, assets: Option<&mut crate::assets::Assets>, selected: Option<(String, bool)>, uses: bool, message: &mut Option<String>) -> (Option<Done>, bool) {
        let mut open = true;
        let mut done = None;
        let parts = self.models.get(&self.def, Some(roots), assets).clone();
        let title = format!("{}: {}", tr("Wire set", "Комплект контактной сети"), self.def.name);
        let r = egui::Window::new(icons::labelled(Icon::Cable, &title)).id(egui::Id::new("trolley kit window")).open(&mut open).default_pos([40.0, 70.0]).default_size([980.0, 640.0]).min_width(780.0).resizable(true).show(ctx, |ui| {
            self.head(ui);
            ui.separator();
            if let Some(text) = self.text.as_mut() {
                let r = egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| ui.add(egui::TextEdit::multiline(text).code_editor().desired_width(f32::INFINITY).desired_rows(22))).inner;
                if r.changed() {
                    let name = self.def.name.clone();
                    self.def = KitDef::parse(text);
                    // (the name is the set's file once it is saved)
                    if self.r.is_some() {
                        self.def.name = name;
                    }
                }
            } else {
                // (the window's own height, kept on the screen with its buttons)
                let h = (ui.ctx().content_rect().height() - 250.0).clamp(380.0, 620.0);
                let right = (ui.available_width() - FORM - 20.0).max(360.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(FORM, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(FORM);
                        egui::ScrollArea::vertical().id_salt("set form").auto_shrink([false, false]).show(ui, |ui| self.form(ui, roots, lib, &parts, &selected, message));
                    });
                    // (a separator only as high as the row: a plain one takes all the window has)
                    ui.add_sized([8.0, h], egui::Separator::default().vertical());
                    ui.allocate_ui_with_layout(Vec2::new(right, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(right);
                        self.seen(ui, roots, &parts, h);
                    });
                });
            }
            ui.separator();
            let r = ui.scope(|ui| self.buttons(ui, uses));
            self.buttons_rect = Some(r.response.rect);
            done = r.inner;
        });
        self.last_rect = r.map(|r| r.response.rect);
        (done, open)
    }

    /// The name, where the set is kept, and the text switch.
    fn head(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Name", "Название")).color(pal().text_dim));
            ui.add_enabled(self.r.is_none(), egui::TextEdit::singleline(&mut self.def.name).desired_width(200.0))
                .on_hover_text(tr("What the set is called in the lists", "Как комплект называется в списках"))
                .on_disabled_hover_text(tr("The name is the set's file: make a copy to rename it", "Название: это файл комплекта: чтобы переименовать, сделайте копию"));
            ui.separator();
            ui.label(RichText::new(tr("For", "Для")).color(pal().text_dim));
            ui.radio_value(&mut self.scope, Scope::Map, tr("this map", "этой карты")).on_hover_text(tr("Kept in the map's folder: only this map lists it", "Хранится в папке карты: виден только на этой карте"));
            ui.radio_value(&mut self.scope, Scope::Shared, tr("every map", "всех карт")).on_hover_text(tr("Kept in the content folder: every map can use it", "Хранится в папке контента: доступен всем картам"));
            ui.separator();
            let mut as_text = self.text.is_some();
            if ui.toggle_value(&mut as_text, icons::labelled(Icon::Description, tr("As text", "Как текст"))).on_hover_text(tr("The set's .cfg file as text, to change it by hand", "Файл .cfg комплекта как текст, чтобы менять его вручную")).changed() {
                self.text = as_text.then(|| self.def.text());
            }
        });
    }

    /// The left side: the set's files, what is missing, how supports stand.
    fn form(&mut self, ui: &mut egui::Ui, roots: &Roots, lib: &Library, parts: &Parts, selected: &Option<(String, bool)>, message: &mut Option<String>) {
        ui.label(RichText::new(tr("Your own models (made in Blender or anywhere, put into the content folder) show the wire on the map. Choose a file for each part; a part left empty is not put.", "Провод на карте показывают ваши модели (сделанные в Blender или где угодно и положенные в папку контента). Выберите файл для каждой части; пустая часть не ставится.")).small().color(pal().text_dim));
        ui.add_space(4.0);
        ui.label(icons::heading(Icon::Cable, tr("The set's files", "Файлы комплекта")));
        for role in Role::ALL {
            self.role_row(ui, roots, lib, role, selected, message);
        }
        // what is missing, said once each
        let held = !self.def.mast.trim().is_empty() || !self.def.span.trim().is_empty();
        let mut missing: Vec<&str> = Vec::new();
        for role in Role::ALL {
            let lacks = match role {
                Role::Mast | Role::Span => !held,
                _ => self.def.file(role).is_empty(),
            };
            if lacks && !missing.contains(&role.without()) {
                missing.push(role.without());
            }
        }
        if !missing.is_empty() {
            ui.add_space(4.0);
            egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(icons::heading(Icon::Info, tr("Not in the set yet", "Пока нет в комплекте"))).on_hover_text(tr("Parts left empty are simply not put on the map", "Пустые части просто не ставятся на карту"));
                for m in missing {
                    ui.label(RichText::new(m).small().color(pal().text_dim));
                }
            });
        }
        if let Some((mid, spacing, h)) = parts.profile {
            ui.label(RichText::new(format!("{}: {:.2} m {}, {:.2} m {}, {:+.2} m {}", tr("The wire spline's wires", "Провода сплайна"), h, tr("high", "высота"), spacing, tr("apart", "между ними"), mid, tr("across its line", "от его оси"))).small());
        }
        ui.add_space(8.0);
        ui.label(icons::heading(Icon::Construction, tr("Where supports stand", "Где стоят опоры")));
        let span = !self.def.span.trim().is_empty();
        let d = &mut self.def;
        egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("set supports").num_columns(2).spacing(Vec2::new(8.0, 5.0)).show(ui, |ui| {
                row(ui, tr("Every", "Через"), tr("Metres between supports on a straight road", "Метров между опорами на прямой дороге"), |ui| {
                    ui.add(egui::DragValue::new(&mut d.step).range(5.0..=120.0).speed(0.5).suffix(" m"));
                });
                row(ui, tr("On bends", "На поворотах"), tr("On a bend the supports stand so close that a straight wire between two strays at most this far off the lane (closer on tighter bends)", "На повороте опоры стоят так часто, чтобы прямой провод между ними отходил от полосы не дальше этого (на крутых поворотах чаще)"), |ui| {
                    ui.label(tr("within", "не дальше"));
                    ui.add(egui::DragValue::new(&mut d.stray).range(0.05..=2.0).speed(0.01).suffix(" m"));
                });
                let masts_tip = tr("How your mast stands: how far from the wire it holds, and which way its model's arm reaches", "Как стоит ваша опора: как далеко от своего провода и куда направлен кронштейн её модели");
                let no_masts = tr("A span wire stands in the road's middle: masts are not put", "Поперечина стоит посередине дороги: опоры не ставятся");
                ui.label(RichText::new(tr("Masts", "Опоры")).color(pal().text_dim)).on_hover_text(masts_tip);
                ui.add_enabled_ui(!span, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut d.reach).range(0.2..=20.0).speed(0.05).suffix(" m")).on_hover_text(tr("From a mast's foot to its wire, across the road", "От основания опоры до её провода поперёк дороги"));
                        ui.label(tr("from the wire", "от провода"));
                    });
                })
                .response
                .on_disabled_hover_text(no_masts);
                ui.end_row();
                let turn_tip = tr("For a model whose arm does not reach along its -y: 90 when it reaches along -x, -90 along +x, 180 along +y", "Для модели, у которой кронштейн не вдоль -y: 90, если он вдоль -x, -90 вдоль +x, 180 вдоль +y");
                ui.label(RichText::new(tr("Mast turned", "Поворот опоры")).color(pal().text_dim)).on_hover_text(turn_tip);
                ui.add_enabled_ui(!span, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::DragValue::new(&mut d.turn).range(-180.0..=180.0).speed(1.0).suffix("°")).on_hover_text(turn_tip);
                        for (v, l) in [(0.0, "-y"), (90.0, "-x"), (-90.0, "+x"), (180.0, "+y")] {
                            if ui.selectable_label(d.turn == v, format!("{} {l}", tr("arm", "кронштейн"))).on_hover_text(tr("Where your mast model's arm points", "Куда направлен кронштейн вашей модели опоры")).clicked() {
                                d.turn = v;
                            }
                        }
                    });
                })
                .response
                .on_disabled_hover_text(no_masts);
                ui.end_row();
            });
        });
    }

    /// A role's row: whether its file is there, its name, the file (a click: the catalogue to
    /// choose it from), the one selected on the map, a file on disk, none.
    fn role_row(&mut self, ui: &mut egui::Ui, roots: &Roots, lib: &Library, role: Role, selected: &Option<(String, bool)>, message: &mut Option<String>) {
        let file = self.def.file(role).to_string();
        ui.horizontal(|ui| {
            let (icon, colour, state) = if file.is_empty() {
                (Icon::CheckOff, pal().text_dim, tr("none: not put", "нет: не ставится"))
            } else if roots.resolve(&file).is_file() {
                (Icon::CheckCircle, pal().ok, tr("chosen", "выбрано"))
            } else {
                (Icon::Warning, pal().warn, tr("not there", "не найден"))
            };
            ui.label(RichText::new(icon.ch().to_string()).font(Icon::font(15.0)).color(colour)).on_hover_text(state);
            ui.add_sized([86.0, 18.0], egui::Label::new(RichText::new(role.name()).color(pal().text_dim)).truncate()).on_hover_text(role.help());
            let shown = if file.is_empty() { tr("choose…", "выбрать…").to_string() } else { file.rsplit(['\\', '/']).next().unwrap_or(&file).to_string() };
            let open = self.picking == Some(role);
            let b = ui.add_sized([150.0, 20.0], egui::Button::new(RichText::new(shown).small()).truncate().selected(open));
            if b.on_hover_text(if file.is_empty() { role.help().to_string() } else { format!("{file}\n{}", role.help()) }).clicked() {
                self.picking = if open { None } else { Some(role) };
                self.search.clear();
            }
            let take = selected.as_ref().filter(|s| s.1 == role.spline());
            if ui.add_enabled(take.is_some(), egui::Button::new(Icon::Select.text(14.0)).small()).on_hover_text(tr("Take the one selected on the map", "Взять выделенный на карте")).on_disabled_hover_text(if role.spline() { tr("Select a spline of it on the map first", "Сначала выделите такой сплайн на карте") } else { tr("Select such an object on the map first", "Сначала выделите такой объект на карте") }).clicked() {
                *self.def.file_mut(role) = take.unwrap().0.clone();
            }
            if icons::small(ui, Icon::Folder, tr("Choose the file", "Выбрать файл")).clicked() {
                let ext = if role.spline() { "sli" } else { "sco" };
                if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_directory(&roots.content).pick_file() {
                    match roots.all().iter().find_map(|r| p.strip_prefix(r).ok()) {
                        Some(rel) => *self.def.file_mut(role) = rel.to_string_lossy().replace('/', "\\"),
                        None => *message = Some(tr("The file must lie in the content folder or in OMSI 2's", "Файл должен лежать в папке контента или OMSI 2").into()),
                    }
                }
            }
            if !file.is_empty() && icons::small(ui, Icon::Close, tr("Leave this part out of the set", "Убрать эту часть из комплекта")).clicked() {
                self.def.file_mut(role).clear();
            }
        });
        if self.picking == Some(role) {
            self.catalogue(ui, lib, role);
        }
    }

    /// The catalogue's splines or objects to choose a role's file from: those whose names
    /// look like it first, narrowed by what is typed.
    fn catalogue(&mut self, ui: &mut egui::Ui, lib: &Library, role: Role) {
        egui::Frame::group(ui.style()).inner_margin(4.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(Icon::Search.text(14.0));
                let r = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tr("search the catalogue", "поиск в каталоге")).desired_width(240.0));
                r.on_hover_text(if role.spline() { tr("The content's spline types: type part of a name or a folder", "Типы сплайнов контента: введите часть имени или папки") } else { tr("The content's objects: type part of a name or a folder", "Объекты контента: введите часть имени или папки") });
                if icons::small(ui, Icon::Close, tr("Close the catalogue", "Закрыть каталог")).clicked() {
                    self.picking = None;
                }
            });
            let found = matches(lib, role, &self.search);
            if found.is_empty() {
                ui.label(RichText::new(if lib.scanning { tr("The catalogue is still being read…", "Каталог ещё читается…") } else { tr("Nothing found", "Ничего не найдено") }).small().color(pal().text_dim));
            }
            egui::ScrollArea::vertical().id_salt(("set catalogue", role.name())).max_height(180.0).show(ui, |ui| {
                for (i, liked) in found {
                    let a = &lib.assets[i];
                    let text = RichText::new(format!("{}  ·  {}", a.name, a.dir)).small();
                    let text = if liked { text.color(pal().text_strong) } else { text };
                    if ui.selectable_label(self.def.file(role).eq_ignore_ascii_case(&a.rel), text).on_hover_text(&a.rel).clicked() {
                        *self.def.file_mut(role) = a.rel.clone();
                        self.picking = None;
                    }
                }
            });
        });
    }

    /// The right side: the pieces of street, the big view, what it will be.
    fn seen(&mut self, ui: &mut egui::Ui, roots: &Roots, parts: &Parts, h: f32) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for s in Scene::ALL {
                ui.vertical(|ui| {
                    ui.set_width(100.0);
                    let r = self.thumbs.picture(ui, parts, s, Vec2::new(100.0, 64.0), self.scene == s).on_hover_text(s.help());
                    let label = ui.add(egui::Label::new(icons::labelled(s.icon(), s.name())).sense(egui::Sense::click())).on_hover_text(s.help());
                    if r.clicked() || label.clicked() {
                        self.scene = s;
                    }
                });
            }
        });
        if self.big.as_ref().is_none_or(|b| b.0 != parts.key || b.1 != self.scene) {
            self.big = Some((parts.key.clone(), self.scene, crate::trolley_preview::look(parts, self.scene)));
        }
        let (_, _, look) = self.big.as_ref().unwrap();
        let w = ui.available_width().max(320.0);
        crate::trolley_preview::view(ui, Vec2::new(w, (h - 130.0).max(240.0)), look, &mut self.orbit).on_hover_text(self.scene.help());
        let c = look.counts;
        let mut what = vec![summary(&self.def, parts.profile)];
        for (n, one, many) in [(c[1], tr("frog", "стрелка"), tr("frogs", "стрелок")), (c[2], tr("section insulator", "секционный изолятор"), tr("section insulators", "секционных изоляторов")), (c[3], tr("crossing piece", "крестовина"), tr("crossing pieces", "крестовин"))] {
            if n > 0 {
                what.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        ui.label(RichText::new(what.join(" · ")).small());
        if parts.waiting {
            ui.label(RichText::new(tr("Reading the models… the grey posts stand where they will be", "Модели читаются… серые столбы стоят там, где они будут")).small().color(pal().text_dim));
        }
        for p in self.def.problems(roots) {
            ui.label(RichText::new(p).small().color(pal().warn));
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, uses: bool) -> Option<Done> {
        let mut done = None;
        ui.horizontal(|ui| {
            let dirty = self.dirty();
            if ui.add_enabled(dirty, egui::Button::new(icons::labelled(Icon::Save, tr("Save", "Сохранить")))).on_hover_text(tr("Write the set's file", "Записать файл комплекта")).on_disabled_hover_text(tr("Nothing changed", "Ничего не изменено")).clicked() {
                done = Some(Done::Save);
            }
            let renew = ui.add_enabled(uses, egui::Button::new(icons::labelled(Icon::Refresh, tr("Save and lay the map's wire again", "Сохранить и переложить провод карты"))));
            if renew.on_hover_text(tr("Save, then lay everything this set laid on the map again with its files as they now are (its wire spline, supports and pieces), in one undo step", "Сохранить, затем переложить на карте всё, что проложено этим комплектом, с его нынешними файлами (сплайн провода, опоры, узлы), одним шагом отмены")).on_disabled_hover_text(tr("The map's wire is not laid with this set", "Провод карты проложен не этим комплектом")).clicked() {
                done = Some(Done::Renew);
            }
            if ui.add_enabled(dirty && self.r.is_some(), egui::Button::new(icons::labelled(Icon::Undo, tr("Revert", "Вернуть")))).on_hover_text(tr("Back to the set as it was saved", "Вернуть комплект, как он был сохранён")).clicked() {
                self.def = self.saved.clone();
                self.scope = self.r.as_ref().map(|r| r.scope).unwrap_or(Scope::Map);
                if self.text.is_some() {
                    self.text = Some(self.def.text());
                }
            }
            if self.r.is_some() {
                if ui.button(icons::labelled(Icon::Duplicate, tr("Copy", "Копия"))).on_hover_text(tr("A new set from this one (to rename it, or change it apart)", "Новый комплект из этого (чтобы переименовать или менять отдельно)")).clicked() {
                    self.r = None;
                    self.def.name = format!("{} {}", self.def.name, tr("copy", "копия"));
                }
                if ui.button(icons::labelled(Icon::Folder, tr("Show the file", "Показать файл"))).on_hover_text(tr("The set's .cfg file in the file manager", "Файл .cfg комплекта в файловом менеджере")).clicked() {
                    done = Some(Done::Reveal);
                }
            }
        });
        done
    }
}

/// The catalogue's assets for a role (their places in the library) narrowed by `search`; those
/// whose names look like the role's first (and so marked), at most 300.
fn matches(lib: &Library, role: Role, search: &str) -> Vec<(usize, bool)> {
    let kind = if role.spline() { Kind::Spline } else { Kind::Object };
    let words: &[&str] = match role {
        Role::Wire => &["fahrdraht", "oberleitung", "fahrleitung", "troll", "_ks", "wire", "catenary", "kontakt", "провод"],
        Role::Mast => &["mast", "opor", "опор", "pole", "stange", "ks"],
        Role::Span => &["span", "quer", "попереч", "ks"],
        Role::Frog => &["frog", "weiche", "strel", "стрел", "ks"],
        Role::Insulator => &["insul", "isol", "изол", "trenner", "ks"],
        Role::Crossing => &["cross", "kreuz", "крест", "ks"],
    };
    let typed: Vec<String> = search.split_whitespace().map(|w| w.to_lowercase()).collect();
    let mut out: Vec<(usize, bool)> = lib
        .assets
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == kind && typed.iter().all(|w| a.haystack.contains(w.as_str())))
        .map(|(i, a)| (i, words.iter().any(|w| a.haystack.contains(w))))
        .collect();
    out.sort_by_key(|(i, liked)| (!liked, lib.assets[*i].name.to_lowercase()));
    out.truncate(300);
    out
}

/// What a set lays, in one line.
pub fn summary(k: &KitDef, profile: Option<(f64, f64, f64)>) -> String {
    let st = k.style(profile);
    let wire = match profile {
        Some((_, spacing, h)) => format!("{h:.2} m {}, {spacing:.2} m {}", tr("high", "высота"), tr("apart", "между проводами")),
        None if k.wire.trim().is_empty() => tr("no wire spline", "нет сплайна провода").to_string(),
        None => tr("the wire spline is no pair of wires", "сплайн провода: не пара проводов").to_string(),
    };
    let held = match st.suspension {
        Suspension::Bracket => format!("{} {} {:.0} m", tr("masts", "опоры"), tr("every", "через"), st.step),
        Suspension::Span => format!("{} {} {:.0} m", tr("span wires", "поперечины"), tr("every", "через"), st.step),
        Suspension::Wires => tr("nothing holds it", "ничем не держится").to_string(),
    };
    format!("{wire} · {held}")
}

/// A row: its name (saying what it is when the mouse is on it) and what it holds.
fn row(ui: &mut egui::Ui, name: &str, tip: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(name).color(pal().text_dim)).on_hover_text(tip);
    ui.horizontal(|ui| {
        add(ui);
    })
    .response
    .on_hover_text(tip);
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ctx: &egui::Context, e: &mut SetEditor, roots: &Roots, lib: &Library, time: f64) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0))), time: Some(time), ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            let mut m = None;
            let _ = e.window(&ctx, roots, lib, None, None, false, &mut m);
        });
    }

    /// A new set opens whole, with the form beside the view and its buttons on the screen,
    /// and can be saved at once; its wire spline is the first file asked for.
    #[test]
    fn a_new_set_shows_its_form_and_its_view() {
        let roots = crate::doc::tests::scratch("trolley_set_window");
        let ctx = egui::Context::default();
        ctx.set_fonts(icons::fonts());
        let lib = Library::default();
        let mut e = SetEditor::fresh("Mine");
        run(&ctx, &mut e, &roots, &lib, 0.0);
        run(&ctx, &mut e, &roots, &lib, 0.1);
        let rect = e.last_rect.expect("the window is drawn");
        assert!(rect.width() >= 760.0 && rect.height() > 450.0, "{rect:?}");
        let b = e.buttons_rect.expect("the buttons are laid out");
        assert!(rect.contains_rect(b) && b.bottom() <= 900.0, "the buttons {b:?} out of the window {rect:?}");
        assert!(e.dirty(), "a new set is there to be saved");
        assert!(e.big.is_some(), "the big view is drawn");
        assert_eq!(e.thumbs.made(), 5);
        assert_eq!(e.picking, Some(Role::Wire), "the wire spline is chosen first");
    }

    /// The catalogue offers a role's kind only, those named like it first, narrowed by what
    /// is typed.
    #[test]
    fn the_catalogue_offers_what_fits_a_role() {
        let list = [(Kind::Spline, "Splines\\Roads\\street.sli"), (Kind::Spline, "Splines\\Net\\troll_ks.sli"), (Kind::Object, "Sceneryobjects\\Net\\mast_a.sco"), (Kind::Object, "Sceneryobjects\\Trees\\oak.sco")];
        let mut lib = crate::library::roads_for_tests(&list.map(|(_, rel)| (rel, 0.0)));
        for (a, (kind, rel)) in lib.assets.iter_mut().zip(list) {
            a.kind = kind;
            a.name = rel.rsplit('\\').next().unwrap().to_string();
            a.haystack = rel.to_lowercase();
        }
        let names = |v: Vec<(usize, bool)>| v.into_iter().map(|(i, liked)| (lib.assets[i].name.clone(), liked)).collect::<Vec<_>>();
        let n = |s: &str, l: bool| (lib.assets.iter().find(|a| a.rel.contains(s)).unwrap().name.clone(), l);
        assert_eq!(names(matches(&lib, Role::Wire, "")), vec![n("troll", true), n("street", false)]);
        assert_eq!(names(matches(&lib, Role::Mast, "")), vec![n("mast_a", true), n("oak", false)]);
        assert_eq!(names(matches(&lib, Role::Mast, "trees")), vec![n("oak", false)]);
    }
}
