//! The left panel: the tools, the catalogue, terrain and paint.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn tool_panel(
    ui: &mut egui::Ui,
    st: &mut UiState,
    ed: &mut Editor,
    lib: &Library,
    thumbs: &HashMap<String, Option<Thumb>>,
    wanted: &mut Vec<(String, bool)>,
    swatches: &HashMap<String, egui::TextureHandle>,
    wanted_swatches: &mut Vec<String>,
    actions: &mut Vec<Action>,
) {
    if ed.shape_editing() {
        section(ui, Icon::Shapes, tr("Edit custom shape", "Редактирование формы"));
        Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| crate::ui_shape::edit_panel(ui, ed, actions));
        return;
    }
    if ed.mesh.as_ref().map(|m| m.editing).unwrap_or(false) {
        section(ui, Icon::Model3d, tr("Edit mesh", "Редактирование меша"));
        Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| crate::ui_mesh::edit_panel(ui, ed, &mut st.uv_open, &mut st.mesh_pics, actions));
        return;
    }
    section(ui, ed.tool.icon(), ed.tool.label());
    Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
        // (what the mouse does with the tool; Select says it in its own words further down)
        if ed.tool != Tool::Select {
            ui.label(RichText::new(ed.tool.hint()).small().color(pal().text_dim));
            ui.add_space(4.0);
        }
        tool_body(ui, st, ed, lib, thumbs, wanted, swatches, wanted_swatches, actions)
    });
}

#[allow(clippy::too_many_arguments)]
fn tool_body(
    ui: &mut egui::Ui,
    st: &mut UiState,
    ed: &mut Editor,
    lib: &Library,
    thumbs: &HashMap<String, Option<Thumb>>,
    wanted: &mut Vec<(String, bool)>,
    swatches: &HashMap<String, egui::TextureHandle>,
    wanted_swatches: &mut Vec<String>,
    actions: &mut Vec<Action>,
) {
    match ed.tool {
        Tool::Roads => catalogue(ui, st, ed, lib, thumbs, wanted, Kind::Spline, actions),
        Tool::Objects => {
            if ed.selection().iter().any(|s| matches!(s, Sel::Object(..))) {
                snap_buttons_for(ui, ed);
                ui.add_space(4.0);
            }
            egui::CollapsingHeader::new(icons::heading(Icon::Shapes, tr("Shapes and lamps", "Фигуры и светильники"))).id_salt("shapes").default_open(false).show(ui, |ui| {
                crate::ui_mesh::primitives_grid(ui, actions);
                crate::ui_mesh::lamp_makers(ui, &mut st.signal_lamps, actions);
                crate::ui_mesh::extra_makers(ui, &mut st.makers, actions);
                crate::ui_shape::makers(ui, actions);
                if ed.poly_settings != st.makers {
                    ed.poly_settings = st.makers.clone();
                }
            });
            ui.add_space(4.0);
            catalogue(ui, st, ed, lib, thumbs, wanted, Kind::Object, actions)
        }
        Tool::Logic => logic_panel(ui, st, ed, lib, thumbs, wanted, actions),
        Tool::Terrain => terrain_panel(ui, st, ed, actions),
        // (with many layers and the auto-paint below them it is taller than a short window)
        Tool::Paint => {
            egui::ScrollArea::vertical().id_salt("paint scroll").auto_shrink([false, true]).show(ui, |ui| paint_panel(ui, st, ed, swatches, wanted_swatches, actions));
        }
        Tool::Tiles => {
            let n = ed.doc.as_ref().map(|d| d.tiles.len()).unwrap_or(0);
            ui.label(tr("Click beside the map to add a 300 × 300 m tile. Right-click a tile to remove it.", "Клик рядом с картой: добавить тайл 300 × 300 м. Правый клик по тайлу: удалить."));
            ui.add_space(6.0);
            egui::Grid::new("tiles").num_columns(2).show(ui, |ui| {
                ui.label(RichText::new(tr("Tiles", "Тайлов")).color(pal().text_dim));
                ui.label(n.to_string());
                ui.end_row();
                ui.label(RichText::new(tr("Area", "Площадь")).color(pal().text_dim));
                ui.label(format!("{:.2} km²", n as f64 * crate::doc::tile_size().powi(2) / 1e6));
                ui.end_row();
            });
            ui.add_space(4.0);
            if ui.button(icons::labelled(Icon::Add, tr("A ring of tiles round the map", "Кольцо тайлов вокруг карты"))).on_hover_text(tr("Every free place beside the map, corners too, gets a tile at the height of its neighbours", "Каждое свободное место рядом с картой, и углы тоже, получает тайл на высоте соседей")).clicked() {
                let added = ed.grow_map();
                ed.toast(format!("{} {added}", tr("Tiles added:", "Тайлов добавлено:")));
            }
            let marked = ed.tile_marks.len();
            if ui.button(icons::labelled(Icon::UploadFile, tr("Export objects and splines as OBJ…", "Экспорт объектов и сплайнов в OBJ…"))).on_hover_text(tr("Click a tile, Shift+click to add more. Writes every object, road and row of objects on those tiles into one OBJ for Blender.", "Клик по тайлу, Shift+клик добавляет ещё. Все объекты, дороги и ряды объектов этих тайлов пишутся в один OBJ для Blender.")).clicked() {
                actions.push(Action::ExportTiles);
            }
            if marked > 0 {
                ui.label(RichText::new(format!("{} {marked}", tr("Chosen:", "Выбрано:"))).small().color(pal().text_dim));
            }
            water_panel(ui, ed);
            crate::ui_geo::tiles_panel(ui, &mut st.geo);
        }
        Tool::Select => {
            // (two tabs: the tools, and everything on the map by folder)
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(icons::labelled(Icon::Select, tr("Tools", "Инструменты"))).selected(!st.outliner.open).min_size(Vec2::new(0.0, 26.0))).clicked() {
                    st.outliner.open = false;
                }
                if ui.add(egui::Button::new(icons::labelled(Icon::Layers, tr("Objects", "Объекты"))).selected(st.outliner.open).min_size(Vec2::new(0.0, 26.0))).on_hover_text(tr("Everything on the map, grouped by the folders its files lie in", "Всё, что есть на карте, по папкам файлов")).clicked() {
                    st.outliner.open = true;
                }
            });
            ui.add_space(6.0);
            if st.outliner.open {
                st.outliner.panel(ui, ed, lib, actions);
                return;
            }
            ui.label(RichText::new(tr("Click an object or a road in the view to see and change it on the right.", "Кликните объект или дорогу в окне вида: свойства появятся справа.")).color(pal().text_dim));
            ui.add_space(8.0);
            if ed.selection().iter().any(|s| matches!(s, Sel::Object(..))) {
                snap_buttons_for(ui, ed);
                ui.add_space(8.0);
            }
            for t in Tool::ALL.iter().skip(1) {
                if ui.add(egui::Button::new(icons::labelled(t.icon(), t.label())).shortcut_text(crate::controls::key_text(tool_cmd(*t))).min_size(Vec2::new(ui.available_width(), 24.0))).clicked() {
                    ed.set_tool(*t);
                }
            }
        }
    }
}

