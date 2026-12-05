//! The Trolleybus wire window (Map menu): the overhead wire trolleybuses run under. The wire
//! is shown on the map with a wire set (`trolley_kit`, made in its own window,
//! `ui_trolley_set`): its wire splines, masts or span wires, frogs, insulators and crossing
//! pieces, which OMSI 2 draws; and it is written as `trolley.txt`, which openOMSI's
//! trolleybuses run on. Wire is laid over the roads clicked in the view or selected (what a
//! click would lay is shown before it is laid), over chosen lanes of a junction, drawn by
//! hand, or read off the map's wire splines; the sections, the switches at its frogs and the
//! insulators between sections are set here, spans and switches picked in the view.

use egui::{RichText, Vec2};
use glam::DVec3;

use crate::doc::Sel;
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::pal;
use crate::trolley::{self, Initial, Lay, Mode, Section};
use crate::trolley_kit::{KitDef, KitRef, Scope};
use crate::trolley_preview::{Scene, Thumbs};
use crate::trolley_style::{Style, Suspension};
use crate::ui::{check, prop_row, Action};
use crate::ui_trolley_set::{Done, SetEditor};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Lay,
    Sections,
    Spans,
    Switches,
}

/// How new wire is laid.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    /// Over the kerb lanes of roads clicked in the view, or selected.
    #[default]
    Roads,
    /// Over chosen lanes of the junction selected.
    Lanes,
    /// Drawn by hand, point by point: a branch off a span makes a frog.
    Hand,
}

/// What needs the models of the roads and objects: done after the window, with the assets.
enum Lay2 {
    /// A span drawn by hand: its points (at the wire's height).
    Drawn(Vec<DVec3>),
    Roads(Vec<Sel>),
    Lanes(Vec<usize>),
    WireSplines,
}

#[derive(Default)]
pub struct TrolleyWindow {
    pub open: bool,
    tab: Tab,
    how: How,
    lay: Option<Lay>,
    /// The street lanes of the one object selected (a junction), read once it is selected
    /// (None inside: not read yet).
    lanes: Option<(Sel, Option<Vec<(usize, Vec<DVec3>)>>)>,
    chosen: Vec<usize>,
    /// The wire set new wire is shown with (its id); none: the wire for openOMSI only.
    kit: Option<String>,
    /// Leave out the set's wire splines / supports.
    no_wires: bool,
    no_masts: bool,
    /// The sets the map can use (read when the window opens, again after a change).
    kits: Option<Vec<(KitRef, KitDef)>>,
    edit: Option<SetEditor>,
    /// A set to open in its window once the map is there (OPENMAPPER_SETTINGS=kit:<id>).
    pending_kit: Option<String>,
    /// The chosen set's pictures, and how it looks (its wire spline read once).
    thumbs: Thumbs,
    look: Option<(Option<String>, Style, Option<f64>)>,
    /// What the ghost in the view was made for (made again when that changes).
    ghost_for: String,
    /// The object or spline selected last: a piece laid for a span picks the span.
    seen_sel: Option<Sel>,
    /// `OPENMAPPER_TROLLEY` was done, and closes the window once it has laid the wire
    /// (checks without a person at the screen).
    env_done: bool,
    close_after: bool,
}

fn way_name(w: &str) -> &'static str {
    match w {
        "branch" => tr("branch", "ответвление"),
        "left" => tr("left", "налево"),
        "right" => tr("right", "направо"),
        _ => tr("straight", "прямо"),
    }
}

/// The style a set is seen with, and the wire's height it fixes (None: the set fixes none).
fn look_of(k: Option<&KitDef>, roots: Option<&crate::install::Roots>) -> (Style, Option<f64>) {
    match (k, roots) {
        (Some(k), _) if k.style.is_some() => {
            let st = k.style.clone().unwrap();
            let h = st.height;
            (st, Some(h))
        }
        (Some(k), Some(r)) => (crate::ui_trolley_set::own_style(k, r), k.profile(r).map(|p| p.2)),
        _ => (Style { suspension: Suspension::Wires, frog: false, section: false, crossing: false, ..Style::default() }, None),
    }
}

