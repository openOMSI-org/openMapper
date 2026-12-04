//! The paths page's side panel: the picked paths' numbers, their ends' turning and the view's
//! bar.

use super::*;

impl CrossingPaths {
    /// The paths page's left side: the list, and the numbers of the one picked.
    pub(super) fn paths_side(&mut self, ui: &mut egui::Ui, ed: &mut Editor, sheet: &mut Sheet) {
        let Some(Sel::Object(..)) = self.target else { return };
        let mut changed = false;
        // (shown on the map, the panel is a narrow strip: the picked path's numbers come
        // first, since they are what is edited there, and the list follows)
        let numbers_first = self.view_3d && self.tab == Tab::Paths;
        // ---- the paths
        ui.horizontal(|ui| {
            let total = sheet.crossing.paths.len();
            ui.label(RichText::new(format!("{} ({total})", tr("Paths", "Пути"))).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small(ui, Icon::Add, tr("Add a path carried on from the picked one (N)", "Добавить путь, продолжающий выбранный (N)")).clicked() {
                    self.with_sheet(sheet, |me| me.push_undo());
                    // (from the picked path's end, in the way it runs there - not a copy
                    // put beside it: that is what the Duplicate button is for)
                    if let Some(at) = continue_path(&mut sheet.crossing, self.selected) {
                        self.pick_only(at);
                    }
                    self.reveal = true;
                    changed = true;
                }
                if icons::small(ui, Icon::Duplicate, tr("Duplicate", "Дублировать")).clicked() {
                    if let Some(q) = self.selected.and_then(|i| sheet.crossing.paths.get(i)).cloned() {
                        sheet.crossing.paths.push(q);
                        self.pick_only(sheet.crossing.paths.len() - 1);
                        changed = true;
                    }
                }
                let all_picked = total > 0 && self.selection().len() >= total;
                if ui.add_enabled(total > 0, egui::Button::selectable(all_picked, icons::labelled(Icon::SelectAll, tr("Select all", "Выделить всё"))).small()).on_hover_text(format!("{} (Ctrl+A)", tr("Select all", "Выделить всё"))).clicked() {
                    if all_picked && total > 1 {
                        if let Some(cur) = self.selected.filter(|&i| i < total) {
                            self.pick_only(cur);
                        }
                    } else {
                        self.select_all_paths(total);
                    }
                }
            });
        });
        // (a new path started at the end of a nearby path - another object's, a road's own
        // lane or another path of this crossing - which is then clicked in the drawing or on
        // the map; or the picked path carried on to one of them)
        let from_nearby = self.from_nearby;
        let complete_to = self.complete_to;
        let start_hint = tr("Start a new path at the end of a path nearby. Click one of the green circles", "Начать новый путь у конца соседнего пути. Щёлкните зелёный кружок");
        let complete_hint = tr("Carry the picked path on to a nearby path's end: the picked path keeps its end, way and rise, and one piece or two join them. Click one of the green circles", "Продолжить выбранный путь до конца соседнего: у выбранного остаются конец, направление и уклон, а соединяют их один или два отрезка. Щёлкните зелёный кружок");
        if ui.selectable_label(from_nearby, RichText::new(tr("Start from a nearby path", "Начать от соседнего пути")).small().color(if from_nearby { theme::readable(SNAPPED) } else { pal().text_dim })).on_hover_text(start_hint).clicked() {
            let on = !self.from_nearby;
            self.set_from_nearby(on);
        }
        if ui.selectable_label(complete_to, RichText::new(tr("Complete to a nearby path", "Довести до соседнего пути")).small().color(if complete_to { theme::readable(SNAPPED) } else { pal().text_dim })).on_hover_text(complete_hint).clicked() {
            let on = !self.complete_to;
            self.set_complete_to(on);
        }
        // (openOMSI joins a crossing's lanes to the roads' by geometry alone - it reads the
        // `[splinehelper]` points and does nothing with them - so the ends have to meet by
        // those numbers for its traffic to drive through)
        if ui.button(icons::labelled(Icon::Link, tr("Connect the roads", "Соединить с дорогами"))).on_hover_text(tr("Line the crossing's ends up with the road lanes' own ends. openOMSI joins lanes by their geometry, not by the spline helpers", "Совместить концы перекрёстка с концами полос дорог. openOMSI соединяет полосы по геометрии, а не по точкам привязки")).clicked() {
            self.link_now = true;
        }
        ui.horizontal(|ui| {
            let has_sel = !self.selection().is_empty();
            if ui.add_enabled(has_sel, egui::Button::new(icons::labelled(Icon::Snap, tr("Snap to nearby path", "Притянуть к соседнему пути")))).on_hover_text(tr("Snap the ends of the selected paths to the nearest nearby path end within this distance", "Притянуть концы выбранных путей к ближайшему концу соседнего пути в пределах этого расстояния")).clicked() {
                self.snap_now = true;
            }
            ui.add(egui::DragValue::new(&mut self.snap_reach_m).speed(0.1).range(0.1..=50.0).max_decimals(1).suffix(" m")).on_hover_text(tr("Maximum snap distance", "Наибольшее расстояние притягивания"));
        });
        if !self.link_report.is_empty() {
            let ok = self.link_report.iter().filter(|n| n.ok).count();
            let total = self.link_report.len();
            egui::CollapsingHeader::new(RichText::new(format!("{} ({ok}/{total})", tr("Link check", "Проверка соединений"))).small()).id_salt("crossing link check").default_open(ok < total).show(ui, |ui| {
                for n in &self.link_report {
                    let color = if n.ok { pal().ok } else { pal().error };
                    ui.horizontal(|ui| {
                        ui.label(if n.ok { Icon::Check } else { Icon::Close }.text(14.0).color(color));
                        ui.label(RichText::new(format!("{} {}", n.who, n.why)).small().color(color));
                    });
                }
            });
        }
        let mut remove = None;
        let mut move_to = None;
        if numbers_first {
            changed |= self.path_numbers(ui, sheet);
        }
        if self.from_nearby {
            ui.label(RichText::new(tr("Click a green circle: a new path starts at that nearby path's end, in its way", "Щёлкните зелёный кружок: новый путь начнётся у конца того соседнего пути, в его направлении")).small().color(SNAPPED));
        } else if self.complete_to {
            ui.label(RichText::new(tr("Click a green circle: one piece or two are added from the picked path's end to that one, the picked path left as it is", "Щёлкните зелёный кружок: от конца выбранного пути добавятся один или два отрезка до него, выбранный остаётся как есть")).small().color(SNAPPED));
        }
        // (the way round a join is made: automatic takes the widest arcs it finds, which can
        // be the long way round a corner; left and right say which way to go instead)
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("The way a join turns", "Куда поворачивает соединение")).small().color(pal().text_dim));
            for (v, text) in [(Side::Auto, tr("Automatic", "Автоматически")), (Side::Left, tr("Left", "Налево")), (Side::Right, tr("Right", "Направо"))] {
                if ui.selectable_label(self.side == v, RichText::new(text).small()).clicked() {
                    self.set_side(v);
                }
            }
        });
        ui.separator();
        #[cfg(test)]
        {
            self.last_list_y = Some(ui.cursor().top());
        }
        egui::ScrollArea::vertical().id_salt("crossing paths").max_height(if numbers_first { 110.0 } else { 150.0 }).auto_shrink([false, true]).show(ui, |ui| {
            for i in 0..sheet.crossing.paths.len() {
                let p = &sheet.crossing.paths[i];
                let mut text = format!("#{i}  {}  {:.1} m", kind_name(p.kind()), p.length());
                if p.turn() != TURN_NONE {
                    text.push_str(&format!("  {}", turn_name(p.turn())));
                }
                if let Some(l) = p.light {
                    text.push_str(&format!("  L{l}"));
                }
                if !p.blocks.is_empty() {
                    // (the icon font stands behind the text fonts)
                    text.push_str(&format!("  {}{}", Icon::Block.ch(), p.blocks.len()));
                }
                let on = self.selected == Some(i);
                let also = self.multi.contains(&i);
                let row = ui.horizontal(|ui| {
                    // (Ctrl adds a path to the pick, Shift takes the run from the last one:
                    // a junction's paths are set alike in groups - kind, width, the way they
                    // turn, the light they wait at)
                    let label = ui.selectable_label(on || also, RichText::new(text).color(theme::readable(kind_color(p.kind()))));
                    if label.clicked() {
                        let (add, run) = ui.input(|k| (k.modifiers.command || k.modifiers.ctrl, k.modifiers.shift));
                        self.pick_path(i, add || run, run);
                    }
                    if i > 0 && icons::small(ui, Icon::Up, tr("Move up", "Выше")).clicked() {
                        move_to = Some((i, i - 1));
                    }
                    if i + 1 < sheet.crossing.paths.len() && icons::small(ui, Icon::Down, tr("Move down", "Ниже")).clicked() {
                        move_to = Some((i, i + 1));
                    }
                    if icons::small(ui, Icon::Delete, tr("Remove this path", "Удалить этот путь")).clicked() {
                        remove = Some(i);
                    }
                });
                // (picked on the map: the list is brought to it, once)
                if on && self.reveal {
                    row.response.scroll_to_me(Some(egui::Align::Center));
                    self.reveal = false;
                }
            }
        });
        if let Some((from, to)) = move_to {
            sheet.crossing.move_path(from, to);
            self.pick_only(to);
            changed = true;
        }
        if let Some(i) = remove {
            // (the bin of a row that is part of a set takes the whole set, as it reads)
            if !self.is_picked(i) {
                self.pick_only(i);
            }
            changed |= self.with_sheet(sheet, |me| me.delete_picked());
        }

        // ---- the numbers of the picked path
        // (in the 3D panel they were drawn above, before the list: what is edited there is
        // the picked path's numbers, and they must not be below the fold)
        if !numbers_first {
            changed |= self.path_numbers(ui, sheet);
        }

        // ---- the spline helpers
        ui.separator();
        let mut helper_gone = None;
        egui::CollapsingHeader::new(icons::heading(Icon::Line, &format!("{} ({})", tr("Spline helpers", "Точки привязки сплайнов"), sheet.crossing.helpers.len()))).id_salt("crossing helpers").default_open(false).show(ui, |ui| {
            ui.label(RichText::new(tr("Where a road of the map snaps onto the crossing. x, height, forward in the object's frame", "Где дорога карты пристыковывается к перекрёстку. x, высота, вперёд в системе объекта")).small().color(pal().text_dim));
            for (n, h) in sheet.crossing.helpers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{n}")).small().color(pal().text_dim));
                    changed |= ui.add(egui::TextEdit::singleline(&mut h.spline).desired_width(120.0)).on_hover_text(tr("The road type it takes (a `.sli`)", "Тип дороги, который он принимает (`.sli`)")).changed();
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        helper_gone = Some(n);
                    }
                });
                ui.horizontal(|ui| {
                    changed |= ui.add(egui::DragValue::new(&mut h.x).speed(0.05).prefix("x ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.fwd).speed(0.05).prefix("f ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.up).speed(0.05).prefix("h ")).changed();
                });
                ui.horizontal(|ui| {
                    changed |= ui.add(egui::DragValue::new(&mut h.heading).speed(0.5).suffix("°")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.length).speed(0.05).prefix("len ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut h.radius).speed(0.1).prefix("r ")).changed();
                });
            }
            if let Some(n) = helper_gone {
                sheet.crossing.helpers.remove(n);
                changed = true;
            }
            ui.horizontal(|ui| {
                if ui.button(icons::labelled(Icon::Add, tr("A helper", "Точка"))).clicked() {
                    let spline = ed.road_type.clone().unwrap_or_default();
                    sheet.crossing.helpers.push(Helper { spline, x: 0.0, up: 0.0, fwd: 0.0, heading: 0.0, length: 0.1, radius: 0.0 });
                    changed = true;
                }
                if ui.button(icons::labelled(Icon::Add, tr("At the picked end", "У выбранного конца"))).on_hover_text(tr("A helper where the picked path ends, facing out of the crossing", "Точка там, где кончается выбранный путь, наружу от перекрёстка")).clicked() {
                    if let Some(p) = self.selected.and_then(|i| sheet.crossing.paths.get(i)) {
                        let at = p.end();
                        let c = p.curve();
                        let heading = c.heading_at(c.length) as f32;
                        let spline = ed.road_type.clone().unwrap_or_default();
                        sheet.crossing.helpers.push(Helper { spline, x: at.x as f32, up: at.z as f32, fwd: at.y as f32, heading, length: 0.1, radius: 0.0 });
                        changed = true;
                    }
                }
            });
        });

        if changed {
            // (nothing to do: the view and the map both draw the sheet as it is each frame;
            // the file is only written on Save)
            let _ = changed;
        }
    }

    /// Turn one end of path `index` to `heading`. The other end's angle and both points stay.
    /// A turn one arc cannot make is several pieces, rebuilt from the path as the drag began.
    pub(super) fn apply_rotation(&mut self, crossing: &mut Crossing, index: usize, at_end: bool, heading: f64) {
        if index >= crossing.paths.len() {
            return;
        }
        // (a gesture whose pieces were changed since by something else - Connect the roads, a
        // typed rotation's field let go without a drag ending - starts again from the path as
        // it is: rebuilt from its old original, that change was silently undone)
        let fresh = self.rot_drag.as_ref().map(|g| g.index != index || g.at_end != at_end || crossing.paths.get(index..=index + g.spawned) != Some(&g.made[..])).unwrap_or(true);
        if fresh {
            self.rot_drag = Some(RotGesture { index, at_end, original: crossing.paths[index].clone(), spawned: 0, made: Vec::new() });
        }
        let Some(g) = self.rot_drag.as_ref() else { return };
        let (index, spawned, original) = (g.index, g.spawned, g.original.clone());
        if index >= crossing.paths.len() {
            return;
        }
        drop_inserted(&mut crossing.paths, index + 1, spawned);
        crossing.paths[index] = original;
        let base = &crossing.paths[index];
        let h0 = if at_end { base.heading() } else { heading };
        let h1 = if at_end {
            heading
        } else {
            let c = base.curve();
            c.heading_at(c.length.max(0.0))
        };
        let pieces = retarget(base, h0, h1);
        if pieces.is_empty() {
            if let Some(g) = self.rot_drag.as_mut() {
                g.spawned = 0;
                g.made = vec![crossing.paths[index].clone()];
            }
            return;
        }
        let extra = pieces.len() - 1;
        crossing.paths[index] = pieces[0].clone();
        insert_after(&mut crossing.paths, index, pieces.into_iter().skip(1).collect());
        if let Some(g) = self.rot_drag.as_mut() {
            g.spawned = extra;
            g.made = crossing.paths[index..=index + extra].to_vec();
        }
    }

    /// The numbers several paths share, set for all of them at once: the kind (street, footway,
    /// rail), the width, the way traffic goes, the turn signal, the light they wait at, and
    /// whether a vehicle on them keeps the junction clear. What is not shared - where a path
    /// starts and ends, its radius, its own rotate - is edited one path at a time.
    ///
    /// A value they do not agree on shows as `Several`, and setting one applies it to all.
    fn shared_numbers(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet, sel: Vec<usize>) -> bool {
        let mut changed = false;
        ui.separator();
        ui.label(RichText::new(format!("{} ({})", tr("Paths picked", "Выбрано путей"), sel.len())).strong());
        ui.label(RichText::new(tr("Set what they share. A path's own numbers are edited one at a time", "Задайте общее. Собственные числа пути правятся по одному")).small().color(pal().text_dim));
        let set = |paths: &mut Vec<Path>, done: &mut bool, f: &dyn Fn(&mut Path)| {
            for q in &sel {
                if let Some(p) = paths.get_mut(*q) {
                    f(p);
                    *done = true;
                }
            }
        };
        // (the values they hold, so a mixed one can say so instead of showing the first)
        let kinds: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.kind())).collect();
        let widths: std::collections::BTreeSet<u32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.v[9].to_bits())).collect();
        let ways: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.direction())).collect();
        let turns: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.turn())).collect();
        let lights: std::collections::BTreeSet<i32> = sel.iter().filter_map(|q| sheet.crossing.paths.get(*q).map(|p| p.light.unwrap_or(-1))).collect();
        let clear = sel.iter().all(|q| sheet.crossing.paths.get(*q).is_some_and(|p| p.crossing_problem));
        let several = tr("Several", "Несколько");
        egui::Grid::new("crossing shared numbers").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
            ui.label(RichText::new(tr("Kind", "Тип")).small().color(pal().text_dim));
            let k = kinds.iter().next().copied().unwrap_or(0);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared kind").selected_text(if kinds.len() > 1 { several.to_string() } else { kind_name(k).to_string() }).width(150.0).show_ui(ui, |ui| {
                for v in [0, 1, 2] {
                    if ui.selectable_label(kinds.len() == 1 && k == v, kind_name(v)).clicked() {
                        clicked = Some(v);
                    }
                }
            });
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[8] = v as f32);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Width", "Ширина")).small().color(pal().text_dim));
            let mut w = sel.first().and_then(|q| sheet.crossing.paths.get(*q)).map(|p| p.v[9]).unwrap_or(0.0);
            let mixed = widths.len() > 1;
            let r = ui.add(egui::DragValue::new(&mut w).speed(0.05).range(0.0..=30.0).suffix(" m").prefix(if mixed { "~ " } else { "" }));
            if r.changed() {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[9] = w);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Direction", "Направление движения")).small().color(pal().text_dim));
            let mut d = ways.iter().next().copied().unwrap_or(0);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared direction").selected_text(if ways.len() > 1 { several.to_string() } else { direction_name(d).to_string() }).width(150.0).show_ui(ui, |ui| {
                for v in [0, 1, 2] {
                    if ui.selectable_label(ways.len() == 1 && d == v, direction_name(v)).clicked() {
                        clicked = Some(v);
                    }
                }
            });
            let _ = &mut d;
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[10] = v as f32);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Turn signal", "Поворот")).small().color(pal().text_dim));
            let mut t = turns.iter().next().copied().unwrap_or(TURN_NONE);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared turn").selected_text(if turns.len() > 1 { several.to_string() } else { turn_name(t).to_string() }).width(150.0).show_ui(ui, |ui| {
                for v in [TURN_NONE, TURN_LEFT, TURN_RIGHT] {
                    if ui.selectable_label(turns.len() == 1 && t == v, turn_name(v)).clicked() {
                        clicked = Some(v);
                    }
                }
            });
            let _ = &mut t;
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.v[11] = v as f32);
            }
            ui.end_row();
            ui.label(RichText::new(tr("Light", "Светофор")).small().color(pal().text_dim));
            let names: Vec<(i32, String)> = std::iter::once((-1, tr("None", "Нет").to_string())).chain(sheet.crossing.lights.iter().enumerate().map(|(q, l)| (q as i32, format!("#{q} {}", if l.name.trim().is_empty() { "-" } else { l.name.trim() })))).collect();
            let cur = lights.iter().next().copied().unwrap_or(-1);
            let mut clicked = None;
            egui::ComboBox::from_id_salt("crossing shared light").selected_text(if lights.len() > 1 { several.to_string() } else { names.iter().find(|(v, _)| *v == cur).map(|(_, s)| s.clone()).unwrap_or_else(|| several.to_string()) }).width(150.0).show_ui(ui, |ui| {
                for (v, s) in &names {
                    if ui.selectable_label(lights.len() == 1 && cur == *v, s).clicked() {
                        clicked = Some(*v);
                    }
                }
            });
            if let Some(v) = clicked {
                set(&mut sheet.crossing.paths, &mut changed, &|p| p.light = (v >= 0).then_some(v));
            }
            ui.end_row();
        });
        let mut clear_now = clear;
        if ui.checkbox(&mut clear_now, tr("Keeps the junction clear", "Держит перекрёсток свободным")).on_hover_text(tr("A vehicle waiting on this path holds the crossing empty for the others (`[crossingproblem]`)", "Машина на этом пути держит перекрёсток свободным для других (`[crossingproblem]`)")).changed() {
            set(&mut sheet.crossing.paths, &mut changed, &|p| p.crossing_problem = clear_now);
        }
        changed
    }

    /// The picked path's numbers: where it starts, how it runs (heading, radius, length), its
    /// slopes and width, the way traffic goes, its turn signal and light, what it blocks.
    /// True when one of them was changed.
    fn path_numbers(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) -> bool {
        let Some(i) = self.selected.filter(|i| *i < sheet.crossing.paths.len()) else { return false };
        // (several paths picked: what they all share is set for all of them at once, which is
        // what a junction is built with - a row of footway, a row of street)
        let sel = self.selection();
        if sel.len() > 1 {
            return self.shared_numbers(ui, sheet, sel);
        }
        if self.rot_drag.as_ref().is_some_and(|g| g.index != i) {
            self.rot_drag = None;
        }
        let mut changed = false;
        let mut rot_edit = false;
        ui.separator();
        #[cfg(test)]
        {
            self.last_numbers_y = Some(ui.cursor().top());
        }
        // (each end's own way out and way in: `Rotate` beside its point, since it is part of
        // where and how that point is. The drag is applied after the grid - a number edited
        // above is then already on the path - and a turn one arc cannot make is split into
        // pieces)
        let spawned = self.rot_drag.as_ref().filter(|g| g.index == i).map(|g| g.spawned).unwrap_or(0);
        let last = (i + spawned).min(sheet.crossing.paths.len() - 1);
        let mut h0 = crate::roads::norm_deg(sheet.crossing.paths[i].heading());
        let end_c = sheet.crossing.paths[last].curve();
        let mut h1 = crate::roads::norm_deg(end_c.heading_at(end_c.length.max(0.0)));
        let leave = tr("How this path leaves, degrees. The point stays; a turn one arc cannot make is split into pieces", "Как путь уходит, градусы. Точка остаётся; поворот, который одной дуге не сделать, делится на части");
        let arrive = tr("How this path arrives, degrees. The point stays; a turn one arc cannot make is split into pieces", "Как путь приходит, градусы. Точка остаётся; поворот, который одной дуге не сделать, делится на части");
        let mut rot_req: Option<(bool, f64)> = None;
        let mut rot_stopped = false;
        let sink = self.sink.get(i).copied().unwrap_or(0.0);
        {
            let crossing = &mut sheet.crossing;
            let p = &mut crossing.paths[i];
            egui::Grid::new("crossing numbers").num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                ui.label(RichText::new(tr("Start point", "Начало")).small().color(pal().text_dim));
                ui.horizontal(|ui| {
                    // (four numbers and a rotation in one row: narrow fields, so the row fits
                    // the panel instead of widening the window every frame)
                    ui.spacing_mut().interact_size.x = 50.0;
                    changed |= ui.add(egui::DragValue::new(&mut p.v[0]).speed(0.05).prefix("x ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut p.v[1]).speed(0.05).prefix("y ")).changed();
                    changed |= ui.add(egui::DragValue::new(&mut p.v[2]).speed(0.05).prefix("z ")).changed();
                    let r0 = ui.add(egui::DragValue::new(&mut h0).speed(0.4).max_decimals(1).suffix("°").prefix("r ")).on_hover_text(leave);
                    if r0.changed() {
                        rot_req = Some((false, h0));
                    }
                    rot_stopped |= r0.drag_stopped();
                });
                ui.end_row();
                // (the end, as the file gives it: x and y move the end itself, z is the slopes'
                // doing - typing one sets both slopes to the rise it asks for)
                ui.label(RichText::new(tr("End point", "Конец")).small().color(pal().text_dim));
                let mut end = p.end();
                let (mut ex, mut ey, mut ez) = (end.x, end.y, end.z);
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.x = 50.0;
                    let cx = ui.add(egui::DragValue::new(&mut ex).speed(0.05).prefix("x ")).changed();
                    let cy = ui.add(egui::DragValue::new(&mut ey).speed(0.05).prefix("y ")).changed();
                    let cz = ui.add(egui::DragValue::new(&mut ez).speed(0.05).prefix("z ")).changed();
                    let r1 = ui.add(egui::DragValue::new(&mut h1).speed(0.4).max_decimals(1).suffix("°").prefix("r ")).on_hover_text(arrive);
                    if r1.changed() {
                        rot_req = Some((true, h1));
                    }
                    rot_stopped |= r1.drag_stopped();
                    if cx || cy {
                        end.x = ex;
                        end.y = ey;
                        p.set_end(end);
                        changed = true;
                    }
                    if cz {
                        set_end_height(p, ez);
                        changed = true;
                    }
                });
                ui.end_row();
                ui.label(RichText::new(tr("Radius", "Радиус")).small().color(pal().text_dim));
                let mut r = p.radius();
                if ui.add(egui::DragValue::new(&mut r).speed(0.1).suffix(" m")).on_hover_text(tr("0 is a straight line, above 0 turns right, below 0 left", "0 — прямая, больше 0 — направо, меньше 0 — налево")).changed() {
                    p.v[4] = r as f32;
                    changed = true;
                }
                ui.end_row();
                ui.label(RichText::new(tr("Length", "Длина")).small().color(pal().text_dim));
                let mut l = p.length();
                if ui.add(egui::DragValue::new(&mut l).speed(0.1).range(0.0..=2000.0).suffix(" m")).changed() {
                    p.v[5] = l as f32;
                    changed = true;
                }
                ui.end_row();
                ui.label(RichText::new(tr("Slope", "Уклон")).small().color(pal().text_dim));
                ui.horizontal(|ui| {
                    let mut a = p.slope_start() * 100.0;
                    let mut b = p.slope_end() * 100.0;
                    if ui.add(egui::DragValue::new(&mut a).speed(0.05).suffix(" %")).changed() {
                        p.v[6] = (a / 100.0) as f32;
                        changed = true;
                    }
                    if ui.add(egui::DragValue::new(&mut b).speed(0.05).suffix(" %")).changed() {
                        p.v[7] = (b / 100.0) as f32;
                        changed = true;
                    }
                    if ui.button(icons::labelled(Icon::Slope, tr("Even grade", "Одинаковый уклон"))).on_hover_text(tr("Both ends take the one rise between their heights", "Оба конца с одним уклоном между их высотами")).clicked() {
                        let z = p.end().z;
                        set_end_height(p, z);
                        changed = true;
                    }
                });
                ui.end_row();
                // (whether this path lies on the deck, over it or under it - a path sunk into
                // the mesh is drawn red on the map, and this is by how much)
                ui.label(RichText::new(tr("Surface", "Поверхность")).small().color(pal().text_dim));
                ui.label(RichText::new(format!("{sink:+.2} m")).small().color(if sink < -0.02 {
                    theme::readable(Color32::from_rgb(230, 90, 110))
                } else if sink > 0.05 {
                    theme::readable(Color32::from_rgb(206, 190, 120))
                } else {
                    pal().text_dim
                }));
                ui.end_row();
                ui.label(RichText::new(tr("Kind", "Тип")).small().color(pal().text_dim));
                let mut k = p.v[8] as i32;
                let before = k;
                egui::ComboBox::from_id_salt("crossing kind").selected_text(kind_name(k)).width(150.0).show_ui(ui, |ui| {
                    for n in [0, 1, 2] {
                        ui.selectable_value(&mut k, n, kind_name(n));
                    }
                });
                p.v[8] = k as f32;
                changed |= k != before;
                ui.end_row();
                ui.label(RichText::new(tr("Width", "Ширина")).small().color(pal().text_dim));
                changed |= ui.add(egui::DragValue::new(&mut p.v[9]).speed(0.05).range(0.0..=30.0).suffix(" m")).changed();
                ui.end_row();
                ui.label(RichText::new(tr("Direction", "Направление движения")).small().color(pal().text_dim));
                let mut d = p.v[10] as i32;
                let before = d;
                egui::ComboBox::from_id_salt("crossing direction").selected_text(direction_name(d)).width(150.0).show_ui(ui, |ui| {
                    for n in [0, 1, 2] {
                        ui.selectable_value(&mut d, n, direction_name(n));
                    }
                });
                p.v[10] = d as f32;
                changed |= d != before;
                ui.end_row();
                ui.label(RichText::new(tr("Turn signal", "Поворот")).small().color(pal().text_dim));
                let mut t = p.v[11] as i32;
                let before = t;
                egui::ComboBox::from_id_salt("crossing turn").selected_text(turn_name(t)).width(150.0).show_ui(ui, |ui| {
                    for n in [TURN_NONE, TURN_LEFT, TURN_RIGHT] {
                        ui.selectable_value(&mut t, n, turn_name(n));
                    }
                });
                p.v[11] = t as f32;
                changed |= t != before;
                ui.end_row();
                ui.label(RichText::new(tr("Light", "Светофор")).small().color(pal().text_dim));
                let names: Vec<(i32, String)> = std::iter::once((-1, tr("None", "Нет").to_string())).chain(crossing.lights.iter().enumerate().map(|(n, l)| (n as i32, format!("#{n} {}", if l.name.trim().is_empty() { "-" } else { l.name.trim() })))).collect();
                let mut cur = p.light.unwrap_or(-1);
                let before = cur;
                egui::ComboBox::from_id_salt("crossing light").selected_text(names.iter().find(|(n, _)| *n == cur).map(|(_, s)| s.clone()).unwrap_or_else(|| tr("None", "Нет").into())).width(150.0).show_ui(ui, |ui| {
                    for (n, s) in &names {
                        ui.selectable_value(&mut cur, *n, s);
                    }
                });
                if cur != before {
                    p.light = (cur >= 0).then_some(cur);
                    changed = true;
                }
                ui.end_row();
            });
        }
        if let Some((at_end, h)) = rot_req {
            self.apply_rotation(&mut sheet.crossing, i, at_end, h);
            changed = true;
            rot_edit = true;
        }
        if rot_stopped && let Some(g) = self.rot_drag.take()
            && g.at_end
        {
            self.selected = Some((g.index + g.spawned).min(sheet.crossing.paths.len().saturating_sub(1)));
        }
        // (a cut at the middle: a long piece laid as one can only be bent by making it two, and
        // each half then has its own rotate. The same as the map's roads, which are cut with
        // the same key)
        {
            let long_enough = sheet.crossing.paths.get(i).is_some_and(|p| p.length() > 0.2);
            if ui.add_enabled(long_enough, egui::Button::new(icons::labelled(Icon::Cut, tr("Split", "Разделить"))).small()).on_hover_text(format!("{} (K)", tr("Cut in two: each piece can now be changed on its own", "Разрезана надвое: каждый кусок теперь можно менять отдельно"))).clicked()
                && let Some(at) = split_path(&mut sheet.crossing, i, 0.5)
            {
                self.selected = Some(at);
                self.reveal = true;
                self.rot_drag = None;
                changed = true;
            }
        }
        let blocked = ui.checkbox(&mut sheet.crossing.paths[i].crossing_problem, tr("Keeps the junction clear", "Держит перекрёсток свободным")).on_hover_text(tr("A vehicle waiting on this path holds the crossing empty for the others (`[crossingproblem]`)", "Машина на этом пути держит перекрёсток свободным для других (`[crossingproblem]`)")).changed();
        changed |= blocked;
        if blocked {
            rot_edit = false;
        }
        // blocking: which other paths wait while this one is taken
        let others: Vec<(usize, String)> = (0..sheet.crossing.paths.len()).filter(|j| *j != i).map(|j| (j, format!("#{j} {}", kind_name(sheet.crossing.paths[j].kind())))).collect();
        if !others.is_empty() {
            let n = sheet.crossing.paths[i].blocks.len();
            egui::CollapsingHeader::new(RichText::new(format!("{} ({n})", tr("Blocks", "Блокирует"))).small()).id_salt("crossing blocks").default_open(n > 0).show(ui, |ui| {
                for (j, label) in &others {
                    let mut on = sheet.crossing.paths[i].blocks.iter().any(|(a, _)| *a == *j as i32);
                    if ui.checkbox(&mut on, label).changed() {
                        let p = &mut sheet.crossing.paths[i];
                        p.blocks.retain(|(a, _)| *a != *j as i32);
                        if on {
                            p.blocks.push((*j as i32, 0));
                        }
                        changed = true;
                        rot_edit = false;
                    }
                }
            });
        }
        if changed && !rot_edit {
            self.rot_drag = None;
        }
        changed
    }

    /// Above the drawing: the zoom, laying a path, and the map's own view of the object.
    pub(super) fn view_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if icons::button(ui, Icon::ZoomOut, tr("Zoom out", "Отдалить")).clicked() {
                self.scale = (self.scale / 1.35).clamp(0.6, 400.0);
            }
            if icons::button(ui, Icon::ZoomIn, tr("Zoom in", "Приблизить")).clicked() {
                self.scale = (self.scale * 1.35).clamp(0.6, 400.0);
            }
            if ui.button(icons::labelled(Icon::Fit, tr("Fit", "Вписать"))).on_hover_text(tr("The whole crossing in view", "Весь перекрёсток в окне")).clicked() {
                self.fit = true;
            }
            ui.separator();
            // (a path laid with the mouse, from where it is pressed to where it is let go -
            // as a road is laid with the spline tool)
            if ui.selectable_label(self.draw, icons::labelled(Icon::Add, tr("Draw path", "Нарисовать путь"))).on_hover_text(tr("Drag from a path's start to its end to add one, as a road is drawn", "Проведите от начала пути к его концу, чтобы добавить путь, как рисуют дорогу")).clicked() {
                self.draw = !self.draw;
            }
            ui.separator();
            let show_3d = self.view_3d;
            if ui.selectable_label(show_3d, icons::labelled(Icon::Model3d, tr("3D", "3D"))).on_hover_text(tr("Show the path on the map itself: the crossing object in 3D, with its paths", "Показать пути на самой карте: объект перекрёстка в 3D со своими путями")).clicked() {
                // (the map is looked at as it is: pressing 3D only changes where the paths are
                // drawn, it does not take the view somewhere else. `Show on the map` frames it.)
                self.view_3d = true;
                self.draw = false;
            }
            if ui.selectable_label(!show_3d, icons::labelled(Icon::Map, tr("2D", "2D"))).on_hover_text(tr("Draw the crossing from above, in the window", "Рисовать перекрёсток сверху, в окне")).clicked() {
                self.view_3d = false;
                self.frame_on_map = false;
            }
        });
        // (below the row, where it wraps: in the row it would not, and the window would grow to
        // its length)
        ui.label(RichText::new(tr("Drag an end to move it. Snaps to another path's end; hold Ctrl to move it freely. A snapped end takes the other path's way and rise too, so the two meet smoothly. Wheel zooms, right or middle drag pans", "Тяните конец, чтобы сдвинуть его. Притягивается к концу другого пути; с Ctrl — свободно. Притянутый конец принимает и направление, и уклон другого пути, так что они сходятся плавно. Колесо — масштаб, правая/средняя кнопка — сдвиг")).small().color(pal().text_dim));
    }
}