pub(super) fn catalogue(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, lib: &Library, thumbs: &HashMap<String, Option<Thumb>>, wanted: &mut Vec<(String, bool)>, kind: Kind, actions: &mut Vec<Action>) {
    catalogue_of(ui, st, ed, lib, thumbs, wanted, kind, None, actions)
}

/// The Logic tool: what the game uses but does not show, a tab for each kind.
pub(super) fn logic_panel(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, lib: &Library, thumbs: &HashMap<String, Option<Thumb>>, wanted: &mut Vec<(String, bool)>, actions: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for m in LogicMode::ALL {
            let on = ed.logic == m;
            let b = egui::Button::new(icons::labelled(m.icon(), m.label())).selected(on).min_size(Vec2::new(0.0, 26.0));
            if ui.add(b).clicked() {
                ed.set_logic(m);
            }
        }
    });
    ui.add_space(4.0);
    ui.label(RichText::new(ed.logic.hint()).small().color(pal().text_dim));
    // (stops, start points and car parks go to the kerb or the lane by themselves: switchable)
    if matches!(ed.logic, LogicMode::Stops | LogicMode::Start | LogicMode::Parking) {
        check(ui, &mut ed.align_to_road, tr("Line up with the nearest road (Shift: put it freely)", "Выравнивать по ближайшей дороге (Shift: ставить свободно)"));
    }
    ui.add_space(4.0);
    match ed.logic {
        LogicMode::Stops => {
            crate::ui_stops::kind_picker(ui, &mut ed.stop_kind);
            check(ui, &mut ed.stop_both_sides, tr("On both sides of the road", "С обеих сторон дороги")).on_hover_text(tr("A stop of the same name also goes at the kerb across the road, facing the other way", "Остановка с тем же названием ставится и у обочины напротив, в другую сторону"));
        }
        LogicMode::Parking => {
            check(ui, &mut ed.parking_row, tr("In a row along a line", "Рядом вдоль линии"));
            if ed.parking_row {
                ui.horizontal(|ui| {
                    ui.label(tr("Every", "Через каждые"));
                    ui.add(egui::DragValue::new(&mut ed.parking_step).range(2.0..=30.0).speed(0.1).suffix(" m"));
                });
            }
        }
        LogicMode::Paths => {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(icons::labelled(Icon::Add, tr("Draw new", "Рисовать новые"))).selected(!ed.path_edit)).clicked() && ed.path_edit {
                    ed.cancel();
                    ed.path_edit = false;
                }
                if ui.add(egui::Button::new(icons::labelled(Icon::Select, tr("Edit existing", "Править готовые"))).selected(ed.path_edit)).clicked() && !ed.path_edit {
                    ed.cancel();
                    ed.path_edit = true;
                    ed.select(None);
                }
            });
            if ed.path_edit {
                ui.label(RichText::new(tr("Click a path to pick it: every point is a dot to drag (the small ones in the middle of a piece bend it). Double-click the path to put a point in. Click a dot, then Del, to take that point out; Del with no dot picked deletes the whole path (Ctrl+Z brings it back). Lanes of roads and junctions belong to their road type: use Edit its AI lanes on the road.", "Клик по пути выбирает его: каждая точка это кружок, который можно тянуть (маленькие в середине куска изгибают его). Двойной клик по пути ставит точку. Клик по кружку, затем Del: убрать эту точку; Del без выбранной точки удаляет весь путь (Ctrl+Z вернёт). Полосы дорог и перекрёстков принадлежат типу дороги: используйте «Править полосы ИИ» у дороги.")).small().color(pal().text_dim));
                let armed = ed.path_connect_on();
                let label = if armed { tr("Click the other point (Esc cancels)", "Щёлкните другую точку (Esc отменяет)") } else { tr("Connect to", "Соединить с") };
                if ui.add(egui::Button::new(icons::labelled(Icon::Route, label)).selected(armed)).clicked() {
                    ed.arm_path_connect();
                }
            }
            // the two everyone needs, at the top
            ui.horizontal(|ui| {
                for (icon, label, file) in [(Icon::Traffic, tr("Cars", "Машины"), "Splines\\Marcel\\invis_street.sli"), (Icon::Walk, tr("People", "Люди"), "Splines\\invis_sidewalk.sli")] {
                    let Some(a) = lib.find(file) else { continue };
                    let on = ed.path_type.as_deref().map(|p| p.eq_ignore_ascii_case(&a.rel)).unwrap_or(false);
                    if ui.add(egui::Button::new(icons::labelled(icon, label)).selected(on).min_size(Vec2::new(90.0, 28.0))).clicked() {
                        ed.set_path_type(a.rel.clone());
                    }
                }
                // (a rail lane of the catalogue, else the one openMapper writes)
                let rail = lib.assets.iter().find(|a| a.category == Category::Technical && a.lanes == (0, 0, a.lanes.2) && a.lanes.2 > 0);
                let on = ed.path_type.as_deref().is_some_and(|p| rail.is_some_and(|a| p.eq_ignore_ascii_case(&a.rel)));
                if ui.add(egui::Button::new(icons::labelled(Icon::Route, tr("Trains", "Поезда"))).selected(on).min_size(Vec2::new(90.0, 28.0))).on_hover_text(tr("An invisible rail lane for the AI's trains: it joins the rail lanes of tracks and points where they end", "Невидимая рельсовая полоса для поездов ИИ: присоединяется к рельсовым полосам путей и стрелок там, где они заканчиваются")).clicked() {
                    match rail {
                        Some(a) => ed.set_path_type(a.rel.clone()),
                        None => actions.push(Action::RailPathType),
                    }
                }
            });
            if ed.path_type.is_none() {
                if let Some(a) = lib.find("Splines\\Marcel\\invis_street.sli") {
                    ed.set_path_type(a.rel.clone());
                }
            }
        }
        _ => {}
    }
    check(ui, &mut ed.show_technical, tr("Show these in the other tools too", "Показывать это и в других инструментах"));
    check(ui, &mut ed.show_lanes, tr("Show the AI's lanes in the other tools too", "Показывать полосы ИИ и в других инструментах"));
    ui.add_space(4.0);
    let kind = if ed.logic == LogicMode::Paths { Kind::Spline } else { Kind::Object };
    catalogue_of(ui, st, ed, lib, thumbs, wanted, kind, Some(ed.logic), actions);
}