impl TrolleyWindow {
    /// Open the window, and a set's window on the set `id` (`map:<name>`, `shared:<name>`;
    /// `new`: a new set).
    pub fn edit_kit(&mut self, id: &str) {
        self.open = true;
        if id == "new" {
            self.edit = Some(SetEditor::made(tr("My wire", "Мой провод")));
            return;
        }
        self.kit = Some(id.to_string());
        self.pending_kit = Some(id.to_string());
    }

    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor, roots: Option<&crate::install::Roots>, mut assets: Option<&mut crate::assets::Assets>, actions: &mut Vec<Action>) {
        ed.wire.show = self.open;
        if !self.open {
            ed.wire.picking = false;
            ed.wire.on_click_roads = false;
            ed.wire.preview.clear();
            ed.wire.ghost.clear();
            ed.wire.ghost_supports.clear();
            self.ghost_for.clear();
            return;
        }
        let Some(doc) = ed.doc.as_ref() else { return };
        if let (Some(id), Some(roots)) = (self.pending_kit.take(), roots) {
            if let (Some(r), Some(k)) = (KitRef::of_id(&id), crate::trolley_kit::load(roots, &doc.dir, &id)) {
                self.edit = Some(SetEditor::new(Some(r.clone()), r.scope, k));
            }
        }
        let kits = self.kits.get_or_insert_with(|| roots.map(|r| crate::trolley_kit::list(r, &doc.dir)).unwrap_or_default()).clone();
        // (a set the map's wire is laid with is the one new wire gets, unless another is chosen)
        if self.kit.is_none() && self.look.is_none() {
            self.kit = doc.traffic.trolley.as_ref().and_then(|w| w.kit.clone());
        }
        let kit_def = self.kit.as_ref().and_then(|i| kits.iter().find(|k| &k.0.id() == i)).map(|k| k.1.clone());
        if self.look.as_ref().is_none_or(|l| l.0 != self.kit) {
            let (st, h) = look_of(kit_def.as_ref(), roots);
            self.look = Some((self.kit.clone(), st, h));
        }
        let lay = self.lay.get_or_insert_with(|| Lay { left_hand: doc.global.left_hand_traffic, ..Default::default() });
        if let Some(h) = self.look.as_ref().and_then(|l| l.2) {
            lay.height = h;
        }
        let before = doc.traffic.trolley.clone();
        let mut wire = before.clone().unwrap_or_default();
        let mut exists = before.is_some();
        let mut lay_req: Option<Lay2> = None;
        // OPENMAPPER_TROLLEY=start[,set:<template>][,roads][,click][,close]: a wire started, a new
        // wire set of that template saved and chosen, laid over every road, roads clicked in the
        // view, the window closed after (checks without a person at the screen; done once the
        // map has roads)
        if !self.env_done && doc.tiles.values().any(|t| !t.tile.splines.is_empty()) {
            self.env_done = true;
            for w in std::env::var("OPENMAPPER_TROLLEY").unwrap_or_default().split(',') {
                match w.trim() {
                    "start" if !exists => {
                        exists = true;
                        wire.sections.push(Section::new(1));
                    }
                    "roads" => lay_req = Some(Lay2::Roads(doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| Sel::Spline(*k, s.id))).collect())),
                    // (the window closed after: the map as the game shows it)
                    "close" => self.close_after = true,
                    "click" => {
                        ed.wire.on_click_roads = true;
                        ed.wire.picking = true;
                    }
                    w if w.starts_with("set:") => {
                        let n: usize = w[4..].parse().unwrap_or(0);
                        let mut presets = crate::trolley_style::presets();
                        let st = presets.swap_remove(n.min(presets.len() - 1)).2;
                        let def = KitDef { name: "Check set".into(), style: Some(st), ..KitDef::default() };
                        let r = KitRef { scope: Scope::Map, stem: "Check_set".into() };
                        if let Some(roots) = roots {
                            match crate::trolley_kit::save(roots, &doc.dir, &r, &def) {
                                Ok(k) => {
                                    self.kit = Some(r.id());
                                    self.kits = Some(vec![(r, k.clone())]);
                                    let (st, h) = look_of(Some(&k), Some(roots));
                                    self.look = Some((self.kit.clone(), st, h));
                                    if let Some(h) = h {
                                        lay.height = h;
                                    }
                                }
                                Err(e) => log::warn!("trolley check set: {e}"),
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let kits = self.kits.clone().unwrap_or_default();
        let kit_def = self.kit.as_ref().and_then(|i| kits.iter().find(|k| &k.0.id() == i)).map(|k| k.1.clone());
        let (style, fixed_height) = self.look.as_ref().map(|l| (l.1.clone(), l.2)).unwrap();
        // a click in the view: lays over the road clicked, adds a point to the span being
        // drawn (on a span's end if it is near one), or picks a switch (at a frog) or a span
        let lift = |c: DVec3| end_or(&wire, c, lay.height);
        ed.wire.next = ed.wire.drawing.as_ref().and(ed.cursor).filter(|_| ed.cursor_in_view).map(lift);
        if let (Some(d), Some(c)) = (ed.wire.drawing.as_mut(), ed.wire.click) {
            d.push(lift(c));
            ed.wire.click = None;
        }
        if let Some(c) = ed.wire.click.take() {
            if ed.wire.on_click_roads {
                match ed.road_at(c.truncate()) {
                    Some((k, id, _)) => lay_req = Some(Lay2::Roads(trolley::road_chain(doc, k, id))),
                    None => ed.toast(tr("No road under the cursor", "Под курсором нет дороги")),
                }
            } else {
                let frog = trolley::joints(&wire).into_iter().filter(|j| j.ends.len() == 3 && j.pos.truncate().distance(c.truncate()) < 4.0).find_map(|j| trolley::switch_at(&wire, j.pos));
                if let Some(i) = frog {
                    ed.wire.switch = Some(i);
                    self.tab = Tab::Switches;
                } else if let Some(i) = trolley::span_near(&wire, c.truncate(), 4.0) {
                    ed.wire.span = Some(i);
                    self.tab = Tab::Spans;
                }
            }
        }
        let doc = ed.doc.as_ref().unwrap();
        // (a mast or wire spline laid for a span, selected on the map, picks its span)
        if ed.selected != self.seen_sel {
            self.seen_sel = ed.selected;
            let id = match ed.selected {
                Some(Sel::Object(_, id)) | Some(Sel::Spline(_, id)) => Some(id),
                _ => None,
            };
            if let Some(i) = id.and_then(|id| wire.spans.iter().position(|s| s.laid.contains(&id))) {
                ed.wire.span = Some(i);
                self.tab = Tab::Spans;
            }
        }
        if ed.wire.span.is_some_and(|i| i >= wire.spans.len()) {
            ed.wire.span = None;
        }
        if ed.wire.switch.is_some_and(|i| i >= wire.switches.len()) {
            ed.wire.switch = None;
        }
        // (the one object selected: its street lanes to lay the wire over)
        let sel = ed.selection();
        let roads: Vec<Sel> = sel.iter().copied().filter(|s| matches!(s, Sel::Spline(..))).collect();
        let object = match sel.as_slice() {
            [s @ Sel::Object(..)] => Some(*s),
            _ => None,
        };
        if self.lanes.as_ref().map(|l| l.0) != object {
            self.chosen.clear();
            self.lanes = object.map(|o| (o, None));
        }
        let _ = doc;
        let mut remove_all = false;
        let mut preview: Vec<Vec<DVec3>> = Vec::new();
        let mut open = self.open;
        let mut new_set = false;
        let mut edit_set: Option<(KitRef, KitDef)> = None;
        let picking = &mut ed.wire.picking;
        let on_click_roads = &mut ed.wire.on_click_roads;
        let drawing = &mut ed.wire.drawing;
        let (span_sel, switch_sel) = (&mut ed.wire.span, &mut ed.wire.switch);
        egui::Window::new(icons::labelled(Icon::Cable, tr("Trolleybus wire", "Контактная сеть троллейбуса"))).id(egui::Id::new("trolley wire")).open(&mut open).default_pos([330.0, 90.0]).default_size([480.0, 600.0]).resizable(true).show(ctx, |ui| {
            if !exists {
                ui.label(RichText::new(tr("The overhead wire trolleybuses run under. openMapper lays its wire splines, masts and frogs on the map, which OMSI 2 shows, and writes trolley.txt beside the map, which openOMSI's trolleybuses run on.", "Контактная сеть, под которой ездят троллейбусы. openMapper кладёт на карту сплайны провода, опоры и стрелки, которые показывает OMSI 2, и пишет рядом с картой trolley.txt, по которому ездят троллейбусы openOMSI.")).color(pal().text_dim));
                ui.add_space(8.0);
                if ui.button(icons::labelled(Icon::Add, tr("Start a wire for this map", "Начать контактную сеть карты"))).on_hover_text(tr("Make the map's wire with its first section; then lay it over roads", "Создать сеть карты с первой секцией; затем проложить её над дорогами")).clicked() {
                    exists = true;
                    wire.sections.push(Section::new(1));
                }
                if ui.button(icons::labelled(Icon::Import, tr("Read the map's wire splines", "Взять провода из сплайнов карты"))).on_hover_text(tr("A map made for OMSI 2 already drawing its wire with splines (a pair of thin wires): a span along each, as openOMSI reads them", "Карта для OMSI 2, на которой провод уже нарисован сплайнами (пара тонких проводов): пролёт вдоль каждого, как их читает openOMSI")).clicked() {
                    exists = true;
                    wire.sections.push(Section::new(1));
                    lay_req = Some(Lay2::WireSplines);
                }
                return;
            }
            ui.horizontal(|ui| {
                for (t, icon, name, tip) in [
                    (Tab::Lay, Icon::Cable, tr("Lay", "Укладка"), tr("The wire set and laying the wire", "Комплект и укладка провода")),
                    (Tab::Sections, Icon::Bolt, tr("Sections", "Секции"), tr("Stretches fed by one substation, and the insulators between them", "Участки от одной подстанции и изоляторы между ними")),
                    (Tab::Spans, Icon::Line, tr("Spans", "Пролёты"), tr("The pieces of wire laid: picked in the view or in the list", "Проложенные куски провода: выбираются в окне вида или в списке")),
                    (Tab::Switches, Icon::Split, tr("Switches", "Стрелки"), tr("How each frog is set: by current, indicator, radio or fixed", "Как переводится каждая стрелка: током, указателем поворота, по радио или неподвижна")),
                ] {
                    if ui.selectable_label(self.tab == t, icons::labelled(icon, name)).on_hover_text(tip).clicked() {
                        self.tab = t;
                    }
                }
                ui.separator();
                let b = egui::Button::new(icons::labelled(Icon::Select, tr("Pick", "Выбор"))).selected(*picking && !*on_click_roads);
                if ui.add(b).on_hover_text(tr("A click in the view picks a span or a switch (yellow dot)", "Клик в окне вида выбирает пролёт или стрелку (жёлтая точка)")).clicked() {
                    *picking = !(*picking && !*on_click_roads);
                    *on_click_roads = false;
                    *drawing = None;
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| match self.tab {
                Tab::Lay => {
                    // the wire set: its picture, what it is, the others, a new one
                    ui.label(icons::heading(Icon::Cable, tr("Wire set", "Комплект")));
                    egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.thumbs.picture(ui, &style, Scene::Straight, Vec2::new(120.0, 76.0), false).on_hover_text(tr("The chosen set on a straight street, as it will be laid", "Выбранный комплект на прямой улице, как он будет проложен"));
                            ui.vertical(|ui| {
                                let name = |id: &Option<String>| match id.as_ref().and_then(|i| kits.iter().find(|k| &k.0.id() == i)) {
                                    Some((r, k)) => format!("{}{}", k.name, if r.scope == Scope::Shared { tr(" (every map)", " (все карты)") } else { "" }),
                                    None => tr("None: the wire for openOMSI only", "Нет: провод только для openOMSI").to_string(),
                                };
                                egui::ComboBox::from_id_salt("trolley kit").selected_text(name(&self.kit)).width(230.0).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.kit, None, name(&None)).on_hover_text(tr("Nothing is laid on the map: trolley.txt alone, for openOMSI", "На карту ничего не кладётся: только trolley.txt для openOMSI"));
                                    for (r, _) in kits.iter() {
                                        ui.selectable_value(&mut self.kit, Some(r.id()), name(&Some(r.id())));
                                    }
                                })
                                .response
                                .on_hover_text(tr("The wire set new wire is laid with", "Комплект, которым прокладывается новый провод"));
                                match &kit_def {
                                    Some(k) => {
                                        ui.label(RichText::new(style.summary()).small());
                                        if k.style.is_none() {
                                            ui.label(RichText::new(tr("Your own models", "Ваши модели")).small().color(pal().text_dim));
                                        }
                                    }
                                    None => {
                                        ui.label(RichText::new(tr("Nothing shows the wire on the map. Make a wire set: openMapper makes the wire, masts and frogs for OMSI 2 and openOMSI.", "Провод на карте ничем не показан. Сделайте комплект: openMapper сам сделает провод, опоры и стрелки для OMSI 2 и openOMSI.")).small().color(pal().text_dim));
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if ui.button(icons::labelled(Icon::AddBox, tr("New set", "Новый комплект"))).on_hover_text(tr("Make a wire set from a template, seen as it will be laid", "Сделать комплект из шаблона и увидеть его таким, каким он будет проложен")).clicked() {
                                        new_set = true;
                                    }
                                    let chosen = self.kit.as_ref().and_then(|i| kits.iter().find(|k| &k.0.id() == i)).cloned();
                                    if ui.add_enabled(chosen.is_some(), egui::Button::new(icons::labelled(Icon::Tune, tr("Change", "Изменить")))).on_hover_text(tr("Change this set: its height, supports, pieces; then lay the map's wire again with it", "Изменить этот комплект: высоту, опоры, узлы; затем переложить им провод карты")).on_disabled_hover_text(tr("Choose a set first", "Сначала выберите комплект")).clicked() {
                                        edit_set = chosen;
                                    }
                                });
                            });
                        });
                        if let Some(k) = &kit_def {
                            ui.horizontal(|ui| {
                                let mut wires = !self.no_wires;
                                ui.add_enabled_ui(!k.wire.trim().is_empty() || k.style.is_some(), |ui| check(ui, &mut wires, tr("its wire splines", "его сплайны провода")).on_hover_text(tr("Lay the set's wire spline along the new wire (OMSI 2 draws it)", "Класть сплайн провода комплекта вдоль нового провода (его рисует OMSI 2)")));
                                self.no_wires = !wires;
                                let holds = style.suspension != Suspension::Wires;
                                let mut masts = !self.no_masts && holds;
                                ui.add_enabled_ui(holds, |ui| check(ui, &mut masts, tr("its supports", "его опоры")).on_hover_text(tr("Put the set's masts or span wires along roads", "Ставить опоры или поперечины комплекта вдоль дорог"))).response.on_disabled_hover_text(tr("The set has no supports", "В комплекте нет опор"));
                                if holds {
                                    self.no_masts = !masts;
                                }
                            });
                            for p in roots.map(|r| k.problems(r)).unwrap_or_default() {
                                ui.label(RichText::new(p).small().color(pal().warn));
                            }
                        }
                    });
                    ui.add_space(8.0);
                    // what to lay, and how
                    ui.label(icons::heading(Icon::Road, tr("Lay", "Проложить")));
                    ui.horizontal(|ui| {
                        for (h, scene, name, tip) in [
                            (How::Roads, Scene::Curve, tr("Along roads", "Вдоль дорог"), tr("Over the kerb lane of roads, following their bends: click roads in the view, or lay over the roads selected", "Над крайней полосой дорог, по их изгибам: кликайте дороги в окне вида или проложите над выделенными")),
                            (How::Lanes, Scene::Junction, tr("Junction", "Перекрёсток"), tr("Over the lanes of a junction you tick: turns that leave or join the line get frogs", "Над отмеченными полосами перекрёстка: повороты с линии и на неё получают стрелки")),
                            (How::Hand, Scene::Frog, tr("By hand", "Вручную"), tr("Draw a span point by point; started or ended on a span's middle it branches off with a frog", "Нарисуйте пролёт по точкам; начатый или законченный на середине пролёта ответвляется со стрелкой")),
                        ] {
                            ui.vertical(|ui| {
                                ui.set_width(104.0);
                                let r = self.thumbs.picture(ui, &style, scene, Vec2::new(104.0, 66.0), self.how == h).on_hover_text(tip);
                                let l = ui.selectable_label(self.how == h, name).on_hover_text(tip);
                                if (r.clicked() || l.clicked()) && self.how != h {
                                    self.how = h;
                                    *on_click_roads = false;
                                    *picking = false;
                                    *drawing = None;
                                }
                            });
                        }
                    });
                    ui.label(RichText::new(tr("Frogs, section insulators and crossing pieces are put by themselves where the wire has them.", "Стрелки, секционные изоляторы и крестовины ставятся сами там, где они есть на проводе.")).small().color(pal().text_dim));
                    ui.add_space(4.0);
                    egui::Grid::new("trolley lay").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
                        prop_row(ui, tr("Height", "Высота"), |ui| match fixed_height {
                            Some(h) => {
                                ui.label(format!("{h:.2} m")).on_hover_text(tr("The wire set's height: change it in the set", "Высота комплекта: меняется в комплекте"));
                            }
                            None => {
                                ui.add(egui::DragValue::new(&mut lay.height).range(3.5..=9.0).speed(0.05).suffix(" m")).on_hover_text(tr("The wires over the road surface", "Провода над покрытием дороги"));
                            }
                        });
                        if self.how == How::Roads {
                            prop_row(ui, tr("Lanes", "Полосы"), |ui| {
                                let names = [tr("the kerb lane each way", "крайняя полоса в обе стороны"), tr("the way the road runs", "по направлению дороги"), tr("against the road's way", "против направления дороги")];
                                egui::ComboBox::from_id_salt("trolley ways").selected_text(names[lay.ways as usize]).show_ui(ui, |ui| {
                                    for (i, n) in names.iter().enumerate() {
                                        ui.selectable_value(&mut lay.ways, i as u8, *n);
                                    }
                                })
                                .response
                                .on_hover_text(tr("Which lanes of a road get the wire: both ways, or one", "Над какими полосами дороги провод: в обе стороны или в одну"));
                            });
                        }
                        prop_row(ui, tr("Section", "Секция"), |ui| section_combo(ui, "lay section", &wire.sections, &mut lay.section));
                    });
                    ui.add_space(6.0);
                    match self.how {
                        How::Roads => {
                            let on = *picking && *on_click_roads;
                            let b = egui::Button::new(icons::labelled(Icon::Select, tr("Click roads in the view", "Кликайте дороги в окне вида"))).selected(on);
                            if ui.add(b).on_hover_text(tr("While on, the road under the cursor shows the wire it would get (light blue); a click lays it over the whole road, up to its junctions", "Пока включено, дорога под курсором показывает провод, который получит (голубым); клик прокладывает его над всей дорогой до перекрёстков")).clicked() {
                                *on_click_roads = !on;
                                *picking = !on;
                                *drawing = None;
                            }
                            let n = roads.len();
                            if ui.add_enabled(n > 0, egui::Button::new(icons::labelled(Icon::Road, &format!("{} ({n})", tr("Over the selected roads", "Над выбранными дорогами"))))).on_hover_text(tr("Lay the wire over the roads selected now (shown light blue in the view)", "Проложить провод над выделенными сейчас дорогами (голубым в окне вида)")).on_disabled_hover_text(tr("Select roads in the view first (double-click: a whole road)", "Сначала выберите дороги в окне вида (двойной клик: вся дорога)")).clicked() {
                                lay_req = Some(Lay2::Roads(roads.clone()));
                            }
                        }
                        How::Lanes => match &self.lanes {
                            Some((_, Some(lanes))) => {
                                ui.label(RichText::new(tr("Tick the lanes of the selected junction the wire goes over. Three spans meeting make a frog.", "Отметьте полосы выбранного перекрёстка, над которыми пройдёт провод. Три сходящихся пролёта: стрелка.")).small().color(pal().text_dim));
                                if lanes.is_empty() {
                                    ui.label(RichText::new(tr("It has no street lanes.", "У него нет полос для машин.")).color(pal().text_dim));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    for (idx, pts) in lanes {
                                        let mut on = self.chosen.contains(idx);
                                        let r = check(ui, &mut on, format!("{} {idx}", tr("lane", "полоса"))).on_hover_text(tr("Shown white in the view", "Показана белым в окне вида"));
                                        if r.changed() {
                                            if on { self.chosen.push(*idx) } else { self.chosen.retain(|x| x != idx) }
                                        }
                                        if r.hovered() || on {
                                            preview.push(pts.clone());
                                        }
                                    }
                                });
                                if ui.add_enabled(!self.chosen.is_empty(), egui::Button::new(icons::labelled(Icon::Junction, tr("Over the ticked lanes", "Над отмеченными полосами")))).on_hover_text(tr("Lay the wire over the lanes ticked", "Проложить провод над отмеченными полосами")).on_disabled_hover_text(tr("Tick lanes first", "Сначала отметьте полосы")).clicked() {
                                    lay_req = Some(Lay2::Lanes(self.chosen.clone()));
                                }
                            }
                            _ => {
                                ui.label(RichText::new(tr("Select one junction in the view to lay the wire over its lanes.", "Выберите один перекрёсток в окне вида, чтобы проложить провод над его полосами.")).small().color(pal().text_dim));
                            }
                        },
                        How::Hand => match drawing.as_ref().map(|d| d.len()) {
                            None => {
                                if ui.button(icons::labelled(Icon::Line, tr("Draw a span", "Нарисовать пролёт"))).on_hover_text(tr("Click its points in the view; started or ended on a span's end it joins it, on a span's middle it branches off there (a frog)", "Кликайте его точки в окне вида; начатый или законченный на конце пролёта присоединяется к нему, на середине: ответвляется (стрелка)")).clicked() {
                                    *drawing = Some(Vec::new());
                                    *picking = false;
                                    *on_click_roads = false;
                                }
                            }
                            Some(n) => {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("{n} {}", tr("points: click the next in the view", "точек: кликните следующую в окне вида"))).color(pal().accent));
                                    if ui.add_enabled(n >= 2, egui::Button::new(icons::labelled(Icon::Check, tr("Finish", "Готово")))).on_hover_text(tr("Lay the span drawn", "Проложить нарисованный пролёт")).on_disabled_hover_text(tr("A span needs two points", "Пролёту нужны две точки")).clicked() {
                                        lay_req = drawing.take().map(Lay2::Drawn);
                                    }
                                    if ui.button(icons::labelled(Icon::Close, tr("Cancel", "Отмена"))).on_hover_text(tr("Leave the span undrawn", "Отменить рисование пролёта")).clicked() {
                                        *drawing = None;
                                    }
                                });
                            }
                        },
                    }
                    ui.add_space(10.0);
                    egui::CollapsingHeader::new(icons::labelled(Icon::Bolt, tr("Network", "Сеть"))).id_salt("trolley network").show(ui, |ui| {
                        egui::Grid::new("trolley net").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
                            prop_row(ui, tr("Voltage", "Напряжение"), |ui| {
                                ui.add(egui::DragValue::new(&mut wire.voltage).range(100.0..=3000.0).speed(5.0).suffix(" V")).on_hover_text(tr("The line's nominal voltage (600 V in most cities)", "Номинальное напряжение сети (в большинстве городов 600 В)"));
                            });
                            prop_row(ui, tr("Wire spacing", "Между проводами"), |ui| {
                                ui.add(egui::DragValue::new(&mut wire.spacing).range(0.2..=2.0).speed(0.01).suffix(" m")).on_hover_text(tr("The distance between the two wires the game's poles run on", "Расстояние между двумя проводами, по которым идут штанги в игре"));
                            });
                            prop_row(ui, tr("Roughness", "Неровность"), |ui| {
                                ui.add(egui::DragValue::new(&mut wire.roughness).range(0.0..=0.05).speed(0.0001).max_decimals(4).suffix(" m")).on_hover_text(tr("How uneven the contact wire is: worn or icy wire 0.003 and more", "Неровность провода: изношенный или обледенелый: 0.003 и больше"));
                            });
                        });
                        if ui.button(icons::labelled(Icon::Import, tr("Read the map's wire splines", "Взять провода из сплайнов карты"))).on_hover_text(tr("Splines drawn as a pair of wires (trolleybus maps made for OMSI 2): a span along each, as the game reads them", "Сплайны в виде пары проводов (троллейбусные карты для OMSI 2): пролёт вдоль каждого, как их читает игра")).clicked() {
                            lay_req = Some(Lay2::WireSplines);
                        }
                        if ui.button(icons::labelled(Icon::Delete, tr("Delete the whole wire", "Удалить всю контактную сеть"))).on_hover_text(tr("Everything laid goes; trolley.txt goes with the next save, and the game reads the map's wire splines again (undo brings it back)", "Всё проложенное удаляется; trolley.txt будет удалён при сохранении, и игра снова возьмёт провода из сплайнов (отмена всё вернёт)")).clicked() {
                            remove_all = true;
                        }
                    });
                }
                Tab::Sections => {
                    ui.label(RichText::new(tr("Stretches fed by one substation. Where two meet there is a dead stretch (an insulator).", "Участки от одной подстанции. Где они встречаются: мёртвый участок (изолятор).")).small().color(pal().text_dim));
                    let mut drop = None;
                    for (i, c) in wire.sections.iter_mut().enumerate() {
                        let used = wire.spans.iter().filter(|s| s.section == c.id).count();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}", c.id)).strong());
                            ui.add(egui::TextEdit::singleline(&mut c.name).hint_text(tr("name", "название")).desired_width(110.0)).on_hover_text(tr("The section's name (its substation, say)", "Название секции (например, её подстанции)"));
                            check(ui, &mut c.live, tr("live", "под током")).on_hover_text(tr("A substation feeds it; off: a dead section", "Её питает подстанция; выключено: секция без тока"));
                            ui.add(egui::DragValue::new(&mut c.feeder_ohm).range(0.0..=5.0).speed(0.005).max_decimals(3).suffix(" Ω")).on_hover_text(tr("The feeder's resistance: the voltage drops with the current", "Сопротивление фидера: напряжение падает с током"));
                            ui.add(egui::DragValue::new(&mut c.regen_kw).range(0.0..=2000.0).speed(1.0).suffix(" kW")).on_hover_text(tr("Power the feeder takes back from a braking bus", "Мощность, которую фидер принимает от тормозящего троллейбуса"));
                            ui.label(RichText::new(format!("{used} {}", tr("spans", "пролётов"))).small().color(pal().text_dim));
                            if used == 0 && icons::small(ui, Icon::Delete, tr("Delete the section (no span is in it)", "Удалить секцию (в ней нет пролётов)")).clicked() {
                                drop = Some(i);
                            }
                        });
                    }
                    if let Some(i) = drop {
                        wire.sections.remove(i);
                    }
                    if ui.button(icons::labelled(Icon::Add, tr("Add a section", "Добавить секцию"))).on_hover_text(tr("A new section; choose it under Lay for the wire laid next", "Новая секция; выберите её в «Укладке» для следующего провода")).clicked() {
                        let id = wire.sections.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                        wire.sections.push(Section::new(id));
                    }
                    let js = trolley::joints(&wire);
                    let breaks = trolley::section_breaks(&wire, &js);
                    if !breaks.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new(tr("Insulators (where sections meet)", "Изоляторы (стыки секций)")).strong());
                        for (p, len, stored) in breaks {
                            ui.horizontal(|ui| {
                                let mut l = len;
                                ui.label(format!("{:.0}, {:.0}", p.x, p.y));
                                if ui.add(egui::DragValue::new(&mut l).range(0.0..=20.0).speed(0.05).suffix(tr(" m dead", " м без тока"))).on_hover_text(tr("How long the dead stretch is", "Длина участка без тока")).changed() {
                                    match stored {
                                        Some(i) => wire.insulators[i].length = l,
                                        None => wire.insulators.push(trolley::Insulator { pos: p, length: l }),
                                    }
                                }
                                if icons::small(ui, Icon::Search, tr("Go there", "Перейти")).clicked() {
                                    actions.push(Action::LookAt(p.truncate()));
                                }
                            });
                        }
                    }
                }
                Tab::Spans => {
                    let total: f64 = wire.spans.iter().map(|s| s.length()).sum();
                    ui.label(RichText::new(format!("{} {} · {:.2} km", wire.spans.len(), tr("spans", "пролётов"), total / 1000.0)).color(pal().text_dim));
                    if let Some(i) = *span_sel {
                        let mut drop = false;
                        let set = wire.kit.as_ref().and_then(|id| kits.iter().find(|k| &k.0.id() == id)).cloned();
                        let sp = &mut wire.spans[i];
                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("{} {i} · {:.1} m · {} {}", tr("Span", "Пролёт"), sp.length(), sp.points.len(), tr("points", "точек"))).strong().color(pal().accent));
                        if !sp.laid.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{} {} {}", sp.laid.len(), tr("pieces laid with", "частей проложено комплектом"), set.as_ref().map(|s| s.1.name.as_str()).unwrap_or("?"))).small().color(pal().text_dim));
                                if let Some((r, k)) = &set && icons::small(ui, Icon::Tune, tr("Change the wire set it is laid with", "Изменить комплект, которым он проложен")).clicked() {
                                    edit_set = Some((r.clone(), k.clone()));
                                }
                            });
                        }
                        egui::Grid::new("trolley span").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
                            prop_row(ui, tr("Section", "Секция"), |ui| section_combo(ui, "span section", &wire.sections, &mut sp.section));
                            prop_row(ui, tr("Spacing", "Между проводами"), |ui| {
                                let mut own = sp.spacing.is_some();
                                if check(ui, &mut own, tr("its own", "своё")).on_hover_text(tr("This span's own distance between the wires, not the network's", "Своё расстояние между проводами у этого пролёта, а не сети")).changed() {
                                    sp.spacing = own.then_some(wire.spacing);
                                }
                                if let Some(v) = sp.spacing.as_mut() {
                                    ui.add(egui::DragValue::new(v).range(0.2..=2.0).speed(0.01).suffix(" m"));
                                }
                            });
                            prop_row(ui, tr("Height", "Высота"), |ui| {
                                let mut dz = 0.0;
                                if ui.add(egui::DragValue::new(&mut dz).speed(0.02).prefix("± ").suffix(" m")).on_hover_text(tr("Drag: the whole span up or down", "Тяните: весь пролёт вверх или вниз")).changed() {
                                    for p in sp.points.iter_mut() {
                                        p.z += dz;
                                    }
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            if ui.button(icons::labelled(Icon::Reverse, tr("Reverse", "Развернуть"))).on_hover_text(tr("The span the other way: the positive wire is on the right of its way", "Пролёт в другую сторону: плюсовой провод справа по его ходу")).clicked() {
                                sp.points.reverse();
                            }
                            if ui.button(icons::labelled(Icon::Search, tr("Go there", "Перейти"))).on_hover_text(tr("The view goes to the span", "Вид переходит к пролёту")).clicked() {
                                if let Some(p) = sp.points.get(sp.points.len() / 2) {
                                    actions.push(Action::LookAt(p.truncate()));
                                }
                            }
                            if ui.button(icons::labelled(Icon::Delete, tr("Delete", "Удалить"))).on_hover_text(tr("The span goes, with the wire splines and supports laid for it", "Пролёт удаляется вместе с проложенными для него сплайнами провода и опорами")).clicked() {
                                drop = true;
                            }
                        });
                        if drop {
                            wire.spans.remove(i);
                            *span_sel = None;
                        }
                    } else {
                        ui.label(RichText::new(tr("Pick a span in the view (Pick), select a mast or wire laid for it, or choose it in the list.", "Выберите пролёт в окне вида («Выбор»), выделите проложенную для него опору или провод или выберите его в списке.")).small().color(pal().text_dim));
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("trolley spans").max_height(220.0).show(ui, |ui| {
                        for (i, sp) in wire.spans.iter().enumerate() {
                            if ui.selectable_label(*span_sel == Some(i), format!("{i}: {} {} · {:.0} m", tr("section", "секция"), sp.section, sp.length())).on_hover_text(tr("Pick it and go there", "Выбрать и перейти к нему")).clicked() {
                                *span_sel = Some(i);
                                if let Some(p) = sp.points.get(sp.points.len() / 2) {
                                    actions.push(Action::LookAt(p.truncate()));
                                }
                            }
                        }
                    });
                }
                Tab::Switches => {
                    ui.label(RichText::new(tr("A switch where three spans meet (yellow in the view). Every frog gets one.", "Стрелка там, где сходятся три пролёта (жёлтая точка в окне вида). Она есть у каждой развилки.")).small().color(pal().text_dim));
                    egui::ScrollArea::vertical().id_salt("trolley switches").max_height(160.0).show(ui, |ui| {
                        if wire.switches.is_empty() {
                            ui.label(RichText::new(tr("No frogs yet: lay three spans meeting in one point (a branch).", "Развилок пока нет: проложите три пролёта, сходящихся в одной точке (ответвление).")).color(pal().text_dim));
                        }
                        for (i, s) in wire.switches.iter().enumerate() {
                            let name = if s.name.trim().is_empty() { format!("{} {i}", tr("Switch", "Стрелка")) } else { s.name.clone() };
                            if ui.selectable_label(*switch_sel == Some(i), format!("{name} · {} · {}", s.mode.name(), s.initial.name())).on_hover_text(tr("Pick it and go there", "Выбрать и перейти к ней")).clicked() {
                                *switch_sel = Some(i);
                                actions.push(Action::LookAt(s.pos.truncate()));
                            }
                        }
                    });
                    if let Some(i) = *switch_sel {
                        ui.separator();
                        switch_editor(ui, &mut wire.switches[i]);
                        if ui.button(icons::labelled(Icon::Search, tr("Go there", "Перейти"))).on_hover_text(tr("The view goes to the switch", "Вид переходит к стрелке")).clicked() {
                            actions.push(Action::LookAt(wire.switches[i].pos.truncate()));
                        }
                    }
                }
            });
            let problems = trolley::problems(&wire);
            if !problems.is_empty() {
                ui.separator();
                for (p, text) in problems.iter().take(6) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(text).small().color(pal().warn));
                        if icons::small(ui, Icon::Search, tr("Show on the map", "Показать на карте")).clicked() {
                            actions.push(Action::LookAt(p.truncate()));
                        }
                    });
                }
            }
        });
        self.open = open;
        if !open {
            ed.wire.picking = false;
            ed.wire.on_click_roads = false;
            ed.wire.drawing = None;
        }
        if new_set {
            self.edit = Some(SetEditor::made(tr("My wire", "Мой провод")));
        }
        if let Some((r, k)) = edit_set {
            self.edit = Some(SetEditor::new(Some(r.clone()), r.scope, k));
        }
        ed.wire.preview = preview;
        let mut added = Vec::new();
        let mut shown = (!self.no_wires, !self.no_masts);
        let lay = *lay;
        if let Some(a) = assets.as_deref_mut() {
            let doc = ed.doc.as_ref().unwrap();
            // the lanes of a junction just selected (its model read first)
            if let Some((o, lanes @ None)) = self.lanes.as_mut() {
                if let Sel::Object(k, id) = *o {
                    if let Some(f) = doc.object(k, id).map(|x| x.file.clone()) {
                        let _ = a.object_wait(&f, 2000);
                    }
                }
                *lanes = Some(trolley::object_lanes(doc, a, *o));
            }
            self.ghost(ed, a, kit_def.as_ref(), &roads, lay);
            let doc = ed.doc.as_ref().unwrap();
            if let Some(req) = lay_req {
                let new = match req {
                    Lay2::Drawn(pts) => vec![(trolley::drawn(&mut wire, pts, lay.section), None)],
                    Lay2::Roads(sel) => {
                        for s in &sel {
                            if let Some(f) = match *s { Sel::Spline(k, id) => doc.spline(k, id).map(|x| x.file.clone()), _ => None } {
                                let _ = a.spline_wait(&f, 2000);
                            }
                        }
                        trolley::over_roads(doc, a, &sel, lay)
                    }
                    Lay2::Lanes(chosen) => self.lanes.as_ref().and_then(|l| l.1.as_ref()).map(|l| trolley::over_lanes(l, &chosen, lay)).unwrap_or_default(),
                    Lay2::WireSplines => {
                        // (the map's own wire splines show it already)
                        shown = (false, false);
                        trolley::from_wire_splines(doc, a, lay.section)
                    }
                };
                if kit_def.is_some() {
                    wire.kit = self.kit.clone();
                }
                added = trolley::add_spans(&mut wire, new);
                ed.toast(format!("{} {}", tr("Spans laid:", "Пролётов проложено:"), added.len()));
                // (laid: the ghost is made again for what is under the cursor now)
                self.ghost_for.clear();
            }
        }
        let after = if remove_all || !exists { None } else { Some(wire) };
        if after != before {
            let u = kit_def.as_ref().map(|k| crate::trolley_kit::Use { kit: k, wires: shown.0, masts: shown.1 });
            crate::trolley_kit::apply(ed, roots, after, added, u);
        }
        if let Some(roots) = roots {
            self.set_window(ctx, ed, roots, actions);
        }
        if std::mem::take(&mut self.close_after) {
            self.open = false;
        }
    }

    /// What a click (or the button) would lay, shown in the view before it is laid: over the
    /// road under the cursor while roads are clicked, else over the roads selected or the
    /// lanes ticked.
    fn ghost(&mut self, ed: &mut Editor, a: &mut crate::assets::Assets, kit: Option<&KitDef>, roads: &[Sel], lay: Lay) {
        let Some(doc) = ed.doc.as_ref() else { return };
        let target: Vec<Sel> = match self.how {
            // (only while laying is what is shown)
            _ if self.tab != Tab::Lay => Vec::new(),
            How::Roads if ed.wire.on_click_roads => ed.cursor.filter(|_| ed.cursor_in_view).and_then(|c| ed.road_at(c.truncate())).map(|(k, id, _)| trolley::road_chain(doc, k, id)).unwrap_or_default(),
            How::Roads => roads.to_vec(),
            _ => Vec::new(),
        };
        let key = format!("{:?} {target:?} {:?} {:?} {:?} {:?} {}", self.how, self.chosen, lay, self.kit, (self.no_wires, self.no_masts), self.tab == Tab::Lay);
        if key == self.ghost_for {
            return;
        }
        let spans: Vec<(trolley::Span, Option<trolley::RoadLane>)> = match self.how {
            How::Roads => {
                // (the roads' models must be there; else again next frame)
                let files: Vec<String> = target.iter().filter_map(|s| match *s { Sel::Spline(k, id) => doc.spline(k, id).map(|x| x.file.clone()), _ => None }).collect();
                if files.iter().any(|f| a.spline(f).is_none() && !a.spline_failed(f)) {
                    return;
                }
                trolley::over_roads(doc, a, &target, lay)
            }
            How::Lanes if self.tab == Tab::Lay => self.lanes.as_ref().and_then(|l| l.1.as_ref()).map(|l| trolley::over_lanes(l, &self.chosen, lay)).unwrap_or_default(),
            How::Lanes | How::Hand => Vec::new(),
        };
        let spacing = kit.and_then(|k| k.style.as_ref().map(|s| s.spacing)).unwrap_or(0.6);
        ed.wire.ghost = spans.iter().map(|s| (s.0.points.clone(), spacing)).collect();
        ed.wire.ghost_supports = match kit {
            Some(k) if !self.no_masts => crate::trolley_kit::ghost_supports(doc, k, &spans),
            _ => Vec::new(),
        };
        self.ghost_for = key;
    }

    /// The window of the wire set being made or changed, and what it asks for.
    fn set_window(&mut self, ctx: &egui::Context, ed: &mut Editor, roots: &crate::install::Roots, actions: &mut Vec<Action>) {
        let Some(map_dir) = ed.doc.as_ref().map(|d| d.dir.clone()) else { return };
        let selected: Option<(String, bool)> = match ed.selected {
            Some(Sel::Object(k, id)) => ed.doc.as_ref().and_then(|d| crate::selection::any_object(d, k, id)).map(|o| (o.file.clone(), false)),
            Some(Sel::Spline(k, id)) => ed.doc.as_ref().and_then(|d| d.spline(k, id)).map(|s| (s.file.clone(), true)),
            _ => None,
        };
        let wire_kit = ed.doc.as_ref().and_then(|d| d.traffic.trolley.as_ref()).and_then(|w| w.kit.clone());
        let Some(e) = self.edit.as_mut() else { return };
        let uses = e.r.as_ref().is_some_and(|r| wire_kit.as_deref() == Some(r.id().as_str()));
        let mut message: Option<String> = None;
        let (done, open) = e.window(ctx, roots, selected, uses, &mut message);
        match done {
            Some(Done::Save) | Some(Done::Renew) => {
                let r = match &e.r {
                    Some(r) if r.scope != e.scope => crate::trolley_kit::move_to(roots, &map_dir, r, e.scope).map_err(|x| message = Some(x.to_string())).ok(),
                    Some(r) => Some(r.clone()),
                    None => {
                        let r = KitRef { scope: e.scope, stem: crate::trolley_kit::stem_of(&e.def.name) };
                        if r.path(roots, &map_dir).exists() {
                            message = Some(tr("a kit of that name is there already", "комплект с таким именем уже есть").into());
                            None
                        } else {
                            Some(r)
                        }
                    }
                };
                if let Some(r) = r {
                    match crate::trolley_kit::save(roots, &map_dir, &r, &e.def) {
                        Ok(saved) => {
                            // (the map's wire names the set where it now is)
                            if let Some(old) = e.r.as_ref().map(|o| o.id()).filter(|o| *o != r.id()) {
                                if let Some(mut w) = ed.doc.as_ref().and_then(|d| d.traffic.trolley.clone()).filter(|w| w.kit.as_deref() == Some(old.as_str())) {
                                    w.kit = Some(r.id());
                                    trolley::set(ed, Some(roots), Some(w));
                                }
                            }
                            if done == Some(Done::Renew) {
                                let n = crate::trolley_kit::renew(ed, roots, &e.saved, &saved);
                                ed.toast(format!("{} {n}", tr("Spans laid again:", "Пролётов переложено:")));
                            }
                            // (its files were made anew: the map reads them again)
                            if saved.style.is_some() {
                                actions.push(Action::ReloadContent(format!("{} {}", tr("Wire set saved:", "Комплект сохранён:"), saved.name)));
                            } else {
                                ed.toast(format!("{} {}", tr("Wire set saved:", "Комплект сохранён:"), saved.name));
                            }
                            e.def = saved.clone();
                            e.saved = saved;
                            e.r = Some(r.clone());
                            if e.text.is_some() {
                                e.text = Some(e.def.text());
                            }
                            self.kit = Some(r.id());
                            self.kits = None;
                            self.look = None;
                            self.ghost_for.clear();
                        }
                        Err(x) => message = Some(x.to_string()),
                    }
                }
            }
            Some(Done::Reveal) => {
                if let Some(r) = &e.r {
                    crate::app::reveal(&r.path(roots, &map_dir));
                }
            }
            None => {}
        }
        if let Some(m) = message {
            ed.toast(m);
        }
        if !open {
            self.edit = None;
        }
    }
}

