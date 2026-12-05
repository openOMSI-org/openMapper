//! The window of a trolleybus wire set: openMapper makes it from a template and a few numbers
//! (the wire's height, spacing and thickness, how it is held, the poles, the pieces at frogs,
//! section breaks and crossings), seen as it will be laid, on a straight, a bend, a frog, a
//! crossing and a junction, while the numbers change; or it names the map maker's own models.
//! Saved, its files are made again, and the map's wire can be laid again with it.

use egui::{RichText, Vec2};

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::theme::pal;
use crate::trolley_kit::{KitDef, KitRef, Scope};
use crate::trolley_preview::{Orbit, Scene, Thumbs};
use crate::trolley_style::{PoleKind, Style, Suspension};
use crate::ui::check;

/// The width of the form beside the view.
const FORM: f32 = 350.0;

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
    /// The pictures of the templates (each its own wire set).
    templates: Vec<Thumbs>,
    /// The big view's look, kept while the set and the scene are the same.
    big: Option<(String, Scene, crate::trolley_preview::Look)>,
    /// The style an own models' set is seen with (its wire spline read once).
    own: Option<(KitDef, Style)>,
    /// The window's place on the screen, and its templates' (tests).
    pub last_rect: Option<egui::Rect>,
    template_rects: Vec<egui::Rect>,
    buttons_rect: Option<egui::Rect>,
}

impl SetEditor {
    pub fn new(r: Option<KitRef>, scope: Scope, def: KitDef) -> SetEditor {
        SetEditor { r, scope, saved: def.clone(), def, text: None, scene: Scene::Straight, orbit: Orbit::default(), thumbs: Thumbs::default(), templates: Vec::new(), big: None, own: None, last_rect: None, template_rects: Vec::new(), buttons_rect: None }
    }

