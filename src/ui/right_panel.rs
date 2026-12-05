//! The right panel: the properties of what is selected and of the map.

use super::*;

pub(crate) fn prop_row(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(name).color(pal().text_dim));
    add(ui);
    ui.end_row();
}

/// The tile clicked last (Tiles tool): its water on or off and its height, and whether its
/// lamps light the ground at night.
pub(super) fn water_panel(ui: &mut egui::Ui, ed: &mut Editor) {
    let Some((k, water, lowest)) = ed.picked_tile.and_then(|k| ed.doc.as_ref()?.tiles.get(&k).map(|t| (k, t.water, t.terrain.heights.iter().copied().fold(f32::MAX, f32::min)))) else { return };
    ui.add_space(10.0);
    ui.label(RichText::new(format!("{} {}, {}", tr("Tile", "Тайл"), k.0, k.1)).strong());
    let mut on = water.is_some();
    let mut level = water.map(|w| (w[0] + w[1] + w[2] + w[3]) / 4.0).unwrap_or(lowest + 1.0);
    let mut change = false;
    ui.horizontal(|ui| {
        change |= check(ui, &mut on, tr("Water", "Вода")).on_hover_text(tr("A water surface over the whole tile: it shows where the ground lies below it (lower the ground with the Terrain tool for a lake or a river)", "Водная гладь на весь тайл: видна там, где земля ниже неё (опустите землю инструментом «Рельеф» для озера или реки)")).changed();
        if on {
            change |= ui.add(egui::DragValue::new(&mut level).speed(0.05).max_decimals(2).prefix(tr("at ", "на ")).suffix(" m")).changed();
        }
    });
    if change {
        ed.set_water(k, on.then_some(level));
    } else {
        ed.end_panel_step_if_idle(ui.ctx());
    }
    let mut lamps = ed.doc.as_ref().and_then(|d| d.tiles.get(&k)).map(|t| t.tile.variable_terrain_lightmap).unwrap_or(false);
    if check(ui, &mut lamps, tr("Lamps light the ground at night", "Фонари освещают землю ночью")).on_hover_text(tr("The game works out the light pools of the street lamps on and round this tile when it loads it ([variable_terrainlightmap]); off, it shows the tile's light map file as it is", "Игра рассчитывает пятна света фонарей на этом тайле и вокруг при загрузке ([variable_terrainlightmap]); выключено: показывает файл карты освещения тайла как есть")).changed() {
        ed.set_tile_lamplight(k, lamps);
    }
}

/// The edits made this session: a click on one goes back (or forward) to just after it.
pub(super) fn history_window(ctx: &egui::Context, st: &mut UiState, ed: &Editor, actions: &mut Vec<Action>) {
    if !st.history_open {
        return;
    }
    let (undo, redo) = ed.history.steps();
    let mut open = st.history_open;
    egui::Window::new(icons::labelled(Icon::History, tr("Edit history", "История правок"))).id(egui::Id::new("edit history")).open(&mut open).default_pos([340.0, 120.0]).default_size([300.0, 380.0]).resizable(true).show(ctx, |ui| {
        ui.label(RichText::new(tr("Click a step to go back to just after it", "Клик по шагу: вернуться к состоянию сразу после него")).small().color(pal().text_dim));
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            if ui.selectable_label(undo.is_empty(), RichText::new(tr("Opened", "Открыто")).italics()).clicked() {
                actions.extend((0..undo.len()).map(|_| Action::Undo));
            }
            for (i, l) in undo.iter().enumerate() {
                let last = i + 1 == undo.len();
                if ui.selectable_label(last, *l).clicked() {
                    actions.extend((0..undo.len() - i - 1).map(|_| Action::Undo));
                }
            }
            for (i, l) in redo.iter().enumerate() {
                if ui.selectable_label(false, RichText::new(*l).color(pal().text_dim)).clicked() {
                    actions.extend((0..i + 1).map(|_| Action::Redo));
                }
            }
        });
    });
    st.history_open = open;
}