fn section_combo(ui: &mut egui::Ui, id: &str, sections: &[Section], value: &mut i32) {
    let name = |c: &Section| if c.name.trim().is_empty() { format!("{}", c.id) } else { format!("{} · {}", c.id, c.name) };
    let shown = sections.iter().find(|c| c.id == *value).map(name).unwrap_or_else(|| value.to_string());
    egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
        for c in sections {
            ui.selectable_value(value, c.id, name(c));
        }
    })
    .response
    .on_hover_text(tr("The section (substation) the wire is in", "Секция (подстанция), к которой относится провод"));
}

fn switch_editor(ui: &mut egui::Ui, s: &mut trolley::Switch) {
    egui::Grid::new("trolley switch").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
        prop_row(ui, tr("Name", "Название"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut s.name).hint_text(tr("a display shows the switch of its name", "табло показывает стрелку с этим названием")).desired_width(200.0)).on_hover_text(tr("A switch display on the map shows the switch of its name", "Табло стрелки на карте показывает стрелку с этим названием"));
        });
        prop_row(ui, tr("Set by", "Управление"), |ui| {
            egui::ComboBox::from_id_salt("switch mode").selected_text(s.mode.name()).show_ui(ui, |ui| {
                for m in Mode::ALL {
                    ui.selectable_value(&mut s.mode, m, m.name());
                }
            })
            .response
            .on_hover_text(tr("What sets the switch as a bus comes", "Что переводит стрелку, когда подходит троллейбус"));
        });
        prop_row(ui, tr("At the start", "В начале"), |ui| {
            egui::ComboBox::from_id_salt("switch initial").selected_text(s.initial.name()).show_ui(ui, |ui| {
                for m in Initial::ALL {
                    ui.selectable_value(&mut s.initial, m, m.name());
                }
            })
            .response
            .on_hover_text(tr("Where it stands when the game reads the wire (at random: drawn once a run; straight in an online game)", "Положение, когда игра читает сеть (случайно: выбирается раз за запуск; в сетевой игре: прямо)"));
        });
        match s.mode {
            Mode::Power | Mode::Indicator => {
                prop_row(ui, tr("Contact plate", "Контакт"), |ui| {
                    ui.add(egui::DragValue::new(&mut s.trigger).range(0.5..=60.0).speed(0.1).suffix(tr(" m before the frog", " м до развилки"))).on_hover_text(tr("Where the contact plate that reads the bus is", "Где стоит контакт, который считывает троллейбус"));
                });
                if s.mode == Mode::Power {
                    prop_row(ui, tr("Power on from", "Ток от"), |ui| {
                        ui.add(egui::DragValue::new(&mut s.sense).range(0.0..=500.0).speed(0.5).suffix(" A")).on_hover_text(tr("The current that counts as power on: the bus takes the branch", "Ток, который считается «под током»: троллейбус уходит на ответвление"));
                    });
                }
                prop_row(ui, tr("Invert", "Наоборот"), |ui| {
                    check(ui, &mut s.invert, tr("the other way round", "наоборот")).on_hover_text(tr("Power on (or the indicator) goes straight, coasting takes the branch", "С током (или с указателем) прямо, без тока на ответвление"));
                });
            }
            Mode::Radio => {
                prop_row(ui, tr("Channel", "Канал"), |ui| {
                    let mut own = s.channel.is_some();
                    if check(ui, &mut own, "").on_hover_text(tr("Only buses sending on this channel set it", "Её переводят только троллейбусы, передающие на этом канале")).changed() {
                        s.channel = own.then_some(1);
                    }
                    if let Some(c) = s.channel.as_mut() {
                        ui.add(egui::DragValue::new(c).range(0..=999));
                    } else {
                        ui.label(RichText::new(tr("any", "любой")).color(pal().text_dim));
                    }
                });
                prop_row(ui, tr("Range", "Дальность"), |ui| {
                    ui.add(egui::DragValue::new(&mut s.range).range(1.0..=1000.0).speed(1.0).suffix(" m")).on_hover_text(tr("How far from the frog a bus's request is heard", "На каком расстоянии от стрелки слышен запрос троллейбуса"));
                });
                prop_row(ui, tr("Route codes", "Коды маршрутов"), |ui| {
                    ui.vertical(|ui| {
                        let mut drop = None;
                        for (i, (code, way)) in s.routes.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(code).range(0..=99999)).on_hover_text(tr("A route code a bus sends", "Код маршрута, который передаёт троллейбус"));
                                egui::ComboBox::from_id_salt(("route way", i)).selected_text(way_name(way)).width(90.0).show_ui(ui, |ui| {
                                    for w in trolley::WAYS {
                                        if ui.selectable_label(way == w, way_name(w)).clicked() {
                                            *way = w.to_string();
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(tr("The way that route takes", "Куда идёт этот маршрут"));
                                if icons::small(ui, Icon::Delete, tr("Take out", "Убрать")).clicked() {
                                    drop = Some(i);
                                }
                            });
                        }
                        if let Some(i) = drop {
                            s.routes.remove(i);
                        }
                        if ui.small_button(icons::labelled(Icon::Add, tr("A route code", "Код маршрута"))).on_hover_text(tr("Add a route code and the way it takes", "Добавить код маршрута и его направление")).clicked() {
                            s.routes.push((0, "branch".into()));
                        }
                    });
                });
            }
            Mode::Fixed => {}
        }
    });
}