    /// A new set made by openMapper from the first template.
    pub fn made(name: &str) -> SetEditor {
        let def = KitDef { name: name.to_string(), style: Some(Style::default()), ..KitDef::default() };
        let mut e = SetEditor::new(None, Scope::Map, def);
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
    pub fn window(&mut self, ctx: &egui::Context, roots: &Roots, selected: Option<(String, bool)>, uses: bool, message: &mut Option<String>) -> (Option<Done>, bool) {
        let mut open = true;
        let mut done = None;
        let title = format!("{}: {}", tr("Wire set", "Комплект контактной сети"), self.def.name);
        let r = egui::Window::new(icons::labelled(Icon::Cable, &title)).id(egui::Id::new("trolley kit window")).open(&mut open).default_pos([40.0, 70.0]).default_size([960.0, 640.0]).min_width(760.0).resizable(true).show(ctx, |ui| {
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
                        egui::ScrollArea::vertical().id_salt("set form").auto_shrink([false, false]).show(ui, |ui| self.form(ui, roots, &selected, message));
                    });
                    // (a separator only as high as the row: a plain one takes all the window has)
                    ui.add_sized([8.0, h], egui::Separator::default().vertical());
                    ui.allocate_ui_with_layout(Vec2::new(right, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(right);
                        self.seen(ui, roots, h);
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

    /// The left side: what the set is made of.
    fn form(&mut self, ui: &mut egui::Ui, roots: &Roots, selected: &Option<(String, bool)>, message: &mut Option<String>) {
        ui.horizontal(|ui| {
            let made = self.def.style.is_some();
            if ui.selectable_label(made, icons::labelled(Icon::Build, tr("Made by openMapper", "Делает openMapper"))).on_hover_text(tr("openMapper makes the wire spline and the masts, frogs, insulators and crossing pieces from the numbers below, for OMSI 2 and openOMSI", "openMapper сам делает сплайн провода, опоры, стрелки, изоляторы и крестовины по числам ниже, для OMSI 2 и openOMSI")).clicked() && !made {
                self.def.style = Some(Style::default());
                (self.def.wire, self.def.mast, self.def.frog, self.def.insulator, self.def.crossing) = Default::default();
            }
            if ui.selectable_label(!made, icons::labelled(Icon::Folder, tr("My own models", "Мои модели"))).on_hover_text(tr("Name your own wire spline and objects, made in Blender or anywhere and put into the content folder", "Укажите свои сплайн провода и объекты, сделанные в Blender или где угодно и положенные в папку контента")).clicked() && made {
                self.def.style = None;
                (self.def.wire, self.def.mast, self.def.frog, self.def.insulator, self.def.crossing) = Default::default();
            }
        });
        ui.add_space(6.0);
        if self.def.style.is_some() {
            self.made_form(ui);
        } else {
            own_form(ui, &mut self.def, roots, selected, message);
        }
    }

    fn made_form(&mut self, ui: &mut egui::Ui) {
        let presets = crate::trolley_style::presets();
        if self.templates.len() != presets.len() {
            self.templates = presets.iter().map(|_| Thumbs::default()).collect();
        }
        ui.label(RichText::new(tr("Start from", "Начать с")).strong());
        let st = self.def.style.clone().unwrap_or_default();
        self.template_rects.clear();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for (i, (name, help, p)) in presets.iter().enumerate() {
                // (the template looks like the set when only the template's numbers differ)
                let on = st.suspension == p.suspension && st.pole == p.pole && st.pole_color == p.pole_color;
                ui.vertical(|ui| {
                    ui.set_width(76.0);
                    let r = self.templates[i].picture(ui, p, Scene::Straight, Vec2::new(76.0, 50.0), on).on_hover_text(*help);
                    let r = r | ui.add(egui::Label::new(RichText::new(*name).small()).wrap().sense(egui::Sense::click())).on_hover_text(*help);
                    self.template_rects.push(r.rect);
                    if r.clicked() {
                        self.def.style = Some(p.clone());
                    }
                });
            }
        });
        let Some(st) = self.def.style.as_mut() else { return };
        let mut changed = false;
        ui.add_space(8.0);
        group(ui, Icon::Cable, tr("The wire", "Провод"), |ui| grid(ui, "set wire", |ui| {
            row(ui, tr("Height", "Высота"), tr("The wires over the road, at their middle; trolleybus wire hangs 5.5 to 6 m high", "Провода над дорогой (по их середине); троллейбусный провод висит на высоте 5,5–6 м"), |ui| {
                changed |= ui.add(egui::DragValue::new(&mut st.height).range(4.0..=8.0).speed(0.05).suffix(" m")).changed();
            });
            row(ui, tr("Between the wires", "Между проводами"), tr("The distance between the positive and the negative wire (0.6 m almost everywhere; openOMSI's buses take their poles' spread from it)", "Расстояние между плюсовым и минусовым проводом (почти везде 0,6 м)"), |ui| {
                changed |= ui.add(egui::DragValue::new(&mut st.spacing).range(0.3..=1.0).speed(0.01).suffix(" m")).changed();
            });
            row(ui, tr("Thickness", "Толщина"), tr("A wire's thickness as drawn (a contact wire of 100 mm² is about 12 mm)", "Толщина провода на карте (контактный провод 100 мм² около 12 мм)"), |ui| {
                changed |= ui.add(egui::DragValue::new(&mut st.gauge).range(6.0..=30.0).speed(0.2).suffix(" mm")).changed();
            });
            row(ui, tr("Colour", "Цвет"), tr("The wire's colour: copper brown, or grey for old wire", "Цвет провода: медно-коричневый или серый для старого провода"), |ui| {
                changed |= ui.color_edit_button_srgb(&mut st.wire_color).changed();
            });
        }));
        group(ui, Icon::Construction, tr("What holds it", "Чем держится"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for s in Suspension::ALL {
                    if ui.selectable_label(st.suspension == s, s.name()).on_hover_text(s.help()).clicked() {
                        st.suspension = s;
                        changed = true;
                    }
                }
            });
            let held = st.suspension != Suspension::Wires;
            ui.add_enabled_ui(held, |ui| {
                grid(ui, "set supports", |ui| {
                    row(ui, tr("Every", "Через"), tr("Metres between supports on a straight road", "Метров между опорами на прямой дороге"), |ui| {
                        changed |= ui.add(egui::DragValue::new(&mut st.step).range(10.0..=60.0).speed(0.5).suffix(" m")).changed();
                    });
                    row(ui, tr("On bends", "На поворотах"), tr("On a bend the supports stand so close that a straight wire between two strays at most this far off the lane (closer on tighter bends)", "На повороте опоры стоят так часто, чтобы прямой провод между ними отходил от полосы не дальше этого (на крутых поворотах чаще)"), |ui| {
                        ui.label(tr("within", "не дальше"));
                        changed |= ui.add(egui::DragValue::new(&mut st.stray).range(0.05..=1.0).speed(0.01).suffix(" m")).changed();
                    });
                    row(ui, tr("Poles", "Опоры"), tr("What the poles are made of", "Из чего опоры"), |ui| {
                        for k in [PoleKind::Steel, PoleKind::Concrete] {
                            if ui.selectable_label(st.pole == k, k.name()).on_hover_text(tr("The poles' kind", "Вид опор")).clicked() {
                                st.pole = k;
                                changed = true;
                            }
                        }
                    });
                    row(ui, tr("Pole height", "Высота опор"), tr("From the road to the pole's top; it stands at least a little over the arm or span wire", "От дороги до верха опоры; она хоть немного выше кронштейна или поперечины"), |ui| {
                        let least = st.attach() + 0.3;
                        changed |= ui.add(egui::DragValue::new(&mut st.pole_height).range(least..=14.0).speed(0.05).suffix(" m")).changed();
                    });
                    row(ui, tr("From the wires", "От проводов"), tr("From a pole's foot to the middle of the nearest pair of wires, across the road (the pole stands on the footway)", "От основания опоры до середины ближайшей пары проводов поперёк дороги (опора стоит на тротуаре)"), |ui| {
                        changed |= ui.add(egui::DragValue::new(&mut st.reach).range(0.5..=8.0).speed(0.05).suffix(" m")).changed();
                    });
                    row(ui, tr("Pole colour", "Цвет опор"), tr("The poles' and arms' colour", "Цвет опор и кронштейнов"), |ui| {
                        changed |= ui.color_edit_button_srgb(&mut st.pole_color).changed();
                    });
                });
                changed |= check(ui, &mut st.insulators, tr("Insulators on the hangers and arms", "Изоляторы на подвесах и кронштейнах")).on_hover_text(tr("Dark insulators in every hanger, arm and span wire, as real ones have", "Тёмные изоляторы в каждом подвесе, кронштейне и поперечине, как у настоящих")).changed();
            });
        });
        group(ui, Icon::Split, tr("Pieces where the wire meets", "Узлы на проводе"), |ui| {
            changed |= check(ui, &mut st.frog, tr("Frogs", "Стрелки")).on_hover_text(tr("Hung where three spans meet: the wire branches", "Вешаются там, где сходятся три пролёта: провод ветвится")).changed();
            changed |= check(ui, &mut st.section, tr("Section insulators", "Секционные изоляторы")).on_hover_text(tr("Hung where two sections meet: the dead stretch between two substations", "Вешаются на стыке двух секций: мёртвый участок между подстанциями")).changed();
            changed |= check(ui, &mut st.crossing, tr("Crossing pieces", "Крестовины")).on_hover_text(tr("Hung where two wires cross without meeting", "Вешаются там, где два провода пересекаются, не соединяясь")).changed();
            ui.label(RichText::new(tr("They are put by themselves wherever the wire has them, and again after every change.", "Они ставятся сами везде, где они есть на проводе, и заново после каждого изменения.")).small().color(pal().text_dim));
        });
        if changed {
            *st = st.clone().clamped();
        }
    }

