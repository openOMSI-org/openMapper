//! The lights page's side panel and its timeline of the signal programs.

use super::*;

impl CrossingPaths {
    /// The light page's left side: which light, which of its phases, what that phase shows,
    /// the detector and the request loops - as the crossing editor's traffic light window.
    pub(super) fn lights_side(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet, width: f32) {
        if self.light.is_some_and(|l| l >= sheet.crossing.lights.len()) {
            self.light = None;
            self.phase = None;
        }
        if self.light.is_none() && !sheet.crossing.lights.is_empty() {
            self.light = Some(0);
        }
        let count = sheet.crossing.lights.len();

        // ---- which light, its name and the cycle it runs in (the window's own top box)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(width - 12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Traffic light", "Светофор")).strong());
                let shown = self.light.map(|i| i + 1).unwrap_or(0);
                ui.label(RichText::new(format!("{shown} / {count}")).monospace().small().color(pal().text_dim));
                if ui.add_enabled(self.light.is_some_and(|i| i > 0), egui::Button::new(Icon::ChevronLeft.text(15.0)).small()).on_hover_text(tr("The light before", "Предыдущий светофор")).clicked() {
                    self.light = self.light.map(|i| i - 1);
                    self.phase = Some(0);
                }
                if ui.add_enabled(self.light.is_some_and(|i| i + 1 < count), egui::Button::new(Icon::ChevronRight.text(15.0)).small()).on_hover_text(tr("The next light", "Следующий светофор")).clicked() {
                    self.light = self.light.map(|i| i + 1);
                    self.phase = Some(0);
                }
                if icons::small(ui, Icon::Add, tr("A light", "Светофор")).clicked() {
                    self.light = Some(sheet.crossing.add_light());
                    self.phase = Some(0);
                }
                if ui.add_enabled(self.light.is_some(), egui::Button::new(Icon::Delete.text(15.0)).small()).on_hover_text(tr("Remove this light", "Удалить этот светофор")).clicked() {
                    if let Some(i) = self.light {
                        sheet.crossing.remove_light(i);
                        self.light = if sheet.crossing.lights.is_empty() { None } else { Some(i.min(sheet.crossing.lights.len() - 1)) };
                        self.phase = Some(0);
                    }
                }
            });
            if let Some(i) = self.light {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Name", "Имя")).small().color(pal().text_dim));
                    ui.add(egui::TextEdit::singleline(&mut sheet.crossing.lights[i].name).desired_width(ui.available_width()));
                });
                ui.horizontal(|ui| {
                    let mut on = sheet.crossing.has_cycle();
                    if ui.checkbox(&mut on, tr("Cycle", "Цикл")).on_hover_text(tr("`[traffic_lights_group]`: the seconds of one run. Unset, the longest light's phases add up to it", "`[traffic_lights_group]`: секунды одного круга. Если не задан — сумма фаз самой длинной программы")).changed() {
                        sheet.crossing.cycle = if on { Some(sheet.crossing.phases_sum().max(1.0)) } else { None };
                    }
                    let len = sheet.crossing.cycle_len();
                    if let Some(c) = sheet.crossing.cycle.as_mut() {
                        ui.add(egui::DragValue::new(c).speed(0.5).range(1.0..=600.0).suffix(" s"));
                    } else {
                        ui.label(RichText::new(format!("{len:.0} s")).monospace().small().color(pal().text_dim));
                    }
                });
            } else if count == 0 {
                ui.label(RichText::new(tr("A crossing with lights needs the signal heads on the map: the game only runs a program that heads are linked to", "Перекрёстку со светофором нужны головки на карте: игра запускает программу, только если к ней привязаны головки")).small().color(pal().text_dim));
            }
        });

        // ---- the phase and what it shows (the window's "Traffic Light Phase" box)
        ui.add_space(3.0);
        if let Some(i) = self.light {
            let n = sheet.crossing.lights[i].phases.len();
            if self.phase.is_some_and(|p| p >= n) {
                self.phase = if n > 0 { Some(n - 1) } else { None };
            }
            if self.phase.is_none() && n > 0 {
                self.phase = Some(0);
            }
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(width - 12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Phase", "Фаза")).strong());
                    ui.label(RichText::new(format!("{} / {n}", self.phase.map(|p| p + 1).unwrap_or(0))).monospace().small().color(pal().text_dim));
                    if ui.add_enabled(self.phase.is_some_and(|p| p > 0), egui::Button::new(Icon::ChevronLeft.text(15.0)).small()).on_hover_text(tr("The phase before", "Предыдущая фаза")).clicked() {
                        self.phase = self.phase.map(|p| p - 1);
                    }
                    if ui.add_enabled(self.phase.is_some_and(|p| p + 1 < n), egui::Button::new(Icon::ChevronRight.text(15.0)).small()).on_hover_text(tr("The next phase", "Следующая фаза")).clicked() {
                        self.phase = self.phase.map(|p| p + 1);
                    }
                    if icons::small(ui, Icon::Add, tr("A phase", "Фаза")).clicked() {
                        let at = self.phase.map(|p| p + 1).unwrap_or(n);
                        self.phase = sheet.crossing.insert_phase(i, at);
                    }
                    if ui.add_enabled(self.phase.is_some(), egui::Button::new(Icon::Delete.text(15.0)).small()).on_hover_text(tr("Delete", "Удалить")).clicked() {
                        if let Some(p) = self.phase {
                            sheet.crossing.remove_phase(i, p);
                            let n = sheet.crossing.lights[i].phases.len();
                            self.phase = if n == 0 { None } else { Some(p.min(n - 1)) };
                        }
                    }
                });
                if let Some(p) = self.phase {
                    let mut state = sheet.crossing.lights[i].phases[p].state;
                    // (the states laid out three to a row, as the crossing editor's own list)
                    egui::Grid::new("crossing aspects").num_columns(3).spacing([8.0, 0.0]).max_col_width(width / 3.0 - 12.0).show(ui, |ui| {
                        for code in 0..=12 {
                            let label = RichText::new(format!("{code} {}", aspect_symbol(code))).small().color(theme::readable(aspect_color(code)));
                            ui.radio_value(&mut state, code, label).on_hover_text(format!("{} ({})", aspect_name(code), aspect_symbol(code)));
                            if code % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
                    if state != sheet.crossing.lights[i].phases[p].state {
                        sheet.crossing.lights[i].phases[p].state = state;
                    }
                    let mut det = sheet.crossing.lights[i].approach_dist;
                    let mut on = det.is_some();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("Duration", "Длительность")).small().color(pal().text_dim));
                        ui.add(egui::DragValue::new(&mut sheet.crossing.lights[i].phases[p].duration).speed(0.2).range(0.0..=900.0).suffix(" s"));
                        ui.separator();
                        if ui.checkbox(&mut on, tr("Detector", "Мелдер")).on_hover_text(tr("`[approachdist]`: how far before the stop line a vehicle registers a request", "`[approachdist]`: за сколько метров до стоп-линии машина запрашивает")).changed() {
                            det = if on { Some(det.unwrap_or(10.0).max(0.0)) } else { None };
                        }
                        if let Some(d) = det.as_mut() {
                            ui.add(egui::DragValue::new(d).speed(0.2).range(0.0..=200.0).suffix(" m"));
                        }
                    });
                    sheet.crossing.lights[i].approach_dist = det;
                    let sum = sheet.crossing.phases_sum();
                    let len = sheet.crossing.cycle_len();
                    if (sum - len).abs() > 0.5 {
                        ui.label(RichText::new(tr("The phases do not add up to the cycle: the last one holds to its end", "Фазы не складываются в цикл: последняя длится до его конца")).small().color(pal().text_dim));
                    }
                }
            });
        }

        // ---- the lights of the crossing, as the window's own list
        ui.add_space(3.0);
        egui::ScrollArea::vertical().id_salt("crossing light list").max_height(96.0).auto_shrink([false, true]).show(ui, |ui| {
            for (k, l) in sheet.crossing.lights.iter().enumerate() {
                let name = if l.name.trim().is_empty() { tr("(no name)", "(без имени)") } else { l.name.trim() };
                let color = l.phases.first().map(|p| theme::readable(aspect_color(p.state))).unwrap_or(pal().text_dim);
                if ui.selectable_label(self.light == Some(k), RichText::new(format!("{k}: {name}")).color(color)).clicked() {
                    self.light = Some(k);
                    self.phase = Some(0);
                }
            }
        });

        // ---- the request loops, as the numbers they are
        egui::CollapsingHeader::new(RichText::new(format!("{} ({})", tr("Request loops", "Петли запроса"), sheet.crossing.stops.len() + sheet.crossing.jumps.len())).small()).id_salt("crossing stops").default_open(false).show(ui, |ui| {
            let mut stop_gone = None;
            for (n, s) in sheet.crossing.stops.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("stop", "стоп")).small().color(pal().text_dim));
                    ui.add(egui::DragValue::new(&mut s[0]).speed(0.2).prefix("L"));
                    ui.add(egui::DragValue::new(&mut s[1]).speed(0.2).suffix(" s"));
                    ui.add(egui::DragValue::new(&mut s[2]).range(0.0..=1.0).speed(0.1).prefix("req "));
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        stop_gone = Some(n);
                    }
                });
            }
            if let Some(n) = stop_gone {
                sheet.crossing.stops.remove(n);
            }
            let mut jump_gone = None;
            for (n, j) in sheet.crossing.jumps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("jump", "переход")).small().color(pal().text_dim));
                    ui.add(egui::DragValue::new(&mut j[0]).speed(0.2).prefix("L"));
                    ui.add(egui::DragValue::new(&mut j[1]).speed(0.2).suffix(" s"));
                    ui.add(egui::DragValue::new(&mut j[2]).range(0.0..=1.0).speed(0.1).prefix("req "));
                    ui.add(egui::DragValue::new(&mut j[3]).speed(0.2).prefix(tr("to ", "к ")).suffix(" s"));
                    if icons::small(ui, Icon::Delete, tr("Delete", "Удалить")).clicked() {
                        jump_gone = Some(n);
                    }
                });
            }
            if let Some(n) = jump_gone {
                sheet.crossing.jumps.remove(n);
            }
        });
    }

    /// The light program's timeline: a row per light, a column per second, each phase a block
    /// of its colour, the phase's number written in it - the traffic light window's grid.
    pub(super) fn timeline_ui(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) {
        let cycle = sheet.crossing.cycle_len();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Timeline", "Временная диаграмма")).strong());
            ui.label(RichText::new(format!("{cycle:.0} s")).monospace().small().color(pal().text_dim));
            if icons::small(ui, Icon::ZoomOut, tr("Zoom out", "Отдалить")).clicked() {
                self.sec_px = (self.sec_px / 1.25).clamp(3.0, 80.0);
                self.sec_fit = false;
            }
            if icons::small(ui, Icon::ZoomIn, tr("Zoom in", "Приблизить")).clicked() {
                self.sec_px = (self.sec_px * 1.25).clamp(3.0, 80.0);
                self.sec_fit = false;
            }
            if ui.small_button(icons::labelled(Icon::Fit, tr("Fit", "Вписать"))).on_hover_text(tr("The whole cycle across the width (as the traffic light window has it)", "Весь цикл по ширине (как в окне светофора)")).clicked() {
                self.sec_fit = true;
            }
        });
        // (a second per pixel width the whole cycle fits in, until the zoom is used: the
        // window shows the program end to end, as OMSI's own does)
        if self.sec_fit && cycle > 0.0 {
            let room = (ui.available_width() - GUTTER - 24.0).max(120.0);
            self.sec_px = (room / cycle).clamp(2.0, 40.0);
        }
        ui.label(RichText::new(tr("Click a block to edit that phase; drag its right edge to change how long it lasts", "Нажмите на блок, чтобы править эту фазу; потяните его правый край, чтобы изменить её длительность")).small().color(pal().text_dim));

        let rows = sheet.crossing.lights.len();
        let size = Vec2::new((GUTTER + cycle * self.sec_px + 18.0).max(ui.available_width()), HEAD + rows.max(1) as f32 * ROW_H + 2.0);
        egui::ScrollArea::both().id_salt("crossing timeline").auto_shrink([false, false]).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            #[cfg(test)]
            {
                self.last_timeline = Some(rect);
            }
            let p = ui.painter_at(rect);
            let x = |t: f32| rect.left() + GUTTER + t * self.sec_px;
            let top = rect.top() + HEAD;
            p.rect_filled(rect, egui::CornerRadius::ZERO, pal().view);
            p.rect_filled(egui::Rect::from_min_max(rect.min, Pos2::new(rect.right(), top)), egui::CornerRadius::ZERO, Color32::from_rgb(38, 41, 38));

            // the seconds: a line each, a number every five
            let tick = if self.sec_px >= 9.0 { 1.0 } else if self.sec_px >= 4.5 { 2.0 } else { 5.0 };
            let mut t = 0.0f32;
            while t <= cycle + 0.01 {
                let major = (t % 5.0).abs() < 1e-3;
                let xa = x(t);
                p.line_segment([Pos2::new(xa, rect.top()), Pos2::new(xa, rect.bottom())], Stroke::new(1.0, Color32::from_white_alpha(if major { 42 } else { 14 })));
                if major && self.sec_px >= 7.0 || (t % 10.0).abs() < 1e-3 {
                    p.text(Pos2::new(xa + 2.0, rect.top() + 2.0), egui::Align2::LEFT_TOP, format!("{t:.0}"), egui::FontId::monospace(9.0), pal().view_text_dim);
                }
                t += tick;
            }

            // the lights, one row each
            let segs = sheet.crossing.timeline();
            for i in 0..rows {
                let y0 = top + i as f32 * ROW_H;
                let row = egui::Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y0 + ROW_H));
                if i % 2 == 1 {
                    p.rect_filled(row, egui::CornerRadius::ZERO, Color32::from_white_alpha(6));
                }
                if self.light == Some(i) {
                    p.rect_filled(egui::Rect::from_min_max(row.min, Pos2::new(rect.left() + GUTTER, row.bottom())), egui::CornerRadius::ZERO, Color32::from_rgb(46, 54, 48));
                }
                p.line_segment([Pos2::new(rect.left(), row.bottom()), Pos2::new(rect.right(), row.bottom())], Stroke::new(1.0, Color32::from_white_alpha(18)));
                let l = &sheet.crossing.lights[i];
                let name = if l.name.trim().is_empty() { "-" } else { l.name.trim() };
                p.text(Pos2::new(rect.left() + 5.0, y0 + ROW_H / 2.0), egui::Align2::LEFT_CENTER, format!("{i}  {name}"), egui::FontId::monospace(9.0), if self.light == Some(i) { HANDLE } else { pal().view_text_dim });
                p.line_segment([Pos2::new(rect.left() + GUTTER, y0), Pos2::new(rect.left() + GUTTER, y0 + ROW_H)], Stroke::new(1.0, Color32::from_white_alpha(28)));
                for s in segs.iter().filter(|s| s.light == i) {
                    let block = egui::Rect::from_min_max(
                        Pos2::new(x(s.start), y0 + 1.0),
                        Pos2::new(x(s.end).max(x(s.start) + 1.0), y0 + ROW_H - 1.0),
                    );
                    let fill = aspect_color(s.state);
                    p.rect_filled(block, egui::CornerRadius::ZERO, fill);
                    if s.own_end < s.end - 0.001 {
                        // (the last phase holds to the cycle's end: that tail is paler)
                        p.rect_filled(egui::Rect::from_min_max(Pos2::new(x(s.own_end), block.top()), block.max), egui::CornerRadius::ZERO, fill.gamma_multiply(0.55));
                    }
                    let on = self.light == Some(i) && self.phase == Some(s.phase);
                    if on {
                        p.rect_stroke(block, egui::CornerRadius::ZERO, Stroke::new(1.4, HANDLE), egui::StrokeKind::Inside);
                    }
                    if block.width() >= 13.0 {
                        p.text(block.center(), egui::Align2::CENTER_CENTER, s.phase.to_string(), egui::FontId::monospace(9.0), Color32::from_black_alpha(190));
                    }
                }
            }
            p.rect_stroke(rect, egui::CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(30)), egui::StrokeKind::Inside);

            // ---- the mouse
            let time_at = |pos: Pos2| ((pos.x - rect.left() - GUTTER) / self.sec_px).clamp(0.0, cycle);
            let row_at = |pos: Pos2| -> Option<usize> {
                if pos.y < top {
                    return None;
                }
                let i = ((pos.y - top) / ROW_H).floor() as usize;
                (i < rows).then_some(i)
            };
            let edge_near = |pos: Pos2| -> Option<(usize, usize)> {
                let i = row_at(pos)?;
                let near = segs.iter().find(|s| s.light == i && (x(s.end) - pos.x).abs() <= 4.0)?;
                Some((i, near.phase))
            };
            if resp.hovered() && resp.hover_pos().and_then(edge_near).is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.edge = None;
                // (where the press went down: by the time a drag starts the pointer has moved)
                let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                if let Some(pos) = origin {
                    if let Some(i) = row_at(pos) {
                        if pos.x < rect.left() + GUTTER {
                            self.light = Some(i);
                            self.phase = Some(0);
                        } else if let Some((l, ph)) = edge_near(pos) {
                            // (on a block's edge: that phase is the one being dragged)
                            self.light = Some(l);
                            self.phase = Some(ph);
                            self.edge = Some((l, ph));
                        } else if let Some(ph) = sheet.crossing.phase_at(i, time_at(pos)) {
                            self.light = Some(i);
                            self.phase = Some(ph);
                        }
                    }
                }
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let (Some((l, ph)), Some(pos)) = (self.edge, resp.interact_pointer_pos()) {
                    sheet.crossing.resize_phase(l, ph, time_at(pos));
                }
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                self.edge = None;
            }
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if let Some(i) = row_at(pos) {
                        self.light = Some(i);
                        if pos.x < rect.left() + GUTTER {
                            self.phase = Some(0);
                        } else if let Some(ph) = sheet.crossing.phase_at(i, time_at(pos)) {
                            self.phase = Some(ph);
                        }
                    }
                }
            }
        });
    }
}