pub(super) fn properties(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, lib: &Library, actions: &mut Vec<Action>) {
    let Some(sel) = ed.selected else {
        map_properties(ui, st, ed, lib, actions);
        return;
    };
    if ed.selection().len() > 1 {
        crate::ui_edit::group_properties(ui, ed, lib, st.parent_lights.as_ref(), actions);
        let presets = st.rule_presets.clone();
        crate::ui_path_rules::section(ui, ed, lib, &presets, actions);
        let objects = ed.selection().iter().filter(|s| !matches!(s, Sel::Spline(..))).count();
        let splines = ed.selection().len() - objects;
        Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| crate::ui_mesh::many_panel(ui, &mut st.keep_cutters, objects, splines, actions));
        return;
    }
    section(ui, Icon::Tune, tr("Properties", "Свойства"));
    let mut delete = false;
    let mut changed_labels: Option<Vec<String>> = None;
    // (the rename leaves the stop across the road alone: it was split from it)
    let mut skip_twins = false;
    let mut new_rot: Option<[f64; 3]> = None;
    let mut new_lift: Option<f64> = None;
    let mut new_scale: Option<(bool, glam::DVec3)> = None;
    let mut new_name: Option<String> = None;
    let mut new_pos: Option<(f64, f64)> = None;
    let mut ends = crate::ui_edit::EndsEdit::default();
    let mut spline_change: Option<(Option<String>, Option<bool>)> = None;
    // (skew at the start and the end, the ground's mode: 0 none, 1 cut under it, 2–4 the
    // ends held)
    let mut spline_extra: Option<(f64, f64, u8)> = None;
    let mut whole_road = false;
    // (the piece joined at the start (false) or the end (true), to select)
    let mut step: Option<bool> = None;
    let mut knife = false;
    let mut join_next = false;
    let mut reverse = false;
    let mut lay = false;
    let mut align_road = false;
    let mut lean = false;
    let mut lean_surface = false;
    let mut alike = false;
    let mut replace_obj: Option<String> = None;
    let mut detach_road = false;
    let mut arm_attach: Option<bool> = None;
    let mut toggle_vertex_snap = false;
    let mut toggle_edge_snap = false;
    let v_armed = ed.vertex_snap.is_some();
    let e_armed = ed.edge_snap.is_some();
    // (an attached object's place on its road, its row's shape, and its world rotation)
    let mut new_att: Option<(Option<f64>, Option<f64>, Option<f64>)> = None;
    let mut new_row: Option<(Option<f64>, Option<f64>, Option<bool>)> = None;
    let Some(doc) = ed.doc.as_ref() else { return };
    let view = match sel {
        Sel::Object(k, id) => crate::selection::any_object(doc, k, id).map(|o| (k, id, o.clone(), None)),
        Sel::Attached(k, id) => crate::selection::attachment_view(doc, k, id).map(|(k, id, o, att)| (k, id, o, Some(att))),
        Sel::Spline(..) => None,
    };
    Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
        match sel {
            Sel::Object(..) | Sel::Attached(..) => {
                // (a `[splineAttachement]` record is shown as the object it is, standing where
                // its first copy does: its road's place instead of east and north)
                let Some((k, id, o, att)) = view else { return };
                let o = &o;
                let a = lib.find(&o.file);
                let name = a.map(|a| a.name.clone()).unwrap_or_else(|| o.file.rsplit('\\').next().unwrap_or("").to_string());
                long_label(ui, &name, egui::TextStyle::Body, pal().text_strong);
                long_label(ui, &o.file, egui::TextStyle::Small, pal().text_dim);
                // its textures' PBR maps: made here (Configure) or not yet (Create)
                let made = st.pbr_made.as_ref().filter(|(rel, _)| rel.eq_ignore_ascii_case(&o.file)).map(|(_, m)| *m).unwrap_or(false);
                let label = if made { tr("Configure PBR", "Настроить PBR") } else { tr("Create PBR", "Создать PBR") };
                let r = ui.button(icons::labelled(Icon::Texture, label));
                help(st, &r, tr("Normal, roughness, metal and shadow maps made from the object's textures, tuned and written as openOMSI reads them", "Карты нормалей, шероховатости, металла и теней из текстур объекта: настроить и записать так, как их читает openOMSI"));
                if r.clicked() {
                    actions.push(Action::PbrForObject(o.file.clone()));
                }
                // its paths, if it is a crossing: edited in a copy of the object
                if matches!(sel, Sel::Object(..)) {
                    let r = ui.button(icons::labelled(Icon::Crossing, tr("Crossing editor", "Редактор перекрёстка")));
                    help(st, &r, tr("The paths of a crossing or junction object, its blocking and its traffic light program, edited as OMSI 2's crossing editor does: the object's own file, the old one kept as a .bak", "Пути перекрёстка или перекрёстка-объекта, их блокировки и программу светофора правят, как в редакторе перекрёстков OMSI 2: в собственном файле объекта, прежний остаётся как .bak"));
                    if r.clicked() {
                        actions.push(Action::CrossingPaths);
                    }
                }
                ui.add_space(4.0);
                egui::Grid::new("obj").num_columns(2).spacing(Vec2::new(8.0, 5.0)).show(ui, |ui| {
                    prop_row(ui, tr("Type", "Тип"), |ui| {
                        ui.label(a.map(|a| a.category.label()).unwrap_or("-"));
                    });
                    prop_row(ui, "ID", |ui| {
                        ui.label(id.to_string());
                    });
                    prop_row(ui, tr("Tile", "Тайл"), |ui| {
                        ui.label(format!("{}, {}", k.0, k.1));
                    });
                    if let Some(p) = o.parent_id {
                        prop_row(ui, tr("Hangs on", "Висит на"), |ui| {
                            ui.label(format!("ID {p} · {} {}", tr("point", "точка"), o.attach_index));
                        });
                    }
                    if let Some(att) = &att {
                        // (where it lies on its road: distance along from the chain's start,
                        // beside the centre line, and height above the road - OMSI's own way)
                        let mut v = [att.along, att.beside, att.height];
                        prop_row(ui, tr("Location", "Положение"), |ui| {
                            let ch = crate::ui_xform::xyz(ui, &mut v, 0.05, " m", 3, None, [tr("Along the road", "Вдоль дороги"), tr("Beside it (right +)", "Сбоку (вправо +)"), tr("Above the road", "Над дорогой")]);
                            if ch[0] || ch[1] || ch[2] {
                                new_att = Some((ch[0].then_some(v[0]), ch[1].then_some(v[1]), ch[2].then_some(v[2])));
                            }
                        });
                    } else if o.parent_id.is_none() {
                        // (on the map, in metres; past a tile's edge it goes over to the next one;
                        // the height is the world's, whatever the object keeps it as)
                        let org = crate::doc::tile_origin(k);
                        let abs = a.map(|a| a.abs_height).unwrap_or(false);
                        let ground = doc.ground(glam::DVec2::new(o.pos[0] + org.x, o.pos[1] + org.y));
                        let mut v = [o.pos[0] + org.x, o.pos[1] + org.y, if abs { o.pos[2] } else { ground + o.pos[2] }];
                        prop_row(ui, tr("Location", "Положение"), |ui| {
                            let ch = crate::ui_xform::xyz(ui, &mut v, 0.05, " m", 3, None, [tr("East", "Восток"), tr("North", "Север"), tr("Height above sea level", "Высота над уровнем моря")]);
                            if ch[0] || ch[1] {
                                new_pos = Some((v[0] - org.x, v[1] - org.y));
                            }
                            if ch[2] {
                                new_lift = Some(if abs { v[2] } else { v[2] - ground });
                            }
                        });
                        if !abs {
                            prop_row(ui, "", |ui| {
                                ui.label(RichText::new(format!("{} {:.2} m", tr("above the ground:", "над землёй:"), o.pos[2])).small().color(pal().text_dim)).on_hover_text(tr("OMSI keeps this object's height above the ground under it: moved elsewhere it stays as high above the ground there", "OMSI хранит высоту этого объекта над землёй под ним: перенесённый в другое место, он остаётся на той же высоте над землёй"));
                            });
                        }
                    }
                    prop_row(ui, tr("Rotation", "Поворот"), |ui| {
                        // (X: tilt forward, Y: bank to the side, Z: heading, as the gizmo's rings)
                        let r = o.rot;
                        let mut v = [r[1], r[2], r[0]];
                        ui.vertical(|ui| {
                            let ch = crate::ui_xform::xyz(ui, &mut v, 0.01, "°", 2, Some((-360.0, 720.0)), [tr("Tilt forward (pitch)", "Наклон вперёд (тангаж)"), tr("Bank to the side (roll)", "Крен вбок"), tr("Heading", "Направление (курс)")]);
                            if ch.iter().any(|c| *c) {
                                new_rot = Some([v[2].rem_euclid(360.0), v[0], v[1]]);
                            }
                            ui.horizontal(|ui| {
                                if icons::small(ui, Icon::Road, tr("Turn it the way the nearest road runs beside it", "Повернуть по ходу ближайшей дороги рядом")).clicked() {
                                    align_road = true;
                                }
                                if icons::small(ui, Icon::Terrain, crate::ui_edit::lean_help()).clicked() {
                                    lean = true;
                                }
                                if icons::small(ui, Icon::Layers, crate::ui_edit::lean_surface_help()).clicked() {
                                    lean_surface = true;
                                }
                                if (r[1] != 0.0 || r[2] != 0.0) && icons::small(ui, Icon::Restart, tr("Stand it upright again", "Поставить ровно")).clicked() {
                                    new_rot = Some([r[0].rem_euclid(360.0), 0.0, 0.0]);
                                }
                            });
                        });
                    });
                    if att.is_none() && o.parent_id.is_none() {
                        prop_row(ui, tr("Scale", "Масштаб"), |ui| {
                            let now = crate::scaled::base_of(&o.file).1;
                            if let Some((done, v)) = crate::ui_xform::scale(ui, egui::Id::new(("scale", id)), [now.x, now.y, now.z], &mut st.scale_uniform) {
                                let f = glam::DVec3::new(v[0] / now.x.max(1e-6), v[1] / now.y.max(1e-6), v[2] / now.z.max(1e-6));
                                new_scale = Some((done, f));
                            }
                        });
                    }
                });
                // (an attached object's row: how often it repeats round its road)
                if let Some(att) = &att {
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("Along the road", "Вдоль дороги")).strong());
                    let copies = att.copies();
                    let mut every = att.interval;
                    let mut count = copies as i32;
                    let mut tilt = att.tilt;
                    let mut changed: Option<(Option<f64>, Option<f64>, Option<bool>)> = None;
                    egui::Grid::new("att row").num_columns(2).spacing(Vec2::new(8.0, 5.0)).show(ui, |ui| {
                        prop_row(ui, tr("Every", "Шаг"), |ui| {
                            // (0: one object only)
                            let r = ui.add(egui::DragValue::new(&mut every).speed(0.1).range(0.0..=500.0).max_decimals(2).suffix(" m")).on_hover_text(tr("Distance between two copies; 0: one object only", "Расстояние между копиями; 0: только один объект"));
                            if r.changed() {
                                changed = Some((Some(every.max(0.0)), None, None));
                            }
                        });
                        prop_row(ui, tr("Count", "Количество"), |ui| {
                            let r = ui.add_enabled(att.interval > 1e-6, egui::DragValue::new(&mut count).speed(0.2).range(1..=2000)).on_hover_text(tr("How many copies stand along the road", "Сколько копий стоит вдоль дороги"));
                            if r.changed() {
                                changed = Some((None, Some((count.max(1) - 1) as f64), None));
                            }
                        });
                        prop_row(ui, "", |ui| {
                            if check(ui, &mut tilt, tr("Lean with the road", "Наклон вместе с дорогой")).changed() {
                                changed = Some((None, None, Some(tilt)));
                            }
                        });
                    });
                    if let Some((i, c, t)) = changed {
                        new_row = Some((i, c.map(|c| c * every.max(1e-6)), t));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(icons::labelled(Icon::Road, tr("Detach from the spline", "Отделить от сплайна"))).on_hover_text(tr("It becomes a free object where it stands. A row of several copies becomes one object; an object at an absolute height keeps the height above the ground there.", "Он становится свободным объектом там, где стоит. Ряд из нескольких копий станет одним объектом; объект с абсолютной высотой сохранит высоту над землёй там.")).clicked() {
                            detach_road = true;
                        }
                    });
                }
                if att.is_none() && o.parent_id.is_none() {
                    let armed = ed.sample == Some(Sample::Attach) && ed.attach_to == [(k, id)];
                    let tip = crate::editor::attach_hint(1);
                    if ui.add(egui::Button::new(icons::labelled(Icon::Road, tr("Attach to the spline", "Прикрепить к сплайну"))).selected(armed)).on_hover_text(tip).clicked() {
                        arm_attach = Some(!armed);
                    }
                }
                let (v, e) = super::left_panel::snap_buttons(ui, v_armed, e_armed);
                toggle_vertex_snap |= v;
                toggle_edge_snap |= e;
                let is_stop = a.map(|a| a.is_bus_stop).unwrap_or(false);
                let is_entry = a.map(|a| a.is_entry_point).unwrap_or(false);
                if is_entry {
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("Start point", "Точка старта")).strong());
                    if let Some(e) = doc.global.entry_points.iter().find(|e| e.object_id == id) {
                        let mut n = e.name.clone();
                        if ui.add(egui::TextEdit::singleline(&mut n).desired_width(f32::INFINITY)).changed() {
                            new_name = Some(n);
                        }
                    }
                }
                let mut labels = o.extra.clone();
                // (the model's names for its labels, once it is read)
                // (a tree keeps its own picture, height and width in them)
                let tree = lib.find(&o.file).map(|a| a.category == crate::library::Category::Trees).unwrap_or(false);
                let tree_names = [tr("Picture", "Картинка").to_string(), tr("Height", "Высота").to_string(), tr("Ratio", "Пропорции").to_string()];
                let names: &[String] = if tree { &tree_names } else { st.obj_info.as_ref().filter(|i| i.file.eq_ignore_ascii_case(&o.file)).map(|i| i.labels.as_slice()).unwrap_or(&[]) };
                if is_stop || !labels.is_empty() || (!names.is_empty() && !tree) {
                    ui.add_space(6.0);
                    ui.label(RichText::new(if is_stop { tr("Stop name", "Название остановки") } else if tree { tr("This tree", "Это дерево") } else { tr("Texts", "Тексты") }).strong());
                    if !is_stop && !tree && !names.is_empty() {
                        ui.label(RichText::new(tr("Shown on the object (@ starts a new line)", "Видны на объекте (@: новая строка)")).small().color(pal().text_dim));
                    }
                    let n = if is_stop { 1 } else { labels.len().max(names.len()).max(1) };
                    while labels.len() < n {
                        labels.push(String::new());
                    }
                    let mut any = false;
                    egui::Grid::new("labels").num_columns(2).spacing(Vec2::new(8.0, 4.0)).show(ui, |ui| {
                        for (i, l) in labels.iter_mut().take(n).enumerate() {
                            let name = names.get(i).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| format!("{} {}", tr("Text", "Текст"), i + 1));
                            ui.label(RichText::new(name).color(pal().text_dim));
                            if ui.add(egui::TextEdit::singleline(l).desired_width(f32::INFINITY)).changed() {
                                any = true;
                            }
                            ui.end_row();
                        }
                    });
                    if is_stop {
                        if crate::ui_stops::settings(ui, &mut labels) {
                            any = true;
                        }
                        let stops = crate::stops::all(doc);
                        let at = crate::doc::tile_origin(k) + glam::DVec2::new(o.pos[0], o.pos[1]);
                        match crate::ui_stops::pair(ui, &stops, id) {
                            Some(crate::ui_stops::PairAction::Split) => {
                                labels[0] = crate::stops::unique_name(&stops, Some(id), &format!("{} 2", labels[0].trim()), at);
                                skip_twins = true;
                                any = true;
                            }
                            Some(crate::ui_stops::PairAction::MakeUnique) => {
                                labels[0] = crate::stops::unique_name(&stops, Some(id), &labels[0], at);
                                any = true;
                            }
                            None => {}
                        }
                    }
                    if any {
                        // (trailing empty labels are not written)
                        while labels.len() > 1 && labels.last().map(|l| l.is_empty()).unwrap_or(false) && labels.len() > o.extra.len() {
                            labels.pop();
                        }
                        changed_labels = Some(labels);
                    }
                }
                // the model: its size, and its textures with their PBR maps
                if let Some(info) = st.obj_info.as_ref().filter(|i| i.file.eq_ignore_ascii_case(&o.file)) {
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(icons::heading(Icon::Cube, tr("Model", "Модель"))).icon(group_icon).default_open(true).show(ui, |ui| {
                        egui::Grid::new("model info").num_columns(2).spacing(Vec2::new(8.0, 4.0)).show(ui, |ui| {
                            prop_row(ui, tr("Size", "Размер"), |ui| {
                                ui.label(format!("{:.1} × {:.1} × {:.1} m", info.size[0], info.size[1], info.size[2]));
                            });
                            prop_row(ui, tr("Triangles", "Треугольники"), |ui| {
                                ui.label(info.triangles.to_string());
                            });
                        });
                        // the pieces it was made of, each with the transparency of its materials (an
                        // imported model's can be changed)
                        // (an openMapper object's materials are set in its Mesh section: its files are
                        // written from there)
                        let imported = o.file.to_lowercase().contains("\\imported\\") && !o.file.to_lowercase().contains("\\openmapper\\");
                        if !info.pieces.is_empty() {
                            ui.label(RichText::new(format!("{} ({})", tr("Parts", "Части"), info.pieces.len())).color(pal().text_dim));
                        }
                        for (pi, piece) in info.pieces.iter().enumerate() {
                            egui::CollapsingHeader::new(RichText::new(format!("{} {} · {} {}", tr("Part", "Часть"), pi + 1, piece.triangles, tr("triangles", "треугольников"))).small()).id_salt(("piece", pi)).show(ui, |ui| {
                                for (mi, (tex, index, alpha)) in piece.materials.iter().enumerate() {
                                    // (a texture's long name stays in the panel: it was wider than the panel's range
                                    // for a model made of many, and the map view slid away under the click)
                                    ui.vertical(|ui| {
                                        long_label(ui, if tex.is_empty() { tr("colour only", "только цвет") } else { tex }, egui::TextStyle::Small, ui.visuals().text_color());
                                        let names = [tr("opaque", "непрозрачный"), tr("cut out", "вырезной"), tr("blended", "полупрозрачный")];
                                        let mut v = (*alpha).min(2);
                                        ui.add_enabled_ui(imported && !tex.is_empty(), |ui| {
                                            egui::ComboBox::from_id_salt(("alpha", pi, mi)).selected_text(names[v as usize]).width(110.0).show_ui(ui, |ui| {
                                                for (n, name) in names.iter().enumerate() {
                                                    ui.selectable_value(&mut v, n as u8, *name);
                                                }
                                            }).response.on_hover_text(tr("How the texture's transparency is used: cut out for leaves and fences, blended for glass", "Как используется прозрачность текстуры: вырезной: листья и заборы, полупрозрачный: стекло"));
                                        });
                                        if v != *alpha {
                                            actions.push(Action::SetAlpha(o.file.clone(), pi, tex.clone(), *index, v));
                                        }
                                    });
                                }
                            });
                        }
                        ui.label(RichText::new(tr("Textures", "Текстуры")).color(pal().text_dim));
                        for (name, pbr) in &info.textures {
                            if *pbr {
                                long_label(ui, &format!("{name} · PBR"), egui::TextStyle::Small, pal().accent);
                            } else {
                                long_label(ui, name, egui::TextStyle::Small, ui.visuals().text_color());
                            }
                        }
                    });
                }
            }
            Sel::Spline(k, id) => {
                let Some(s) = doc.spline(k, id) else { return };
                let a = lib.find(&s.file);
                ui.label(RichText::new(a.map(|a| a.name.clone()).unwrap_or_else(|| s.file.clone())).strong().color(pal().text_strong));
                ui.label(RichText::new(&s.file).small().color(pal().text_dim));
                let made = st.pbr_made.as_ref().filter(|(rel, _)| rel.eq_ignore_ascii_case(&s.file)).map(|(_, m)| *m).unwrap_or(false);
                let r = ui.button(icons::labelled(Icon::Texture, if made { tr("Configure PBR", "Настроить PBR") } else { tr("Create PBR", "Создать PBR") }));
                help(st, &r, tr("Normal, roughness, metal and shadow maps made from the road type's textures", "Карты нормалей, шероховатости, металла и теней из текстур типа дороги"));
                if r.clicked() {
                    actions.push(Action::PbrForSpline(s.file.clone()));
                }
                let r = ui.button(icons::labelled(Icon::Profile, tr("Spline editor", "Редактор сплайнов")));
                help(st, &r, tr("Edit this spline's .sli: its cross-section in 2D and 3D, faces, textures and their mapping, lanes and height profiles", "Править .sli этого сплайна: сечение в 2D и 3D, грани, текстуры и их развёртку, полосы и профили высот"));
                if r.clicked() {
                    actions.push(Action::SplineEditor(Some(s.file.clone())));
                }
                ui.add_space(4.0);
                egui::Grid::new("spl").num_columns(2).spacing(Vec2::new(8.0, 5.0)).show(ui, |ui| {
                    prop_row(ui, "ID", |ui| {
                        ui.label(id.to_string());
                    });
                    prop_row(ui, tr("Length", "Длина"), |ui| {
                        let mut l = s.length;
                        // (the range takes in what is there: a value pulled into it would count as typed)
                        if ui.add(egui::DragValue::new(&mut l).speed(0.1).range(s.length.min(0.5)..=s.length.max(5000.0)).max_decimals(2).suffix(" m")).changed() && l != s.length {
                            ed.shape_request = Some((k, id, l, s.radius));
                        }
                    });
                    prop_row(ui, tr("Radius", "Радиус"), |ui| {
                        ui.horizontal(|ui| {
                            let mut r = s.radius.abs();
                            // (f64::signum gives 1 for 0: a straight is no side)
                            let mut side = if s.radius == 0.0 { 0.0 } else { s.radius.signum() };
                            let mut changed = false;
                            if side != 0.0 {
                                // (any radius, to the decimal: a thin wall's pillar has one of 0.3 m)
                                changed = ui.add(egui::DragValue::new(&mut r).speed((s.radius.abs() * 0.02).clamp(0.005, 0.5)).range(s.radius.abs().min(0.01)..=s.radius.abs().max(20000.0)).max_decimals(3).suffix(" m")).changed() && r != s.radius.abs();
                            }
                            egui::ComboBox::from_id_salt("bend").selected_text(if side > 0.0 { tr("right", "вправо") } else if side < 0.0 { tr("left", "влево") } else { tr("straight", "прямая") }).width(80.0).show_ui(ui, |ui| {
                                for (v, name) in [(0.0, tr("straight", "прямая")), (-1.0, tr("left", "влево")), (1.0, tr("right", "вправо"))] {
                                    if ui.selectable_value(&mut side, v, name).changed() {
                                        changed = true;
                                    }
                                }
                            });
                            if changed {
                                // (a straight made a bend starts gently: ten times its length)
                                let r = if r == 0.0 { (s.length * 10.0).max(50.0) } else { r };
                                ed.shape_request = Some((k, id, s.length, side * r));
                            }
                        });
                    });
                    prop_row(ui, tr("Linked", "Связи"), |ui| {
                        step = crate::ui_edit::linked_steps(ui, s.prev_id != 0, s.next_id != 0);
                    });
                    prop_row(ui, tr("Mirrored", "Зеркально"), |ui| {
                        let mut m = s.mirror;
                        if check(ui, &mut m, "").changed() {
                            spline_change = Some((None, Some(m)));
                        }
                    });
                    let mut skew = (s.skew_start, s.skew_end);
                    let mut mode = s.terrain_align.map(|v| v as u8).unwrap_or(s.terrain_align_flag as u8);
                    prop_row(ui, tr("Skew", "Скос"), |ui| {
                        ui.horizontal(|ui| {
                            let a = ui.add(egui::DragValue::new(&mut skew.0).speed(0.01).range(-4.0..=4.0).max_decimals(3)).on_hover_text(tr("The start cut on a slant: 1 is 45° (two fences meeting at a corner: 1 and -1)", "Скошенный срез в начале: 1: это 45° (два забора в углу: 1 и -1)"));
                            let b = ui.add(egui::DragValue::new(&mut skew.1).speed(0.01).range(-4.0..=4.0).max_decimals(3)).on_hover_text(tr("The end cut on a slant", "Скошенный срез в конце"));
                            if a.changed() || b.changed() {
                                spline_extra = Some((skew.0, skew.1, mode));
                            }
                        });
                    });
                    prop_row(ui, tr("Ground", "Земля"), |ui| {
                        let names = [tr("as it is", "как есть"), tr("cut away under it", "вырезать под ним"), tr("cut, held at the end", "вырезать, до конца"), tr("cut, held at the start", "вырезать, от начала"), tr("cut, held at both ends", "вырезать, оба конца")];
                        let before = mode;
                        egui::ComboBox::from_id_salt("terrain align").selected_text(names[(mode as usize).min(4)]).width(170.0).show_ui(ui, |ui| {
                            for (i, n) in names.iter().enumerate() {
                                ui.selectable_value(&mut mode, i as u8, *n);
                            }
                        })
                        .response
                        .on_hover_text(tr("A hole in the ground under it, as for a tunnel, an underpass or a pit (OMSI's terrain align)", "Дыра в земле под ним, как для тоннеля, подземного перехода или ямы (terrain align в OMSI)"));
                        if mode != before {
                            spline_extra = Some((skew.0, skew.1, mode));
                        }
                    });
                });
                if ui.small_button(icons::labelled(Icon::Ground, tr("Lay on the ground", "Положить на землю"))).on_hover_text(crate::ui_edit::lay_help()).clicked() {
                    lay = true;
                }
                if ui.small_button(icons::labelled(Icon::Reverse, tr("Reverse direction", "Развернуть направление"))).on_hover_text(crate::ui_edit::reverse_help()).clicked() {
                    reverse = true;
                }
                if s.prev_id != 0 || s.next_id != 0 {
                    if ui.small_button(icons::labelled(Icon::SelectAll, tr("Select the whole road", "Выбрать всю дорогу"))).on_hover_text(tr("Every piece linked on from this one (or double-click the road)", "Все куски, связанные с этим (или двойной клик по дороге)")).clicked() {
                        whole_road = true;
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    let b = egui::Button::new(icons::labelled(Icon::Cut, tr("Cut", "Разрезать"))).small().selected(ed.cutting);
                    if ui.add(b).on_hover_text(crate::ui_edit::knife_help()).clicked() {
                        knife = true;
                    }
                    if s.next_id != 0 && ui.small_button(icons::labelled(Icon::Link, tr("Join with the next piece", "Соединить со следующим куском"))).on_hover_text(tr("One piece again with the one after it, where the two make one curve", "Снова один кусок со следующим, если вместе они образуют одну кривую")).clicked() {
                        join_next = true;
                    }
                });
                let shown = ed.heading_shown.filter(|(kk, iid, _, _)| *kk == k && *iid == id).map(|(_, _, at, h)| (at, h));
                ends = crate::ui_edit::spline_ends(ui, doc, k, id, shown);
                if let Some(rt) = &ed.road_type {
                    if !rt.eq_ignore_ascii_case(&s.file) {
                        let n = lib.find(rt).map(|a| a.name.clone()).unwrap_or_else(|| rt.clone());
                        ui.add_space(4.0);
                        if ui.button(icons::labelled(Icon::Swap, &format!("{} «{}»", tr("Replace with", "Заменить на"), n))).clicked() {
                            spline_change = Some((Some(rt.clone()), None));
                        }
                    }
                }
            }
        }
        // an object becomes the one chosen in the Objects catalogue (where it stands, turned so)
        if let (Some(ot), true) = (ed.object_type.clone(), matches!(sel, Sel::Object(..) | Sel::Attached(..))) {
            let now = match sel {
                Sel::Object(k, id) => ed.doc.as_ref().and_then(|d| crate::selection::any_object(d, k, id)).map(|o| o.file.clone()),
                Sel::Attached(k, id) => ed.doc.as_ref().and_then(|d| d.attachment(k, id)).map(|a| a.file.clone()),
                Sel::Spline(..) => None,
            }
            .unwrap_or_default();
            if !ot.eq_ignore_ascii_case(&now) {
                let n = lib.find(&ot).map(|a| a.name.clone()).unwrap_or_else(|| ot.clone());
                ui.add_space(4.0);
                if ui.button(icons::labelled(Icon::Swap, &format!("{} «{}»", tr("Replace with", "Заменить на"), n))).on_hover_text(tr("The object chosen in the Objects tool's catalogue takes this one's place", "Объект, выбранный в каталоге инструмента «Объекты», встаёт на место этого")).clicked() {
                    replace_obj = Some(ot);
                }
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(icons::labelled(Icon::Focus, tr("Go to", "Перейти"))).clicked() {
                actions.push(Action::FocusSelection);
            }
            let is_tree = match sel {
                Sel::Object(k, id) => ed.doc.as_ref().and_then(|d| crate::selection::any_object(d, k, id)).and_then(|o| lib.find(&o.file)).map(|a| a.category == crate::library::Category::Trees).unwrap_or(false),
                _ => false,
            };
            if matches!(sel, Sel::Object(..)) && !is_tree && ui.button(icons::labelled(Icon::Flatten, tr("Level ground", "Выровнять землю"))).on_hover_text(tr("The ground under it made level with its foot, blending in 3 m round it (a house on a slope)", "Земля под ним: ровно на уровне основания, с плавным переходом 3 м вокруг (дом на склоне)")).clicked() {
                ed.level_request = true;
            }
            if ui.button(icons::labelled(Icon::SelectAll, tr("All like it", "Все такие"))).on_hover_text(tr("Select every one of this type on the map", "Выбрать все такие на карте")).clicked() {
                alike = true;
            }
            if ui.button(icons::labelled(Icon::Delete, tr("Delete", "Удалить"))).clicked() {
                delete = true;
            }
        });
    });
    if let Some(on) = arm_attach {
        if on {
            if let Sel::Object(k, id) = sel {
                ed.arm_attach(vec![(k, id)]);
            }
        } else {
            ed.sample = None;
            ed.attach_to.clear();
        }
    }
    if toggle_vertex_snap {
        if v_armed {
            ed.cancel_vertex_snap();
        } else {
            ed.start_vertex_snap();
        }
    }
    if toggle_edge_snap {
        if e_armed {
            ed.cancel_edge_snap();
        } else {
            ed.start_edge_snap();
        }
    }
    // (an object's rules only where it has paths, or rules already)
    let has_paths = match sel {
        Sel::Object(k, id) => {
            let file = ed.doc.as_ref().and_then(|d| crate::selection::any_object(d, k, id)).map(|o| (o.file.clone(), !o.rules.is_empty()));
            file.map(|(f, r)| r || st.obj_info.as_ref().filter(|i| i.file.eq_ignore_ascii_case(&f)).map(|i| i.paths > 0).unwrap_or(false)).unwrap_or(false)
        }
        Sel::Attached(k, id) => {
            let file = ed.doc.as_ref().and_then(|d| d.attachment(k, id)).map(|a| (a.file.clone(), !a.rules.is_empty()));
            file.map(|(f, r)| r || st.obj_info.as_ref().filter(|i| i.file.eq_ignore_ascii_case(&f)).map(|i| i.paths > 0).unwrap_or(false)).unwrap_or(false)
        }
        Sel::Spline(..) => true,
    };
    let attach_points = match sel {
        Sel::Object(k, id) => ed.doc.as_ref().and_then(|d| crate::selection::any_object(d, k, id)).and_then(|o| st.obj_info.as_ref().filter(|i| i.file.eq_ignore_ascii_case(&o.file))).map(|i| i.attach_points).unwrap_or(0),
        Sel::Attached(k, id) => ed.doc.as_ref().and_then(|d| d.attachment(k, id)).and_then(|a| st.obj_info.as_ref().filter(|i| i.file.eq_ignore_ascii_case(&a.file))).map(|i| i.attach_points).unwrap_or(0),
        _ => 0,
    };
    let obj_info = st.obj_info.clone();
    let parent_lights = st.parent_lights.clone();
    if alike {
        let n = ed.select_alike(sel);
        ed.toast(format!("{} {n}", tr("Selected:", "Выбрано:")));
        return;
    }
    if delete {
        ed.delete_selected();
        return;
    }
    if ed.doc.is_none() {
        return;
    }
    match sel {
        Sel::Object(k, id) => {
            crate::ui_edit::junction_section(ui, ed, k, id);
            crate::ui_cjunction::object_section(ui, ed, k, id, actions);
            crate::ui_edit::array_section(ui, ed, lib);
            crate::ui_edit::link_section(ui, ed, lib, k, id, obj_info.as_ref(), parent_lights.as_ref());
            if has_paths {
                crate::ui_edit::rules_section(ui, ed, sel);
            }
            if attach_points > 0 {
                crate::ui_edit::attach_section(ui, ed, lib, k, id, attach_points);
            }
            if let Some(f) = replace_obj {
                ed.replace_selected_objects(&f);
                return;
            }
            if lean {
                ed.lean_objects(true);
                return;
            }
            if lean_surface {
                actions.push(Action::LeanToSurface);
                return;
            }
            if align_road && ed.align_to_roads() == 0 {
                ed.toast(tr("No road within 60 m", "В пределах 60 м нет дороги"));
            }
            if let Some((x, y)) = new_pos {
                let o = crate::doc::tile_origin(k);
                ed.put_object(k, id, glam::DVec2::new(o.x + x, o.y + y));
            }
            match new_scale {
                // (while the number is dragged the object is drawn at its new size; its files are
                // made once it is let go)
                Some((false, f)) => ed.scale_preview = vec![(Sel::Object(k, id), f)],
                Some((true, f)) => {
                    ed.scale_preview.clear();
                    ed.history.begin(tr("Scale", "Масштаб"));
                    ed.scale_requests.push((Sel::Object(k, id), f));
                }
                None => {}
            }
            if new_rot.is_some() || new_lift.is_some() || changed_labels.is_some() || new_name.is_some() {
                ed.begin_panel_step(tr("Edit object", "Изменение объекта"));
                let Some(doc) = ed.doc.as_mut() else { return };
                ed.history.touch_tile(doc, k);
                ed.history.touch_global(doc);
                // (a stop renamed: its name before, and where it stands)
                let mut renamed: Option<(String, String, glam::DVec2)> = None;
                if let Some(o) = crate::selection::any_object_mut(doc, k, id) {
                    if let Some(r) = new_rot {
                        o.rot = r;
                    }
                    if let Some(z) = new_lift {
                        o.pos[2] = z;
                    }
                    if let Some(l) = changed_labels {
                        if o.flag == 7 && o.extra.len() >= 4 {
                            if let (Some(a), Some(b)) = (o.extra.first(), l.first()) {
                                renamed = Some((a.clone(), b.clone(), crate::doc::tile_origin(k) + glam::DVec2::new(o.pos[0], o.pos[1])));
                            }
                        }
                        if o.flag < l.len() as i32 {
                            o.flag = l.len() as i32;
                        }
                        o.extra = l;
                    }
                }
                // its twin across the road (a stop of the same name within 40 m) follows
                if let Some((was, now, at)) = renamed.filter(|r| r.0 != r.1 && !skip_twins) {
                    let was = &was;
                    let twins: Vec<(crate::doc::TileKey, i64)> = doc
                        .tiles
                        .iter()
                        .flat_map(|(tk, t)| t.tile.objects.iter().filter(move |o| o.id != id && o.flag == 7 && o.extra.first() == Some(was) && (crate::doc::tile_origin(*tk) + glam::DVec2::new(o.pos[0], o.pos[1]) - at).length() < 40.0).map(move |o| (*tk, o.id)))
                        .collect();
                    for (tk, tid) in twins {
                        ed.history.touch_tile(doc, tk);
                        if let Some(t) = doc.tiles.get_mut(&tk) {
                            if let Some(o) = t.tile.objects.iter_mut().find(|o| o.id == tid) {
                                o.extra[0] = now.clone();
                            }
                            t.touch_content();
                        }
                    }
                }
                if let Some(n) = new_name {
                    if let Some(e) = doc.global.entry_points.iter_mut().find(|e| e.object_id == id) {
                        e.name = n;
                    }
                }
                if let Some(t) = doc.tiles.get_mut(&k) {
                    t.touch_content();
                }
                crate::editor::sync_entry_points(doc);
            } else {
                ed.end_panel_step_if_idle(ui.ctx());
            }
            // as a mesh: openMapper's own object's parts, modifiers, materials and lamps, or
            // what can be done to any other
            egui::Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
                if ed.shape.as_ref().is_some_and(|s| s.inst == Sel::Object(k, id)) {
                    crate::ui_shape::object_panel(ui, ed, &mut st.mesh_pics, actions);
                } else if ed.mesh.as_ref().map(|m| m.inst == Sel::Object(k, id)).unwrap_or(false) {
                    crate::ui_mesh::object_panel(ui, ed, &mut st.bake, actions);
                } else {
                    let parts = st.obj_info.as_ref().map(|i| i.pieces.len()).unwrap_or(0);
                    crate::ui_mesh::plain_object_panel(ui, parts, actions);
                }
            });
        }
        Sel::Attached(k, id) => {
            if has_paths {
                crate::ui_edit::rules_section(ui, ed, sel);
            }
            crate::ui_edit::link_section(ui, ed, lib, k, id, obj_info.as_ref(), parent_lights.as_ref());
            if attach_points > 0 {
                crate::ui_edit::attach_section(ui, ed, lib, k, id, attach_points);
            }
            if let Some(f) = replace_obj {
                ed.replace_selected_objects(&f);
                return;
            }
            if lean_surface {
                actions.push(Action::LeanToSurface);
                return;
            }
            if new_att.is_some() || new_rot.is_some() || changed_labels.is_some() || new_row.is_some() {
                // (the panel's rotation is the world's: the record keeps its heading against
                // its road)
                let turn = new_rot.and_then(|r| ed.doc.as_ref().and_then(|d| d.attachment(k, id).map(|a| (r, r[0] - crate::selection::attachment_world_rot(d, k, a)))));
                ed.edit_attachment(k, id, |a| {
                    if let Some((along, beside, height)) = new_att {
                        if let Some(v) = along {
                            a.offset[2] = v;
                        }
                        if let Some(v) = beside {
                            a.offset[0] = v;
                        }
                        if let Some(v) = height {
                            a.offset[1] = v;
                        }
                    }
                    if let Some((r, d0)) = turn {
                        a.rot[0] = crate::roads::norm_deg(a.rot[0] + d0);
                        a.rot[1] = r[1];
                        a.rot[2] = r[2];
                    }
                    if let Some(l) = &changed_labels {
                        a.strings = l.clone();
                    }
                    if let Some((every, range, tilt)) = new_row {
                        if let Some(i) = every {
                            if i <= 1e-6 {
                                a.interval = 0.0;
                                a.range = 0.0;
                            } else if a.interval <= 1e-6 {
                                // (one object made a row: it keeps its place and repeats)
                                a.interval = i;
                                a.range = 0.0;
                            } else {
                                crate::rows::set_interval(a, i);
                            }
                        }
                        if let Some(r) = range {
                            a.range = r;
                        }
                        if let Some(t) = tilt {
                            a.tilt = t;
                        }
                    }
                });
            } else {
                ed.end_panel_step_if_idle(ui.ctx());
            }
            if detach_road {
                if let Err(e) = ed.detach_attachment(k, id) {
                    if !e.is_empty() {
                        ed.toast(e);
                    }
                }
                return;
            }
        }
        Sel::Spline(k, id) => {
            if whole_road {
                ed.select_chain(k, id);
                return;
            }
            if let Some(forward) = step {
                ed.select_linked(forward, false);
                return;
            }
            if knife {
                ed.toggle_cutting();
                return;
            }
            if join_next {
                ed.join_with_next(k, id);
                return;
            }
            if reverse {
                ed.reverse_selected();
                return;
            }
            if lay {
                ed.lay_selected_on_ground();
                return;
            }
            crate::ui_edit::apply_ends(ed, ui.ctx(), k, id, ends);
            crate::ui_edit::parallel_section(ui, ed, lib);
            crate::ui_edit::end_junction_section(ui, ed, lib, actions);
            if let Some((a, b, mode)) = spline_extra {
                ed.set_spline_extra(k, id, a, b, mode);
            }
            crate::ui_edit::rules_section(ui, ed, sel);
            let presets = st.rule_presets.clone();
            crate::ui_path_rules::section(ui, ed, lib, &presets, actions);
            crate::ui_edit::rows_section(ui, ed, lib);
            crate::ui_edit::paint_along_section(ui, ed, lib);
            crate::ui_profile::profile_section(ui, ed, actions);
            let Some(doc) = ed.doc.as_mut() else { return };
            if let Some((file, mirror)) = spline_change {
                ed.history.begin(tr("Edit road", "Изменение дороги"));
                ed.history.touch_tile(doc, k);
                if let Some(s) = doc.tiles.get_mut(&k).and_then(|t| t.tile.splines.iter_mut().find(|s| s.id == id)) {
                    if let Some(f) = file {
                        s.file = f;
                    }
                    if let Some(m) = mirror {
                        s.mirror = m;
                    }
                }
                if let Some(t) = doc.tiles.get_mut(&k) {
                    t.touch_content();
                }
                ed.history.commit();
            }
            Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| crate::ui_mesh::spline_panel(ui, actions));
        }
    }
}