/// The asset list (with a Logic tab: only what belongs to it, and no category choice).
#[allow(clippy::too_many_arguments)]
pub(super) fn catalogue_of(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, lib: &Library, thumbs: &HashMap<String, Option<Thumb>>, wanted: &mut Vec<(String, bool)>, kind: Kind, logic: Option<LogicMode>, actions: &mut Vec<Action>) {
    let belongs = |a: &crate::library::Asset| -> bool {
        match logic {
            None => true,
            Some(LogicMode::Start) => a.is_entry_point,
            Some(LogicMode::Stops) => a.is_bus_stop,
            Some(LogicMode::Parking) => a.is_car_park,
            Some(LogicMode::Paths) => a.category == Category::Technical && (a.lanes.0 > 0 || a.lanes.1 > 0 || a.lanes.2 > 0),
            Some(LogicMode::Other) => a.category == Category::Technical && !a.is_car_park,
        }
    };
    let cats: &[Category] = if kind == Kind::Spline { &Category::SPLINES } else { &Category::OBJECTS };
    let cat = if kind == Kind::Spline { &mut st.spline_cat } else { &mut st.object_cat };
    let mut none: Option<Category> = None;
    let cat = if logic.is_some() { &mut none } else { cat };
    egui::Grid::new("filter").num_columns(2).spacing(Vec2::new(6.0, 4.0)).show(ui, |ui| {
        if logic.is_none() {
        ui.label(tr("Show", "Показать"));
        let current = cat.map(|c| c.label()).unwrap_or(tr("Everything", "Всё"));
        egui::ComboBox::from_id_salt(("cat", kind == Kind::Spline)).icon(combo_icon).width(ui.available_width()).selected_text(current).show_ui(ui, |ui| {
            ui.selectable_value(cat, None, tr("Everything", "Всё"));
            for c in cats {
                let n = lib.count(kind, *c);
                if n > 0 {
                    ui.selectable_value(cat, Some(*c), icons::labelled(c.icon(), &format!("{}  ({n})", c.label())));
                }
            }
        });
        ui.end_row();
        }
        ui.label(tr("Search", "Поиск"));
        ui.horizontal(|ui| {
            let drop = logic.is_none();
            // (room for the dropper button and the gap before it: less, and the row pushed the
            // panel wider every frame until it reached its widest)
            let button = 16.0 + ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x + 2.0;
            let w = (ui.available_width() - if drop { button } else { 0.0 }).max(40.0);
            ui.add(egui::TextEdit::singleline(&mut st.search).desired_width(w));
            if drop {
                let armed = match (kind, ed.sample) {
                    (Kind::Spline, Some(Sample::Spline)) | (Kind::Object, Some(Sample::Object)) => true,
                    _ => false,
                };
                let tip = if kind == Kind::Spline { tr("Click a spline in the view", "Щёлкните сплайн в виде") } else { tr("Click an object in the view", "Щёлкните объект в виде") };
                if ui.add(egui::Button::new(Icon::Dropper.text(16.0)).selected(armed)).on_hover_text(tip).clicked() {
                    if armed {
                        ed.sample = None;
                    } else {
                        ed.sample = Some(if kind == Kind::Spline { Sample::Spline } else { Sample::Object });
                        ed.sample_browser = false;
                        ed.toast(tip);
                    }
                }
            }
        });
        ui.end_row();
    });
    if logic.is_some() {
    } else if kind == Kind::Spline {
        if ui.button(icons::labelled(Icon::Road, tr("Road types and junctions…", "Типы дорог и перекрёстки…"))).clicked() {
            actions.push(Action::RoadTypes);
        }
        check(ui, &mut ed.follow_ground, tr("Shape the ground under the road", "Подгонять землю под дорогу"));
        crate::ui_edit::road_options(ui, ed);
        crate::ui_edit::pocket_options(ui, ed);
        crate::ui_edit::fork_options(ui, ed);
        check(ui, &mut ed.keep_drawing, tr("Go on drawing from the end of the road just built", "Продолжать рисовать с конца построенной дороги"));
        check(ui, &mut ed.snap_roads, tr("Join road ends, roads and junction pieces near the cursor", "Пристыковывать к концам дорог, дорогам и деталям перекрёстков у курсора"));
        ui.label(RichText::new(tr("Hold Ctrl while drawing to join nothing. Cables, fences and footpaths never join roads or junctions.", "Удерживайте Ctrl при рисовании, чтобы ничего не присоединять. Кабели, заборы и тропы никогда не присоединяются к дорогам и перекрёсткам.")).small().color(pal().text_dim));
        check(ui, &mut ed.auto_junctions, tr("Make junctions where roads meet", "Делать перекрёстки, где дороги встречаются"));
        if ed.auto_junctions {
            check(ui, &mut ed.use_custom, tr("Use my custom junctions where they fit", "Ставить мои перекрёстки, где они подходят")).on_hover_text(tr("Custom junctions saved from the complex junction editor with Use in automatic junctions on", "Свои перекрёстки, сохранённые в редакторе сложных перекрёстков с включённым «Использовать в авто-перекрёстках»"));
        }
        if ui.button(icons::labelled(Icon::Junction, tr("Complex junction editor…", "Редактор сложных перекрёстков…"))).clicked() {
            actions.push(Action::ComplexJunctions);
        }
        check(ui, &mut ed.inherit_type, tr("Go on with the type of the road I start from", "Продолжать типом дороги, от которой начинаю"));
        let current = ed.road_type.as_deref().map(|r| lib.find(r).map(|a| a.name.clone()).unwrap_or_else(|| r.to_string()));
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Building with:", "Строится:")).color(pal().text_dim));
            ui.label(RichText::new(current.unwrap_or_else(|| tr("nothing chosen", "ничего не выбрано").to_string())).strong().color(pal().text_strong));
        });
    } else {
        check(ui, &mut ed.align_to_road, tr("Line up with the nearest road (Shift: put it freely)", "Выравнивать по ближайшей дороге (Shift: ставить свободно)"));
        if ed.align_to_road {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                check(ui, &mut ed.align_front, tr("Front at the roadside, back", "Фасадом к дороге, отступ"));
                ui.add_enabled(ed.align_front, egui::DragValue::new(&mut ed.road_setback).range(0.0..=30.0).speed(0.1).suffix(" m"));
            });
        }
        // the plant brush
        check(ui, &mut ed.plant_brush, icons::labelled(Icon::Tree, tr("Plant brush: sow trees by painting", "Кисть растений: сажать деревья кистью")));
        if ed.plant_brush {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                if radio(ui, !ed.plant_erase, tr("Sow", "Сажать")).clicked() {
                    ed.plant_erase = false;
                }
                if radio(ui, ed.plant_erase, tr("Clear", "Убирать")).clicked() {
                    ed.plant_erase = true;
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                if radio(ui, !ed.plant_area, tr("With the brush", "Кистью")).clicked() {
                    ed.plant_area = false;
                    ed.plant_outline.clear();
                }
                if radio(ui, ed.plant_area, tr("In an outline", "По контуру")).on_hover_text(tr("Click round an area (a wood, a park, a garden) and it is filled at once, or cleared", "Обведите участок (лес, парк, сад) кликами: он засаживается сразу целиком или очищается")).clicked() {
                    ed.plant_area = true;
                }
            });
            if let Some(n) = ed.plant_outline_estimate() {
                ui.label(RichText::new(format!("{} {n} {}", tr("About", "Около"), tr("plants (Enter: plant)", "растений (Enter: посадить)"))).small().color(pal().text_dim));
            }
            egui::Grid::new("plants").num_columns(2).spacing(Vec2::new(8.0, 4.0)).show(ui, |ui| {
                if !ed.plant_area {
                    ui.label(tr("Size", "Размер"));
                    ui.add(egui::Slider::new(&mut ed.brush_radius, 3.0..=150.0).suffix(" m"));
                    ui.end_row();
                }
                ui.label(tr("Apart", "Расстояние"));
                ui.add(egui::Slider::new(&mut ed.plant_spacing, 1.0..=40.0).suffix(" m"));
                ui.end_row();
            });
            if ed.plant_mix.is_empty() {
                ui.label(RichText::new(tr("Sows the object chosen below. Shift+click entries (or right-click: \"Add to the plant mix\") to select several at random. Clearing takes trees and the mix's objects.", "Сажает объект, выбранный ниже. Shift+клик по пунктам (или правый клик: «Добавить в смесь»), чтобы выбрать несколько вперемешку. Кисть «Убирать» убирает деревья и объекты смеси.")).small().color(pal().text_dim));
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Mix (picked at random):", "Смесь (вперемешку):")).small().color(pal().text_dim));
                    if ui.small_button(tr("Clear", "Очистить")).clicked() {
                        ed.plant_mix.clear();
                    }
                });
                let mut drop = None;
                for (i, rel) in ed.plant_mix.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(lib.find(rel).map(|a| a.name.clone()).unwrap_or_else(|| rel.clone())).small());
                        if icons::small(ui, Icon::Delete, tr("Out of the mix", "Убрать из смеси")).clicked() {
                            drop = Some(i);
                        }
                    });
                }
                if let Some(i) = drop {
                    ed.plant_mix.remove(i);
                }
            }
        }
    }
    let selected = if logic == Some(LogicMode::Paths) { ed.path_type.clone() } else if kind == Kind::Spline { ed.road_type.clone() } else { ed.object_type.clone() };
    if logic.is_none() {
        if let Some((rel, false)) = ed.reveal.clone() {
            if let Some(a) = lib.find(&rel) {
                if a.kind == kind {
                    *cat = None;
                    let name = rel.rsplit(['\\', '/']).next().unwrap_or(&rel);
                    st.search = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name).to_string();
                }
            }
        }
    }
    let items: Vec<&crate::library::Asset> = lib.filter(kind, *cat, &st.search).filter(|a| belongs(a)).collect();
    // (the list fills as the scan goes: what is there is counted, the rest said to be coming)
    let count = format!("{} {}", items.len(), tr("items", "шт."));
    ui.label(RichText::new(if lib.scanning { format!("{count} · {}", tr("more as OMSI 2 is read…", "ещё будут, пока читается OMSI 2…")) } else { count }).small().color(pal().text_dim));
    let avail = ui.available_height();
    let searching = !st.search.trim().is_empty();
    Frame::new().fill(pal().field).stroke(Stroke::new(1.0, pal().border)).show(ui, |ui| {
        // (tall tool options above can leave no room at all)
        ui.set_min_height((avail - 6.0).max(0.0));
        ui.set_width(ui.available_width());
        if items.is_empty() {
            // (an empty list says why, and what to do)
            let why = if lib.scanning {
                tr("Reading the content of OMSI 2…", "Читается контент OMSI 2…")
            } else if searching {
                tr("Nothing found: try fewer letters, or Everything in Show", "Ничего не найдено: попробуйте меньше букв или «Всё» в списке «Показать»")
            } else {
                tr("Nothing of this kind: choose Everything in Show, or import assets (File > Import assets)", "Ничего такого нет: выберите «Всё» в списке «Показать» или импортируйте ассеты (Файл > Импорт ассетов)")
            };
            Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.label(RichText::new(why).color(pal().text_dim));
            });
            return;
        }
        let mut row = |ui: &mut egui::Ui, a: &crate::library::Asset, i: usize, st: &mut UiState, ed: &mut Editor| {
            let h = 40.0;
            let in_mix = kind == Kind::Object && logic.is_none() && ed.plant_mix.iter().any(|m| m.eq_ignore_ascii_case(&a.rel));
            let on = if kind == Kind::Object && logic.is_none() && ed.plant_brush && !ed.plant_mix.is_empty() {
                in_mix
            } else {
                selected.as_deref().map(|s| s.eq_ignore_ascii_case(&a.rel)).unwrap_or(false)
            };
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
            let fill = pal().row_fill(on, resp.hovered(), i % 2 == 1);
            ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
            let img = egui::Rect::from_min_size(rect.min + Vec2::new(3.0, 2.0), Vec2::splat(h - 4.0));
            match thumbs.get(&a.rel.to_lowercase()) {
                Some(Some(t)) => {
                    egui::Image::new((t.id, img.size())).paint_at(ui, img);
                }
                Some(None) => {
                    icons::paint(ui.painter(), a.category.icon(), img.center(), 20.0, pal().text_off);
                }
                None => {
                    wanted.push((a.rel.clone(), kind == Kind::Spline));
                    ui.painter().rect_filled(img.shrink(11.0), CornerRadius::same(2), pal().thumb);
                }
            }
            ui.painter().text(rect.min + Vec2::new(h + 6.0, 12.0), egui::Align2::LEFT_CENTER, &a.name, egui::FontId::proportional(13.0), pal().row_text(on));
            let starred = st.favourites.iter().any(|f| f.eq_ignore_ascii_case(&a.rel));
            if starred {
                icons::paint(ui.painter(), Icon::Star, rect.right_center() - Vec2::new(14.0, 0.0), 15.0, pal().accent);
            }
            if in_mix && ed.plant_brush {
                let x_off = if starred { 32.0 } else { 14.0 };
                icons::paint(ui.painter(), Icon::Tree, rect.right_center() - Vec2::new(x_off, 0.0), 15.0, pal().accent);
            }
            let mut sub = a.category.label().to_string();
            if searching && !a.dir.is_empty() {
                sub = format!("{} · {}", a.dir, sub);
            }
            if a.from_content {
                sub.push_str(&format!(" · {}", tr("mod", "мод")));
            }
            ui.painter().text(rect.min + Vec2::new(h + 6.0, 28.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.0), pal().text_dim);
            if resp.hovered() {
                st.status_help = Some(format!("{} · {}", a.rel, tr("right-click: star it", "правый клик: в избранное")));
            }
            resp.context_menu(|ui| {
                if kind == Kind::Object && logic.is_none() {
                    let in_mix = ed.plant_mix.iter().any(|m| m.eq_ignore_ascii_case(&a.rel));
                    let text = if in_mix { tr("Take out of the plant mix", "Убрать из смеси растений") } else { tr("Add to the plant mix", "Добавить в смесь растений") };
                    if ui.button(icons::labelled(Icon::Tree, text)).clicked() {
                        if in_mix {
                            ed.plant_mix.retain(|m| !m.eq_ignore_ascii_case(&a.rel));
                        } else {
                            ed.plant_mix.push(a.rel.clone());
                            ed.plant_brush = true;
                        }
                        ui.close();
                    }
                }
                let text = if starred { tr("Remove from favourites", "Убрать из избранного") } else { tr("Add to favourites", "Добавить в избранное") };
                if ui.button(icons::labelled(Icon::Star, text)).clicked() {
                    actions.push(Action::ToggleFavourite(a.rel.clone()));
                    ui.close();
                }
            });
            if resp.clicked() {
                actions.push(Action::UsedAsset(a.rel.clone()));
                let shift = ui.input(|i| i.modifiers.shift);
                if logic == Some(LogicMode::Paths) {
                    ed.set_path_type(a.rel.clone());
                } else if kind == Kind::Spline {
                    ed.road_type = Some(a.rel.clone());
                } else if ed.plant_brush && logic.is_none() {
                    if shift {
                        ed.toggle_plant_mix(&a.rel);
                    } else {
                        ed.plant_mix.clear();
                        ed.plant_mix.push(a.rel.clone());
                        ed.object_type = Some(a.rel.clone());
                    }
                } else {
                    ed.object_type = Some(a.rel.clone());
                    ed.place_heading = 0.0;
                    let hint = crate::editor::asset_hint(a);
                    if !hint.is_empty() {
                        ed.toast(hint);
                    }
                }
            }
            if on {
                if let Some((rel, false)) = &ed.reveal {
                    if rel.eq_ignore_ascii_case(&a.rel) {
                        ui.scroll_to_rect(rect, Some(Align::Center));
                        ed.reveal = None;
                    }
                }
            }
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if searching {
                // a search lists what it finds, wherever it lies
                for (i, a) in items.iter().take(400).enumerate() {
                    row(ui, a, i, st, ed);
                }
                return;
            }
            // starred and lately used ones first, among what the filter shows
            for (title, icon, list) in [(tr("Favourites", "Избранное"), Icon::Star, &st.favourites.clone()), (tr("Recently used", "Недавние"), Icon::History, &st.recent_assets.clone())] {
                let picked: Vec<&crate::library::Asset> = list.iter().filter_map(|r| items.iter().find(|a| a.rel.eq_ignore_ascii_case(r)).copied()).take(12).collect();
                if picked.is_empty() {
                    continue;
                }
                let head = icons::labelled(icon, &format!("{title}   ({})", picked.len()));
                egui::CollapsingHeader::new(head).icon(group_icon).id_salt(("cat-pinned", kind == Kind::Spline, title)).default_open(true).show(ui, |ui| {
                    for (i, a) in picked.iter().enumerate() {
                        row(ui, a, i, st, ed);
                    }
                });
            }
            // the folders as they are on disk: the first level, then what lies below it
            let mut tree: std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<&crate::library::Asset>>> = std::collections::BTreeMap::new();
            for a in &items {
                let (top, rest) = match a.dir.split_once('\\') {
                    Some((t, r)) => (t.to_string(), r.to_string()),
                    None => (if a.dir.is_empty() { tr("(not in a folder)", "(вне папок)").to_string() } else { a.dir.clone() }, String::new()),
                };
                tree.entry(top).or_default().entry(rest).or_default().push(a);
            }
            let open_all = tree.len() <= 2;
            for (top, subs) in &tree {
                let n: usize = subs.values().map(|v| v.len()).sum();
                // (a long folder name with no spaces cannot wrap: cut short, it no longer pushes
                // the panel wider as the scan finds it)
                egui::CollapsingHeader::new(RichText::new(format!("{}   ({n})", fit(ui, top, 80.0))).strong()).icon(group_icon).id_salt(("cat-dir", kind == Kind::Spline, top)).default_open(open_all).show(ui, |ui| {
                    for (sub, list) in subs {
                        let mut draw = |ui: &mut egui::Ui| {
                            for (i, a) in list.iter().enumerate() {
                                row(ui, a, i, st, ed);
                            }
                        };
                        if sub.is_empty() {
                            draw(ui);
                        } else {
                            egui::CollapsingHeader::new(format!("{}   ({})", fit(ui, sub, 90.0), list.len())).icon(group_icon).id_salt(("cat-sub", kind == Kind::Spline, top, sub)).show(ui, |ui| draw(ui));
                        }
                    }
                });
            }
        });
    });
    if logic.is_none() {
        if let Some((rel, false)) = &ed.reveal {
            if lib.find(rel).map(|a| a.kind == kind).unwrap_or(false) {
                ed.reveal = None;
            }
        }
    }
}

