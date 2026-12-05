//! The spline's textures along the bottom, numbered as the file numbers them: a click gives
//! one to the selected faces, the buttons add, move and take away.

use std::path::PathBuf;

use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Vec2};

use super::SplineEditor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::install::Roots;
use crate::sli::edit::{self, Item};
use crate::theme::pal;

const CARD: Vec2 = Vec2::new(92.0, 100.0);

pub(crate) fn strip(ed: &mut SplineEditor, ui: &mut egui::Ui, roots: Option<&Roots>) {
    ui.horizontal(|ui| {
        let buttons_w = 150.0;
        let w = (ui.available_width() - buttons_w).max(200.0);
        ui.allocate_ui_with_layout(Vec2::new(w, CARD.y + 8.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
            egui::ScrollArea::horizontal().id_salt("spline_textures").auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let current = ed.current_tex();
                    let faces = !edit::faces(&ed.doc, &ed.sel).is_empty();
                    for i in 0..ed.doc.textures.len() {
                        card(ed, ui, roots, i, current == Some(i), faces);
                    }
                    if ed.doc.textures.is_empty() {
                        ui.label(RichText::new(tr("No textures: add one", "Нет текстур: добавьте")).color(pal().text_dim));
                    }
                });
            });
        });
        ui.vertical(|ui| {
            ui.set_width(buttons_w);
            ui.label(RichText::new(tr("TEXTURES", "ТЕКСТУРЫ")).small().strong().color(pal().text_dim));
            let r = ui.button(icons::labelled(Icon::Add, tr("Add new", "Добавить")));
            let r = r.on_hover_text(tr("Add a texture: one of the pictures in the spline's texture folder, or any picture (copied there)", "Добавить текстуру: одну из картинок папки texture сплайна или любую (будет скопирована туда)"));
            egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                if let Some(p) = pick_picture(ed, ui, roots) {
                    if let Ok(name) = ed.files.adopt(&p, ed.path.as_deref(), roots) {
                        ed.active_tex = edit::add_texture(&mut ed.doc, &name);
                    }
                    ui.close();
                }
            });
            let cur = ed.current_tex();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let n = ed.doc.textures.len();
                if ui.add_enabled(cur.is_some_and(|c| c > 0), egui::Button::new(Icon::Left.text(15.0)).small()).on_hover_text(tr("Move the texture one place to the left (its faces keep their picture)", "Сдвинуть текстуру на место влево (её грани сохраняют картинку)")).clicked() {
                    let c = cur.unwrap();
                    edit::swap_textures(&mut ed.doc, c, c - 1);
                    ed.active_tex = c - 1;
                }
                if ui.add_enabled(cur.is_some_and(|c| c + 1 < n), egui::Button::new(Icon::Right.text(15.0)).small()).on_hover_text(tr("Move the texture one place to the right (its faces keep their picture)", "Сдвинуть текстуру на место вправо (её грани сохраняют картинку)")).clicked() {
                    let c = cur.unwrap();
                    edit::swap_textures(&mut ed.doc, c, c + 1);
                    ed.active_tex = c + 1;
                }
                let uses = cur.map(|c| edit::uses(&ed.doc, c)).unwrap_or(0);
                let hint = if uses > 0 {
                    format!("{} ({uses} {})", tr("Take the texture away: its faces take the texture before it", "Убрать текстуру: её грани получат текстуру перед ней"), tr("faces", "гр."))
                } else {
                    tr("Take the texture away", "Убрать текстуру").to_string()
                };
                if ui.add_enabled(cur.is_some(), egui::Button::new(Icon::Delete.text(15.0)).small()).on_hover_text(hint).clicked() {
                    edit::remove_texture(&mut ed.doc, cur.unwrap());
                    ed.active_tex = cur.unwrap().saturating_sub(1);
                }
            });
        });
    });
}