    /// The right side: the pieces of street, the big view, what it will be.
    fn seen(&mut self, ui: &mut egui::Ui, roots: &Roots, h: f32) {
        let st = self.style(roots);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for s in Scene::ALL {
                ui.vertical(|ui| {
                    ui.set_width(100.0);
                    let r = self.thumbs.picture(ui, &st, s, Vec2::new(100.0, 64.0), self.scene == s).on_hover_text(s.help());
                    let label = ui.add(egui::Label::new(icons::labelled(s.icon(), s.name())).sense(egui::Sense::click())).on_hover_text(s.help());
                    if r.clicked() || label.clicked() {
                        self.scene = s;
                    }
                });
            }
        });
        let key = st.lines();
        if self.big.as_ref().is_none_or(|b| b.0 != key || b.1 != self.scene) {
            self.big = Some((key, self.scene, crate::trolley_preview::look(&st, self.scene)));
        }
        let (_, _, look) = self.big.as_ref().unwrap();
        let w = ui.available_width().max(320.0);
        crate::trolley_preview::view(ui, Vec2::new(w, (h - 130.0).max(240.0)), look, &mut self.orbit).on_hover_text(self.scene.help());
        let c = look.counts;
        let mut what = vec![st.summary()];
        for (n, one, many) in [(c[1], tr("frog", "стрелка"), tr("frogs", "стрелок")), (c[2], tr("section insulator", "секционный изолятор"), tr("section insulators", "секционных изоляторов")), (c[3], tr("crossing piece", "крестовина"), tr("crossing pieces", "крестовин"))] {
            if n > 0 {
                what.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        ui.label(RichText::new(what.join(" · ")).small());
        if self.def.style.is_none() {
            ui.label(RichText::new(tr("Your own models are not drawn here: the grey posts show where your masts will stand, the wires where your wire spline has them.", "Ваши модели здесь не рисуются: серые столбы показывают, где встанут ваши опоры, провода: где их ставит ваш сплайн провода.")).small().color(pal().text_dim));
        }
        for p in self.def.problems(roots) {
            ui.label(RichText::new(p).small().color(pal().warn));
        }
    }

    /// The style the set is seen with: its own, or for the map maker's models the wire as
    /// their spline has it and posts where the masts go.
    fn style(&mut self, roots: &Roots) -> Style {
        if let Some(st) = &self.def.style {
            return st.clone();
        }
        if self.own.as_ref().is_none_or(|o| o.0 != self.def) {
            self.own = Some((self.def.clone(), own_style(&self.def, roots)));
        }
        self.own.as_ref().unwrap().1.clone()
    }

    fn buttons(&mut self, ui: &mut egui::Ui, uses: bool) -> Option<Done> {
        let mut done = None;
        ui.horizontal(|ui| {
            let dirty = self.dirty();
            let made = self.def.style.is_some();
            if ui.add_enabled(dirty, egui::Button::new(icons::labelled(Icon::Save, tr("Save", "Сохранить")))).on_hover_text(if made { tr("Write the set and make its files (the wire spline, the masts and pieces) in the content folder", "Записать комплект и сделать его файлы (сплайн провода, опоры и узлы) в папке контента") } else { tr("Write the set's file", "Записать файл комплекта") }).on_disabled_hover_text(tr("Nothing changed", "Ничего не изменено")).clicked() {
                done = Some(Done::Save);
            }
            let renew = ui.add_enabled(uses, egui::Button::new(icons::labelled(Icon::Refresh, tr("Save and lay the map's wire again", "Сохранить и переложить провод карты"))));
            if renew.on_hover_text(tr("Save, then lay everything this set laid on the map again as the set now is (its height, supports and pieces), in one undo step", "Сохранить, затем переложить на карте всё, что проложено этим комплектом, как он теперь есть (высота, опоры, узлы), одним шагом отмены")).on_disabled_hover_text(tr("The map's wire is not laid with this set", "Провод карты проложен не этим комплектом")).clicked() {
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

/// A group of the form: a heading and its rows.
fn group(ui: &mut egui::Ui, icon: Icon, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    ui.label(icons::heading(icon, name));
    egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// Rows of names and what they hold.
fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing(Vec2::new(8.0, 5.0)).show(ui, add);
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

/// The style the map maker's own models are seen with.
pub fn own_style(k: &KitDef, roots: &Roots) -> Style {
    let (spacing, height) = k.profile(roots).map(|p| (p.1, p.2)).unwrap_or((0.6, 5.6));
    let has = |f: &str| !f.trim().is_empty();
    Style {
        height,
        spacing,
        suspension: if has(&k.mast) { Suspension::Bracket } else { Suspension::Wires },
        step: k.step,
        reach: k.reach,
        insulators: false,
        frog: has(&k.frog),
        section: has(&k.insulator),
        crossing: has(&k.crossing),
        pole_color: [150, 150, 150],
        ..Style::default()
    }
    .clamped()
}

/// The form of a set of the map maker's own models: their files, how masts stand.
fn own_form(ui: &mut egui::Ui, def: &mut KitDef, roots: &Roots, selected: &Option<(String, bool)>, message: &mut Option<String>) {
    ui.label(RichText::new(tr("Your own models (made in Blender or anywhere, put into the content folder) that show the wire on the map.", "Ваши модели (сделанные в Blender или где угодно и положенные в папку контента), которыми сеть показывается на карте.")).small().color(pal().text_dim));
    let file = |ui: &mut egui::Ui, name: &str, help: &str, v: &mut String, spline: bool, message: &mut Option<String>| {
        ui.label(RichText::new(name).color(pal().text_dim)).on_hover_text(help);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(v).desired_width(170.0).hint_text(tr("none", "нет"))).on_hover_text(help);
            let take = selected.as_ref().filter(|s| s.1 == spline);
            if ui.add_enabled(take.is_some(), egui::Button::new(Icon::Select.text(15.0))).on_hover_text(tr("Take the one selected on the map", "Взять выделенный на карте")).on_disabled_hover_text(if spline { tr("Select a spline of it on the map first", "Сначала выделите такой сплайн на карте") } else { tr("Select such an object on the map first", "Сначала выделите такой объект на карте") }).clicked() {
                *v = take.unwrap().0.clone();
            }
            if icons::small(ui, Icon::Folder, tr("Choose the file", "Выбрать файл")).clicked() {
                let ext = if spline { "sli" } else { "sco" };
                if let Some(p) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_directory(&roots.content).pick_file() {
                    match roots.all().iter().find_map(|r| p.strip_prefix(r).ok()) {
                        Some(rel) => *v = rel.to_string_lossy().replace('/', "\\"),
                        None => *message = Some(tr("The file must lie in the content folder or in OMSI 2's", "Файл должен лежать в папке контента или OMSI 2").into()),
                    }
                }
            }
            if !v.trim().is_empty() && !roots.resolve(v.trim()).is_file() {
                ui.label(RichText::new(Icon::Warning.ch().to_string()).color(pal().warn)).on_hover_text(tr("Not there", "Не найден"));
            }
        });
        ui.end_row();
    };
    egui::Grid::new("own set").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
        file(ui, tr("Wire spline", "Сплайн провода"), tr("A .sli whose profile puts the wires at their height over the road; it is laid along every span", ".sli, профиль которого ставит провода на их высоту над дорогой; кладётся вдоль каждого пролёта"), &mut def.wire, true, message);
        file(ui, tr("Mast", "Опора"), tr("A .sco: its origin at its foot, its arm reaching along its -y to the wire", ".sco: начало координат у основания, кронштейн тянется вдоль -y к проводу"), &mut def.mast, false, message);
        file(ui, tr("Frog", "Стрелка"), tr("A .sco hung where the wire branches: its origin on the wire, y along it", ".sco, висящий там, где провод ветвится: начало координат на проводе, y вдоль него"), &mut def.frog, false, message);
        file(ui, tr("Insulator", "Изолятор"), tr("A .sco hung where two sections meet: its origin on the wire, y along it", ".sco на стыке двух секций: начало координат на проводе, y вдоль него"), &mut def.insulator, false, message);
        file(ui, tr("Crossing", "Крестовина"), tr("A .sco hung where two wires cross: its origin where they cross, y along one of them", ".sco там, где пересекаются два провода: начало координат в точке пересечения, y вдоль одного из них"), &mut def.crossing, false, message);
        row(ui, tr("Masts", "Опоры"), tr("How far apart masts stand along a road, and from the wire they hold", "Как часто стоят опоры вдоль дороги и как далеко от своего провода"), |ui| {
            ui.label(tr("every", "через"));
            ui.add(egui::DragValue::new(&mut def.step).range(5.0..=120.0).speed(0.5).suffix(" m")).on_hover_text(tr("Metres between masts on a straight road", "Метров между опорами на прямой дороге"));
            ui.add(egui::DragValue::new(&mut def.reach).range(0.2..=20.0).speed(0.05).suffix(" m")).on_hover_text(tr("From a mast's foot to its wire, across the road", "От основания опоры до её провода поперёк дороги"));
        });
        row(ui, tr("Mast turned", "Поворот опоры"), tr("For a model whose arm does not reach along its -y: 90 when it reaches along -x, -90 along +x, 180 along +y", "Для модели, у которой кронштейн не вдоль -y: 90, если он вдоль -x, -90 вдоль +x, 180 вдоль +y"), |ui| {
            ui.add(egui::DragValue::new(&mut def.turn).range(-180.0..=180.0).speed(1.0).suffix("°"));
            for (v, l) in [(0.0, "-y"), (90.0, "-x"), (-90.0, "+x"), (180.0, "+y")] {
                if ui.selectable_label(def.turn == v, format!("{} {l}", tr("arm", "кронштейн"))).on_hover_text(tr("Where your mast model's arm points", "Куда направлен кронштейн вашей модели опоры")).clicked() {
                    def.turn = v;
                }
            }
        });
    });
    if let Some((mid, spacing, h)) = def.profile(roots) {
        ui.label(RichText::new(format!("{}: {:.2} m {}, {:.2} m {}, {:+.2} m {}", tr("The wire spline's wires", "Провода сплайна"), h, tr("high", "высота"), spacing, tr("apart", "между ними"), mid, tr("across its line", "от его оси"))).small());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ctx: &egui::Context, e: &mut SetEditor, roots: &Roots, events: Vec<egui::Event>, time: f64) -> Option<Done> {
        let mut done = None;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0))), time: Some(time), events, ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            let mut m = None;
            done = e.window(&ctx, roots, None, false, &mut m).0;
        });
        done
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(icons::fonts());
        ctx
    }

    /// A new set opens whole, with the form beside the view, and can be saved at once.
    #[test]
    fn a_new_set_shows_its_form_and_its_view() {
        let roots = crate::doc::tests::scratch("trolley_set_window");
        let ctx = context();
        let mut e = SetEditor::made("Mine");
        run(&ctx, &mut e, &roots, vec![], 0.0);
        run(&ctx, &mut e, &roots, vec![], 0.1);
        let rect = e.last_rect.expect("the window is drawn");
        assert!(rect.width() >= 720.0 && rect.height() > 450.0, "{rect:?}");
        // (its buttons on the screen, inside the window)
        let b = e.buttons_rect.expect("the buttons are laid out");
        assert!(rect.contains_rect(b) && b.bottom() <= 900.0, "the buttons {b:?} out of the window {rect:?}");
        assert!(e.dirty(), "a new set is there to be saved");
        assert!(e.big.is_some(), "the big view is drawn");
        assert_eq!(e.thumbs.made(), 5);
    }

    /// Clicking a template makes the set that template (its name kept); the pictures follow.
    #[test]
    fn a_template_clicked_becomes_the_set() {
        let roots = crate::doc::tests::scratch("trolley_set_template");
        let ctx = context();
        let mut e = SetEditor::made("Mine");
        run(&ctx, &mut e, &roots, vec![], 0.0);
        run(&ctx, &mut e, &roots, vec![], 0.1);
        let (_, _, want) = crate::trolley_style::presets().remove(1);
        let pos = e.template_rects[1].center();
        for (pressed, t) in [(true, 0.2), (false, 0.25)] {
            run(&ctx, &mut e, &roots, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }], t);
        }
        run(&ctx, &mut e, &roots, vec![], 0.3);
        assert_eq!(e.def.style.as_ref(), Some(&want));
        assert_eq!(e.def.name, "Mine");
    }
}