pub(super) fn brush_grid(ui: &mut egui::Ui, ed: &mut Editor) {
    egui::Grid::new("brush").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
        ui.label(tr("Size", "Размер"));
        ui.add(egui::Slider::new(&mut ed.brush_radius, 3.0..=150.0).suffix(" m").logarithmic(true));
        ui.end_row();
        ui.label(tr("Strength", "Сила"));
        ui.add(egui::Slider::new(&mut ed.brush_strength, 0.05..=1.0).fixed_decimals(2));
        ui.end_row();
    });
}

pub(super) fn terrain_panel(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, actions: &mut Vec<Action>) {
    ui.label(RichText::new(tr("Mode", "Режим")).strong());
    for m in TerrainMode::ALL {
        let r = ui.add(egui::Button::new(icons::labelled(m.icon(), m.label())).selected(ed.terrain_mode == m).min_size(Vec2::new(ui.available_width(), 24.0)));
        if r.clicked() {
            ed.terrain_mode = m;
        }
        let h = match m {
            TerrainMode::Flatten => tr("Levels the ground to the height where you start dragging", "Выравнивает землю до высоты точки начала"),
            TerrainMode::Smooth => tr("Softens bumps and edges", "Смягчает неровности и края"),
            TerrainMode::Raise => tr("Raises the ground under the brush", "Поднимает землю под кистью"),
            TerrainMode::Lower => tr("Lowers the ground under the brush", "Опускает землю под кистью"),
            TerrainMode::Roughen => tr("Gives flat ground the rolls and dips of a natural field; hold longer for more", "Придаёт ровной земле бугры и впадины, как в поле; держите дольше: сильнее"),
            TerrainMode::Water => tr("Paint a lake or a river: the ground is dug to a bed under the water's level (where you start the stroke, or the tile's water) and the tile gets water at that level. Water in OMSI is one level for a whole tile: another low place on the same tile shows it too", "Рисуйте озеро или реку: земля копается до дна под уровнем воды (там, где начали мазок, или водой тайла), и тайл получает воду на этом уровне. Вода в OMSI одного уровня на весь тайл: другое низкое место на том же тайле тоже её покажет"),
            TerrainMode::Ramp => tr("Click where it starts, then where it ends: the ground between becomes one even slope as wide as the brush (an embankment, a ramp, a level bed)", "Клик в начале, затем в конце: земля между ними станет ровным склоном шириной с кисть (насыпь, пандус, ровное полотно)"),
            TerrainMode::AlongSpline => tr("Click a spline: the ground under it, as wide as the brush either side, is brought to the spline's height, and the pieces joined to it come with it", "Клик по сплайну: земля под ним, шириной с кисть в обе стороны, приводится к его высоте, и соединённые с ним куски тоже"),
            TerrainMode::ToSurface => tr("Drag the brush: where an object or a spline covers the ground, it is brought to just under the lowest of them. Ground that was higher is lowered, so it never stands above them. A place with neither, and everything outside the brush, stays as it is.", "Проведите кисть: где объект или сплайн закрывает землю, она становится чуть ниже самого низкого из них. Более высокая земля опускается и не выступает над ними. Где их нет, и за пределами кисти, земля не меняется."),
        };
        help(st, &r, h);
    }
    if ed.terrain_mode == TerrainMode::AlongSpline {
        ui.label(RichText::new(tr("The brush size is how far either side of the spline the ground is brought to its height.", "Размер кисти: как далеко в обе стороны от сплайна земля приводится к его высоте.")).small().color(pal().text_dim));
        if ui.button(icons::labelled(Icon::Road, tr("Align the selected splines", "Земля по выбранным сплайнам"))).clicked() {
            let which: Vec<_> = ed.selection().into_iter().filter_map(|s| match s {
                Sel::Spline(k, id) => Some((k, id)),
                _ => None,
            }).collect();
            if which.is_empty() {
                ed.toast(tr("Select splines first", "Сначала выберите сплайны"));
            } else {
                ed.align_ground_to(&which);
            }
        }
    }
    if matches!(ed.terrain_mode, TerrainMode::Raise | TerrainMode::Smooth | TerrainMode::Flatten | TerrainMode::Roughen) {
        let r = check(ui, &mut ed.keep_ground_under_roads, tr("Keep the ground under roads", "Держать землю под дорогами"));
        help(st, &r, tr("On: the brush does not raise the ground through a road. Off: it shapes the ground under and beside roads as freely as anywhere else", "Включено: кисть не поднимает землю сквозь дорогу. Выключено: земля под дорогами и рядом с ними меняется так же свободно, как и везде"));
    }
    if ed.terrain_mode == TerrainMode::ToSurface {
        ui.horizontal(|ui| {
            ui.label(tr("Offset", "Смещение"));
            let r = ui.add(egui::DragValue::new(&mut ed.surface_offset).speed(0.05).range(-50.0..=50.0).fixed_decimals(2).suffix(" m"));
            help(st, &r, tr("Extra height added to the surface baseline (0.12 m below the surface): negative lowers further, positive raises higher. Default is 0 m.", "Дополнительный сдвиг от базового уровня (0,12 м ниже поверхности): отрицательный опускает ниже, положительный поднимает выше. По умолчанию 0 м."));
            if ui.small_button("-1").clicked() {
                ed.surface_offset = (ed.surface_offset - 1.0).clamp(-50.0, 50.0);
            }
            if ui.small_button("+1").clicked() {
                ed.surface_offset = (ed.surface_offset + 1.0).clamp(-50.0, 50.0);
            }
            if ed.surface_offset.abs() > 1e-4 && ui.small_button("0").clicked() {
                ed.surface_offset = 0.0;
            }
        });
    }
    if ed.terrain_mode == TerrainMode::Flatten {
        ui.horizontal(|ui| {
            let mut fixed = ed.flatten_fixed.is_some();
            let r = check(ui, &mut fixed, tr("To a height", "До высоты"));
            help(st, &r, tr("Flatten to the height typed instead of the one where the drag starts (a level square, a platform)", "Выравнивать до введённой высоты, а не до высоты начала (ровная площадь, платформа)"));
            if r.changed() {
                ed.flatten_fixed = fixed.then(|| ed.cursor.map(|c| c.z as f32).unwrap_or(0.0));
            }
            if let Some(h) = &mut ed.flatten_fixed {
                ui.add(egui::DragValue::new(h).speed(0.1).fixed_decimals(2).suffix(" m"));
            }
        });
    }
    let water_by_hand = ed.terrain_mode == TerrainMode::Water && ed.water_shape != WaterShape::Brush;
    if ed.terrain_mode == TerrainMode::Water {
        ui.horizontal(|ui| {
            for (shape, label) in [(WaterShape::Lake, tr("Lake", "Озеро")), (WaterShape::River, tr("River", "Река")), (WaterShape::Brush, tr("Brush", "Кисть"))] {
                if ui.selectable_label(ed.water_shape == shape, label).clicked() {
                    ed.water_shape = shape;
                    ed.water_pts.clear();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Depth", "Глубина"));
            ui.add(egui::DragValue::new(&mut ed.water_depth).speed(0.05).range(0.2..=20.0).fixed_decimals(1).suffix(" m"));
        });
        if ed.water_shape != WaterShape::Brush {
            if ed.water_shape == WaterShape::River {
                ui.horizontal(|ui| {
                    ui.label(tr("Width", "Ширина"));
                    ui.add(egui::DragValue::new(&mut ed.river_width).speed(0.2).range(2.0..=200.0).fixed_decimals(0).suffix(" m"));
                });
            }
            ui.horizontal(|ui| {
                ui.label(tr("Banks", "Берега"));
                ui.add(egui::DragValue::new(&mut ed.water_bank).speed(0.2).range(1.0..=60.0).fixed_decimals(0).suffix(" m"));
            });
            let hint = if ed.water_shape == WaterShape::Lake {
                tr("Click the shore round and close it on the first point (Enter closes too, right-click takes a point back). The ground inside is dug to a bed and the banks slope to the shore.", "Кликайте по берегу и замкните на первой точке (Enter тоже замыкает, правый клик убирает точку). Земля внутри копается до дна, берега скошены к воде.")
            } else {
                tr("Click the river's middle line from its source on and finish on the last point (or Enter). Water in OMSI lies at one level for a tile: a river runs level.", "Кликайте по осевой реки от истока и завершите на последней точке (или Enter). Вода в OMSI на одном уровне для тайла: река течёт ровно.")
            };
            ui.label(RichText::new(hint).small().color(pal().text_dim));
        } else {
            ui.label(RichText::new(tr("The water's level is set where a stroke starts: start at the bank.", "Уровень воды берётся там, где начат мазок: начинайте у берега.")).small().color(pal().text_dim));
        }
    }
    if water_by_hand {
        return st.heightmap.panel(ui, ed);
    }
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Brush", "Кисть")).strong());
    if ed.terrain_mode == TerrainMode::AlongSpline {
        ui.label(tr("Size", "Размер"));
        ui.add(egui::Slider::new(&mut ed.brush_radius, 3.0..=150.0).suffix(" m").logarithmic(true));
    } else {
        brush_grid(ui, ed);
    }
    ui.add_space(6.0);
    if ui.button(icons::labelled(Icon::Terrain, tr("Flatten the whole terrain", "Убрать рельеф со всей карты"))).on_hover_text(tr("Every tile's ground levelled to the map's mean height; the roads, the AI paths and the junctions follow it. One undo step brings the relief back. (The satellite picture: View > Satellite overlay.)", "Земля всех тайлов выравнивается до средней высоты карты; дороги, пути ИИ и перекрёстки подстраиваются. Один шаг отмены вернёт рельеф. (Спутниковая картинка: Вид > Спутниковая подложка.)")).clicked() {
        actions.push(Action::FlattenTerrain);
    }
    st.heightmap.panel(ui, ed);
}

pub(super) fn paint_panel(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, swatches: &HashMap<String, egui::TextureHandle>, wanted: &mut Vec<String>, actions: &mut Vec<Action>) {
    let Some(doc) = ed.doc.as_mut() else { return };
    ui.label(RichText::new(tr("Ground layers", "Слои земли")).strong());
    let mut remove: Option<usize> = None;
    let mut move_layer: Option<bool> = None;
    let n = doc.global.ground_textures.len();
    // (past 8 layers the list scrolls in a box of its own, so the buttons below stay next to
    // it; the chosen layer is brought into view when it changes, by Add, a move or Remove)
    const ROW: f32 = 38.0;
    let seen_id = egui::Id::new("paint layer seen");
    let seen = ui.data(|d| d.get_temp::<usize>(seen_id));
    let reveal = seen != Some(ed.paint_layer);
    ui.data_mut(|d| d.insert_temp(seen_id, ed.paint_layer));
    Frame::new().fill(pal().field).stroke(Stroke::new(1.0, pal().border)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt("ground layers").max_height(ROW * 8.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in 0..n {
                let g = &doc.global.ground_textures[i];
                let on = ed.paint_layer == i;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
                if on && reveal {
                    ui.scroll_to_rect(rect, None);
                }
                ui.painter().rect_filled(rect, CornerRadius::ZERO, pal().row_fill(on, resp.hovered(), false));
                let sw = egui::Rect::from_min_size(rect.min + Vec2::new(3.0, 3.0), Vec2::splat(32.0));
                match swatches.get(&g.texture.to_lowercase()) {
                    Some(h) => {
                        egui::Image::new((h.id(), sw.size())).paint_at(ui, sw);
                    }
                    None => wanted.push(g.texture.clone()),
                }
                let name = std::path::Path::new(&g.texture.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                ui.painter().text(rect.min + Vec2::new(42.0, 12.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), pal().row_text(on));
                let sub = if i == 0 { tr("base ground", "основа").to_string() } else { format!("{} {}", tr("layer", "слой"), i) };
                ui.painter().text(rect.min + Vec2::new(42.0, 27.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.0), pal().text_dim);
                if resp.hovered() {
                    st.status_help = Some(g.texture.clone());
                }
                if resp.clicked() {
                    ed.paint_layer = i;
                }
            }
        });
    });
    ui.horizontal(|ui| {
        if ui.button(icons::labelled(Icon::Add, tr("Add…", "Добавить…"))).clicked() {
            st.texture_picker = Some(String::new());
            st.texture_pick_for = None;
        }
        if ui.add_enabled(ed.paint_layer > 0, egui::Button::new(icons::labelled(Icon::Delete, tr("Remove", "Убрать")))).clicked() {
            remove = Some(ed.paint_layer);
        }
        // (the order they are drawn in: a later layer over an earlier one)
        let l = ed.paint_layer;
        if ui.add_enabled(l > 1, egui::Button::new(Icon::Raise.text(14.0))).on_hover_text(tr("Up the list: drawn under the layers after it", "Выше по списку: рисуется под следующими слоями")).clicked() {
            move_layer = Some(false);
        }
        if ui.add_enabled(l > 0 && l + 1 < n, egui::Button::new(Icon::Lower.text(14.0))).on_hover_text(tr("Down the list: drawn over the layers before it", "Ниже по списку: рисуется поверх предыдущих слоёв")).clicked() {
            move_layer = Some(true);
        }
    });
    let mut detail: Option<f32> = None;
    if let Some(g) = doc.global.ground_textures.get_mut(ed.paint_layer) {
        let before = g.params;
        let size = crate::doc::mask_size(g);
        let file_name = |t: &str| t.rsplit('\\').next().filter(|n| !n.is_empty()).unwrap_or("-").to_string();
        egui::Grid::new("layer").num_columns(2).show(ui, |ui| {
            for (detail, name, hint) in [
                (false, tr("Texture", "Текстура"), tr("The layer's picture; its painting stays", "Картинка слоя; его покраска остаётся")),
                (true, tr("Detail texture", "Детальная текстура"), tr("A fine grain laid over the texture, seen close up (OMSI's detail texture)", "Мелкая фактура поверх текстуры, видна вблизи (детальная текстура OMSI)")),
            ] {
                ui.label(name).on_hover_text(hint);
                let now = if detail { &g.detail_texture } else { &g.texture };
                if ui.add(egui::Button::new(file_name(now)).truncate()).on_hover_text(format!("{now}\n{}", tr("Click to choose another", "Щёлкните, чтобы выбрать другую"))).clicked() {
                    st.texture_picker = Some(String::new());
                    st.texture_pick_for = Some((ed.paint_layer, detail));
                }
                ui.end_row();
            }
            ui.label(tr("Repeats per tile", "Повторов на тайл"));
            ui.add(egui::DragValue::new(&mut g.params[1]).range(1.0..=200.0).speed(0.5));
            ui.end_row();
            ui.label(tr("Detail repeats", "Повторов детальной"));
            ui.add(egui::DragValue::new(&mut g.params[2]).range(1.0..=400.0).speed(0.5));
            ui.end_row();
            if ed.paint_layer > 0 {
                ui.label(tr("Paint detail", "Детальность покраски")).on_hover_text(tr("How finely this layer can be painted: texels across a tile (its masks are made again at the new size)", "Насколько тонко можно красить этот слой: текселей поперёк тайла (маски пересчитываются под новый размер)"));
                egui::ComboBox::from_id_salt("paint detail").selected_text(format!("{size} ({:.1} m)", crate::doc::tile_size() / size as f64)).show_ui(ui, |ui| {
                    for p in [7.0f32, 8.0, 9.0, 10.0] {
                        let n = 1usize << p as u32;
                        if ui.selectable_label(n == size, format!("{n} ({:.1} m)", crate::doc::tile_size() / n as f64)).clicked() && n != size {
                            detail = Some(p);
                        }
                    }
                });
                ui.end_row();
            }
        });
        if g.params != before {
            let now = g.params;
            g.params = before;
            let was = (doc.global.clone(), doc.order.clone());
            doc.global.ground_textures[ed.paint_layer].params = now;
            ed.history.push_snapshot(tr("Edit ground texture", "Правка текстуры земли"), crate::history::Snapshot { global: Some(was), ..Default::default() });
            doc.global_dirty = true;
            doc.global_rev = crate::doc::next_rev();
        }
    }
    if let Some(p) = detail {
        ed.set_paint_detail(ed.paint_layer, p);
    }
    if let Some(over) = move_layer {
        ed.move_ground_layer(ed.paint_layer, over);
    }
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Brush", "Кисть")).strong());
    ui.horizontal(|ui| {
        ui.selectable_value(&mut ed.paint_erase, false, icons::labelled(Icon::Brush, tr("Paint", "Красить")));
        ui.selectable_value(&mut ed.paint_erase, true, icons::labelled(Icon::Eraser, tr("Erase", "Стирать")));
    });
    brush_grid(ui, ed);
    crate::autopaint::panel(ui, &mut st.autopaint, ed);
    let _ = actions;
    if let Some(i) = remove {
        let Some(doc) = ed.doc.as_mut() else { return };
        ed.history.begin(tr("Remove ground texture", "Удаление текстуры земли"));
        let keys: Vec<_> = doc.tiles.keys().copied().collect();
        for k in keys {
            ed.history.touch_tile(doc, k);
        }
        ed.history.touch_global(doc);
        doc.global.ground_textures.remove(i);
        for t in doc.tiles.values_mut() {
            if i < t.masks.len() {
                t.masks.remove(i);
            }
            t.touch_masks();
        }
        doc.global_dirty = true;
        doc.global_rev = crate::doc::next_rev();
        ed.history.commit();
        ed.paint_layer = ed.paint_layer.min(doc.global.ground_textures.len().saturating_sub(1));
    }
}

/// The two snapping buttons of a selected object; which of them was clicked.
pub(super) fn snap_buttons(ui: &mut egui::Ui, vertex_on: bool, edge_on: bool) -> (bool, bool) {
    ui.horizontal_wrapped(|ui| {
        let v = ui.add(egui::Button::new(icons::labelled(Icon::Snap, &format!("{}{}", tr("Snap vertex", "Привязать вершину"), crate::controls::key_hint(crate::controls::Cmd::SnapVertex)))).selected(vertex_on))
            .on_hover_text(tr("Snap a vertex of this object to another vertex", "Привязать вершину объекта к другой вершине"))
            .clicked();
        let e = ui.add(egui::Button::new(icons::labelled(Icon::Line, &format!("{}{}", tr("Snap edge", "Привязать ребро"), crate::controls::key_hint(crate::controls::Cmd::SnapEdge)))).selected(edge_on))
            .on_hover_text(tr("Snap an edge of this object to another edge or road", "Привязать ребро объекта к другому ребру или дороге"))
            .clicked();
        (v, e)
    })
    .inner
}

/// The snapping buttons, started or stopped on the editor at once.
fn snap_buttons_for(ui: &mut egui::Ui, ed: &mut Editor) {
    let (v, e) = snap_buttons(ui, ed.vertex_snap.is_some(), ed.edge_snap.is_some());
    if v {
        if ed.vertex_snap.is_some() {
            ed.cancel_vertex_snap();
        } else {
            ed.start_vertex_snap();
        }
    }
    if e {
        if ed.edge_snap.is_some() {
            ed.cancel_edge_snap();
        } else {
            ed.start_edge_snap();
        }
    }
}