/// Where a click puts the next point of a span drawn by hand: on a span's end near it, else
/// the wire's height over the ground or road clicked.
fn end_or(w: &trolley::Wire, c: DVec3, height: f64) -> DVec3 {
    trolley::end_near(w, c.truncate()).unwrap_or(c + DVec3::Z * height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_map::MapSpline;

    /// A street type with a lane each way, 1.75 m either side of its middle.
    fn street(roots: &crate::install::Roots) {
        let dir = roots.content.join("Splines");
        std::fs::create_dir_all(&dir).unwrap();
        let s = "[texture]\r\na.bmp\r\n\r\n[profile]\r\n0\r\n\r\n[profilepnt]\r\n-4\r\n0\r\n0\r\n1\r\n\r\n[profilepnt]\r\n4\r\n0\r\n1\r\n1\r\n\r\n[path]\r\n0\r\n-1.75\r\n0\r\n3\r\n1\r\n\r\n[path]\r\n0\r\n1.75\r\n0\r\n3\r\n0\r\n";
        std::fs::write(dir.join("street.sli"), s).unwrap();
    }

    fn run(ctx: &egui::Context, w: &mut TrolleyWindow, ed: &mut Editor, roots: &crate::install::Roots, a: &mut crate::assets::Assets, time: f64) {
        let mut actions = Vec::new();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), time: Some(time), ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            w.window(&ctx, ed, Some(roots), Some(&mut *a), &mut actions);
        });
    }

    /// Roads clicked in the view: the road under the cursor shows the wire and the supports it
    /// would get before anything is laid; a click lays it over the whole road, both ways, with
    /// the wire set's span wires; one undo takes it all away.
    #[test]
    fn a_road_clicked_gets_the_wire_it_showed() {
        let roots = crate::doc::tests::scratch("trolley_window_click");
        street(&roots);
        let mut a = crate::assets::Assets::new(roots.omsi.clone(), roots.content.clone());
        let mut ed = Editor::default();
        let mut doc = crate::selection::tests::flat_map(1);
        // (a road east in two pieces, joined end to end)
        let t = &mut doc.tiles.get_mut(&(0, 0)).unwrap().tile;
        t.splines.push(MapSpline { file: "Splines\\street.sli".into(), id: 501, next_id: 502, pos: [20.0, 150.0, 0.0], heading: 90.0, length: 60.0, ..Default::default() });
        t.splines.push(MapSpline { file: "Splines\\street.sli".into(), id: 502, prev_id: 501, pos: [80.0, 150.0, 0.0], heading: 90.0, length: 60.0, ..Default::default() });
        doc.traffic.trolley = Some(trolley::or_new(None));
        let r = KitRef { scope: Scope::Map, stem: "Ui_click_set".into() };
        crate::trolley_kit::save(&roots, &doc.dir, &r, &KitDef { name: "Ui click set".into(), style: Some(Style::default()), ..KitDef::default() }).unwrap();
        ed.doc = Some(doc);
        let mut w = TrolleyWindow { open: true, kit: Some(r.id()), ..Default::default() };
        ed.wire.on_click_roads = true;
        ed.wire.picking = true;
        ed.cursor = Some(DVec3::new(50.0, 150.5, 0.0));
        ed.cursor_in_view = true;
        let ctx = egui::Context::default();
        ctx.set_fonts(icons::fonts());
        let _ = a.spline_wait("Splines\\street.sli", 3000);
        for i in 0..3 {
            run(&ctx, &mut w, &mut ed, &roots, &mut a, i as f64 * 0.1);
        }
        // the ghost: both ways over both pieces, and the span wires' poles
        assert_eq!(ed.wire.ghost.len(), 4, "{:?}", ed.wire.ghost.len());
        // (120 m: two pieces of 60 m, two span wires each, two poles to a span wire)
        assert_eq!(ed.wire.ghost_supports.len(), 8);
        assert!(ed.doc.as_ref().unwrap().traffic.trolley.as_ref().unwrap().spans.is_empty(), "nothing laid yet");
        ed.wire.click = ed.cursor;
        run(&ctx, &mut w, &mut ed, &roots, &mut a, 0.5);
        let doc = ed.doc.as_ref().unwrap();
        let wire = doc.traffic.trolley.as_ref().unwrap();
        assert_eq!(wire.spans.len(), 4);
        assert_eq!(wire.kit.as_deref(), Some(r.id().as_str()));
        let t = &doc.tiles[&(0, 0)].tile;
        assert_eq!(t.objects.len(), 4, "a span wire every 30 m");
        assert_eq!(t.splines.len(), 2 + 4, "a wire spline over each lane of each piece");
        // (the spans keep their road, so they can be laid again)
        assert!(wire.spans.iter().all(|s| s.road.is_some()));
        ed.undo();
        let doc = ed.doc.as_ref().unwrap();
        assert!(doc.traffic.trolley.as_ref().unwrap().spans.is_empty());
        assert!(doc.tiles[&(0, 0)].tile.objects.is_empty());
    }
}
