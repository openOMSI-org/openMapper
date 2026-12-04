//! Saving the crossing: its `.sco` written into the content folder and the map told.

use super::*;

impl CrossingPaths {
    pub(super) fn save(&mut self, ed: &mut Editor, roots: &Roots, assets: &mut Assets, actions: &mut Vec<crate::ui::Action>) {
        let Some(Sel::Object(k, id)) = self.target else { return };
        let Some(sheet) = self.sheet.as_ref() else { return };
        let crossing = sheet.crossing.clone();
        // (the object may not be what this was opened on any more: another map, or an undo that
        // put the original back, which then gets the copy again)
        let now = ed.doc.as_ref().filter(|d| d.dir == self.map_dir).and_then(|d| d.object(k, id)).map(|o| o.file.clone());
        let on_ours = now.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&self.rel));
        let on_original = now.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&self.from_rel));
        if !on_ours && !on_original {
            self.message = Some((tr("The map has changed since this was opened: open the object again", "Карта изменилась с момента открытия: откройте объект заново").into(), true));
            return;
        }
        if crossing.helpers.iter().any(|h| h.spline.trim().is_empty()) {
            self.message = Some((tr("A spline helper has no road type: pick one or remove it", "У точки привязки нет типа дороги: выберите его или удалите точку").into(), true));
            return;
        }
        let text = sheet.text();
        // (in the object's own file: the map's object keeps naming the file it names, and the
        // file as it stood is kept as its `.bak`)
        if self.save_mode == SaveMode::InPlace {
            let abs = self.abs.clone();
            // (a `.bak` that was there before is not the editor's: it is kept, and not noted)
            let had_bak = crossing_edit::bak_path(&abs).exists();
            match crossing_edit::write_in_place(&abs, &text, &self.bytes, &crossing) {
                Ok(false) => {
                    self.seen = crossing;
                    // (nothing was written, but the view may still hold the old model)
                    actions.push(crate::ui::Action::CrossingSaved(self.rel.clone()));
                    self.message = Some((tr("Saved", "Сохранено").into(), false));
                    return;
                }
                Ok(true) => {
                    if !had_bak {
                        crossing_edit::baks::note(roots, &crossing_edit::bak_path(&abs));
                    }
                    // (`copied` stays as it was: the file is the object's own, not a copy the
                    // editor made, and "As a new file" must still make one rather than write
                    // over it)
                    if let Ok(b) = std::fs::read(&abs) {
                        self.bytes = b;
                    }
                    self.seen = crossing;
                    crate::hot::own_change();
                    assets.forget_object_model(&self.rel);
                    let _ = assets.object(&self.rel);
                    // (the GPU model too, and only that one: the catalogue is not read again)
                    actions.push(crate::ui::Action::CrossingSaved(self.rel.clone()));
                    self.message = Some((tr("Saved", "Сохранено").into(), false));
                    return;
                }
                Err(e) => {
                    self.message = Some((format!("{e} {}", tr("Save the crossing as a new file instead", "Сохраните перекрёсток как новый файл")), true));
                    return;
                }
            }
        }
        let fresh = !self.copied;
        let (rel, abs) = if self.copied {
            (self.rel.clone(), self.abs.clone())
        } else {
            let map = ed.doc.as_ref().map(crate::junction::folder_name).unwrap_or_else(|| "map".into());
            let stem = std::path::Path::new(&self.rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "crossing".into());
            match crossing_edit::copy_into(roots, &self.rel, &map, &stem) {
                Ok(r) => {
                    let a = omsi_cfg::resolve_path(&roots.content, &r);
                    (r, a)
                }
                Err(e) => {
                    self.message = Some((e.to_string(), true));
                    return;
                }
            }
        };
        if let Err(e) = crossing_edit::write_checked(&abs, &text, &self.bytes, &crossing) {
            if fresh {
                crossing_edit::discard_copy(roots, &rel);
            }
            self.message = Some((e.to_string(), true));
            return;
        }
        // (the mark that this file is the editor's own: the next save writes it in place)
        let _ = std::fs::write(sidecar(&abs), format!("{{\"from\": {:?}}}", self.from_rel));
        self.copied = true;
        self.rel = rel.clone();
        self.abs = abs.clone();
        if let Ok(b) = std::fs::read(&abs) {
            self.bytes = b;
        }
        self.seen = crossing;
        crate::hot::own_change();
        assets.forget_object_model(&rel);
        let _ = assets.object(&rel);
        if fresh || !on_ours {
            ed.set_object_file(k, id, &rel);
        }
        // (this object's model only: the catalogue is untouched, whatever file it came from)
        actions.push(crate::ui::Action::CrossingSaved(self.rel.clone()));
        self.message = Some((tr("Saved", "Сохранено").into(), false));
    }
}