/// One texture's card: its picture, its number and name, how many faces it draws.
fn card(ed: &mut SplineEditor, ui: &mut egui::Ui, roots: Option<&Roots>, i: usize, current: bool, faces: bool) {
    let (rect, resp) = ui.allocate_exact_size(CARD, Sense::click());
    let p = ui.painter_at(rect);
    let name = ed.doc.textures[i].file.clone();
    let found = ed.files.picture(&name, ed.path.as_deref(), roots, ed.season);
    let pic = found.as_ref().and_then(|f| ed.pics.get(ui.ctx(), f));
    p.rect_filled(rect, 3.0, if current { pal().selection.gamma_multiply(0.6) } else { pal().field });
    let img = Rect::from_min_size(rect.min + Vec2::new(6.0, 4.0), Vec2::new(CARD.x - 12.0, 58.0));
    match pic {
        Some(t) => {
            p.image(t, img, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(img, 2.0, super::view2d::tex_colour(i).gamma_multiply(0.4));
            p.text(img.center(), Align2::CENTER_CENTER, "?", FontId::proportional(20.0), pal().text_dim);
        }
    }
    p.rect_stroke(img, 2.0, Stroke::new(2.0, super::view2d::tex_colour(i)), egui::StrokeKind::Outside);
    let short = ed.doc.textures[i].name().to_string();
    let mut job = egui::text::LayoutJob::simple(format!("{i}. {short}"), FontId::proportional(11.0), pal().text, CARD.x - 6.0);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    p.galley(egui::pos2(rect.left() + 3.0, img.bottom() + 4.0), galley, pal().text);
    let uses = edit::uses(&ed.doc, i);
    if current || resp.hovered() {
        p.rect_stroke(rect, 3.0, Stroke::new(1.5, if current { pal().accent } else { pal().widget_stroke_hover }), egui::StrokeKind::Inside);
    }
    let mut hint = format!("{i}. {name}\n{}\n{} {uses}", found.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| tr("The picture is not found", "Картинка не найдена").to_string()), tr("Faces drawn with it:", "Граней с ней:"));
    hint.push('\n');
    hint.push_str(if faces { tr("Click: give it to the selected faces", "Щелчок: дать её выбранным граням") } else { tr("Click: show its properties. Double-click: select its faces", "Щелчок: показать её свойства. Двойной щелчок: выбрать её грани") });
    let resp = resp.on_hover_text(hint);
    if resp.clicked() {
        ed.active_tex = i;
        if faces {
            ed.sel = edit::assign_texture(&mut ed.doc, &ed.sel, i);
            ed.mode = super::Mode::Faces;
        } else {
            // (the panel shows the chosen one when no face says otherwise)
            ed.sel.retain(|it| matches!(it, Item::Path(_) | Item::Height(_)));
        }
    }
    if resp.double_clicked() {
        ed.sel = ed.doc.profiles.iter().enumerate().filter(|(_, p)| p.tex == i).flat_map(|(p, pr)| (0..pr.pts.len().saturating_sub(1)).map(move |f| Item::Face(p, f))).collect();
        ed.mode = super::Mode::Faces;
    }
}

/// The pictures of the spline's folder to choose from, and any other file. Returns the one
/// chosen.
pub(crate) fn pick_picture(ed: &mut SplineEditor, ui: &mut egui::Ui, roots: Option<&Roots>) -> Option<PathBuf> {
    let mut out = None;
    let list = ed.files.folder_pictures(ed.path.as_deref(), roots);
    if list.is_empty() {
        ui.label(RichText::new(tr("The spline's texture folder has no pictures", "В папке texture сплайна нет картинок")).small().color(pal().text_dim));
    } else {
        ui.label(RichText::new(tr("In the spline's texture folder:", "В папке texture сплайна:")).small().color(pal().text_dim));
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for p in &list {
                let n = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                if ui.button(&n).on_hover_text(p.display().to_string()).clicked() {
                    out = Some(p.clone());
                }
            }
        });
    }
    ui.separator();
    if ui.button(icons::labelled(Icon::Folder, tr("Other picture…", "Другая картинка…"))).on_hover_text(tr("Any picture: it is copied into the spline's texture folder", "Любая картинка: она копируется в папку texture сплайна")).clicked() {
        out = rfd::FileDialog::new().add_filter(tr("Pictures", "Картинки"), &["bmp", "dds", "png", "jpg", "jpeg", "tga"]).pick_file();
    }
    out
}