/// With nothing selected the right panel shows the map's own settings.
/// Area (km²), roads and tracks (km), objects and bus stops of a map.
pub(super) fn map_stats(doc: &crate::doc::Document, lib: &Library) -> [f64; 5] {
    use crate::library::Category;
    let mut v = [doc.tiles.len() as f64 * crate::doc::tile_size().powi(2) / 1e6, 0.0, 0.0, 0.0, 0.0];
    for t in doc.tiles.values() {
        for s in t.tile.splines.iter().filter(|s| !s.deleted) {
            match lib.find(&s.file).map(|a| a.category) {
                Some(Category::Roads) => v[1] += s.length / 1000.0,
                Some(Category::Tracks) => v[2] += s.length / 1000.0,
                _ => {}
            }
        }
        v[3] += (t.tile.objects.len() + t.tile.attach_objects.len()) as f64;
        v[4] += t.tile.objects.iter().filter(|o| lib.find(&o.file).map(|a| a.is_bus_stop).unwrap_or(false)).count() as f64;
    }
    v
}

pub(super) fn map_properties(ui: &mut egui::Ui, st: &mut UiState, ed: &mut Editor, lib: &Library, actions: &mut Vec<Action>) {
    section(ui, Icon::Map, tr("Map", "Карта"));
    let Some(doc) = ed.doc.as_mut() else { return };
    let before = (doc.global.friendly_name.clone(), doc.global.description.clone(), doc.global.left_hand_traffic);
    Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
        egui::Grid::new("map").num_columns(2).spacing(Vec2::new(8.0, 6.0)).show(ui, |ui| {
            prop_row(ui, tr("Name", "Название"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut doc.global.friendly_name).desired_width(f32::INFINITY));
            });
            prop_row(ui, tr("Folder", "Папка"), |ui| {
                ui.label(doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
            });
            prop_row(ui, tr("Traffic", "Движение"), |ui| {
                check(ui, &mut doc.global.left_hand_traffic, tr("left-hand", "левостороннее"));
            });
            prop_row(ui, tr("Start points", "Точки старта"), |ui| {
                ui.label(doc.global.entry_points.len().to_string());
            });
            // what the map holds (worked out again only when a tile changed)
            // (and while the catalogue is read, which tells more roads what kind they are, every
            // two seconds: on a city it grows for minutes, and the stats worked out again with
            // each file it read took a fifth of every frame)
            let key = doc.tiles.values().fold(0u64, |h, t| h.rotate_left(5) ^ t.content_rev);
            let (files, now) = (lib.assets.len(), ui.input(|i| i.time));
            let id = egui::Id::new("map stats");
            let stats: Option<(u64, usize, f64, [f64; 5])> = ui.data(|d| d.get_temp(id));
            let v = match stats {
                Some((k, n, at, v)) if k == key && (n == files || now - at < 2.0) => v,
                _ => {
                    let t_stats = std::time::Instant::now();
                    let v = map_stats(doc, lib);
                    crate::render::profile::log_time("map stats", t_stats);
                    ui.data_mut(|d| d.insert_temp(id, (key, files, now, v)));
                    v
                }
            };
            prop_row(ui, tr("Area", "Площадь"), |ui| {
                ui.label(format!("{:.2} km² · {} {}", v[0], doc.tiles.len(), tr("tiles", "тайлов")));
            });
            prop_row(ui, tr("Roads", "Дороги"), |ui| {
                ui.label(format!("{:.1} km", v[1]));
            });
            if v[2] > 0.0 {
                prop_row(ui, tr("Tracks", "Пути"), |ui| {
                    ui.label(format!("{:.1} km", v[2]));
                });
            }
            prop_row(ui, tr("Objects", "Объекты"), |ui| {
                ui.label(format!("{} · {} {}", v[3] as u64, v[4] as u64, tr("stops", "остановок")));
            });
        });
        ui.add_space(4.0);
        crate::descriptions::editor(ui, doc, &mut ed.history);
        if doc.global.entry_points.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(tr("No start point yet: place one (Game logic > Start points) so the bus has somewhere to appear in openOMSI.", "Нет точки старта: поставьте её (Служебное > Точки старта), чтобы автобусу было где появиться в openOMSI.")).small().color(pal().warn));
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Picture", "Картинка")).color(pal().text_dim));
        let looked = st.map_picture_looked.map(|t| t.elapsed().as_secs_f32() < 1.0).unwrap_or(false);
        if !looked || st.map_picture.is_none() {
            st.map_picture_looked = Some(std::time::Instant::now());
            let path = doc.dir.join("picture.jpg");
            let path = if path.is_file() { path } else { doc.source.as_ref().map(|s| s.join("picture.jpg")).unwrap_or(path) };
            let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if st.map_picture.as_ref().map(|(p, t, _)| *p != path || *t != time).unwrap_or(true) {
                let tex = image::open(&path).ok().map(|img| {
                    let img = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                    ui.ctx().load_texture("map picture", ci, egui::TextureOptions::LINEAR)
                });
                st.map_picture = Some((path, time, tex));
            }
        }
        match st.map_picture.as_ref().and_then(|(_, _, t)| t.as_ref()) {
            Some(t) => {
                let w = ui.available_width();
                ui.add(egui::Image::new((t.id(), Vec2::new(w, w * 280.0 / 370.0))));
            }
            None => {
                ui.label(RichText::new(tr("None yet: openOMSI shows it where maps are chosen.", "Пока нет: openOMSI показывает её при выборе карты.")).small().color(pal().text_dim));
            }
        }
        let r = ui.button(icons::labelled(Icon::Import, tr("Import your thumbnail", "Импортировать свою картинку")));
        help(st, &r, tr("Choose a picture: it is cut to 370 × 280 and becomes the map's picture (picture.jpg).", "Выберите картинку: она будет обрезана до 370 × 280 и станет картинкой карты (picture.jpg)."));
        if r.clicked() {
            actions.push(Action::ImportMapPicture);
        }
        let r = ui.button(icons::labelled(Icon::Bookmark, tr("Open the map with this view", "Открывать карту с этого вида")));
        help(st, &r, tr("The camera as it is now is where the map opens (here and in OMSI 2's editor).", "Карта будет открываться с камерой, как сейчас (здесь и в редакторе OMSI 2)."));
        if r.clicked() {
            actions.push(Action::SetMapCamera);
        }
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{}:\n{}", tr("Saved to", "Сохраняется в"), doc.dir.display())).small().color(pal().text_dim));
    });
    let after = (doc.global.friendly_name.clone(), doc.global.description.clone(), doc.global.left_hand_traffic);
    if before != after {
        doc.global_dirty = true;
        // (a step of its own: undoing an earlier edit of the global settings would else take
        // this back too)
        let mut g = doc.global.clone();
        (g.friendly_name, g.description, g.left_hand_traffic) = before;
        ed.history.push_snapshot(tr("Edit map", "Правка карты"), crate::history::Snapshot { global: Some((g, doc.order.clone())), ..Default::default() });
    }
}
