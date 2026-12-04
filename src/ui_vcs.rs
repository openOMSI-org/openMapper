//! File > History and branches: the map's versions on a timeline, its branches, what changed
//! between two versions (listed and marked on the map), merging, change proposals and who
//! changed the selected object.

use std::collections::BTreeMap;
use std::sync::mpsc;

use egui::{Color32, RichText};
use glam::{DVec2, DVec3};

use crate::doc::{Document, Sel};
use crate::editor::Editor;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::pal;
use crate::ui::Action;
use crate::vcs::diff::{Diff, Kind, What};
use crate::vcs::merge::{Part, Side};
use crate::vcs::{self, blame::Blame, Commit, Refs, Repo};

/// One side of a comparison.
#[derive(Debug, Clone, PartialEq)]
enum Src {
    /// Before the first version.
    Nothing,
    Version(String),
    /// The map's files as saved.
    Disk,
}

/// Work done on a thread, back in a later frame.
enum Done {
    Recorded(anyhow::Result<Option<Commit>>),
    Diffed(String, anyhow::Result<Diff>),
}

/// A merge being looked at before it is written.
struct MergeView {
    theirs: Commit,
    parts: Vec<Part>,
    choice: BTreeMap<String, Side>,
    /// How many of theirs new objects and splines get new IDCodes (the map has theirs already).
    renumbered: usize,
}

/// The small form under the branch bar: one thing at a time, its own name field.
#[derive(Debug, Clone, PartialEq)]
enum BranchForm {
    /// A new branch from `from` (a version), switched to at once when `switch`.
    New { name: String, from: String, from_label: String, switch: bool },
    Rename { name: String },
}

#[derive(Default)]
pub struct VcsWindow {
    pub open: bool,
    repo: Option<Repo>,
    refs: Refs,
    timeline: Vec<Commit>,
    stale: bool,
    jobs: Vec<mpsc::Receiver<Done>>,
    /// One version (its changes), or two (between them).
    selected: Vec<String>,
    /// Shown: what the selection compares, and what changed.
    diff: Option<(String, Diff)>,
    diff_running: bool,
    /// The changes marked on the map.
    overlay: bool,
    /// The branch a proposal is sent from (the one the map is on unless one is picked in the
    /// "Send" menu).
    branch: String,
    /// The branch form open under the branch bar, if any.
    form: Option<BranchForm>,
    /// Each branch: when its last version was made and how many versions it has that the
    /// branch the map is on has not (read with the timeline).
    tips: BTreeMap<String, (u64, usize)>,
    /// A branch to delete, waiting for the second click.
    confirm_delete: Option<String>,
    help: bool,
    message: String,
    edit: Option<(String, String)>,
    merge: Option<MergeView>,
    blame: Option<(Sel, Result<Blame, String>)>,
    /// The undo steps there were at the last version (the next one's message is the steps since).
    steps_seen: Vec<String>,
    author: String,
    error: Option<String>,
}

fn spawn(f: impl FnOnce() -> Done + Send + 'static) -> mpsc::Receiver<Done> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

/// When, said the short way ("5 min ago", a date further back).
fn ago(t: u64) -> String {
    let d = vcs::now().saturating_sub(t);
    match d {
        0..60 => tr("just now", "только что").to_string(),
        60..3600 => format!("{} {}", d / 60, tr("min ago", "мин назад")),
        3600..86_400 => format!("{} {}", d / 3600, tr("h ago", "ч назад")),
        86_400..604_800 => format!("{} {}", d / 86_400, tr("days ago", "дн. назад")),
        _ => date(t),
    }
}

fn date(t: u64) -> String {
    let c = crate::doc::civil(t as i64 / 86_400);
    let s = t % 86_400;
    format!("{}-{:02}-{:02} {:02}:{:02} UTC", c / 10_000, c / 100 % 100, c % 100, s / 3600, s / 60 % 60)
}

fn short(c: &Commit) -> String {
    let m = vcs::first_line(&c.message);
    if m.is_empty() { tr("(no message)", "(без описания)").to_string() } else { m.chars().take(80).collect() }
}

fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Added => Color32::from_rgb(70, 190, 90),
        Kind::Removed => Color32::from_rgb(220, 70, 60),
        Kind::Moved | Kind::Changed => Color32::from_rgb(230, 190, 50),
    }
}

/// The element on the map open now, to select.
fn sel_of(doc: &Document, tile: crate::doc::TileKey, what: What, id: i64) -> Option<Sel> {
    match what {
        What::Object => doc.object(tile, id).map(|_| Sel::Object(tile, id)),
        What::Spline => doc.spline(tile, id).map(|_| Sel::Spline(tile, id)),
        What::Row => doc.attachment(tile, id).map(|_| Sel::Attached(tile, id)),
    }
}

impl VcsWindow {
    fn author(&self) -> String {
        if self.author.trim().is_empty() { tr("someone", "кто-то").to_string() } else { self.author.clone() }
    }

    fn record(&mut self, message: String) {
        let (Some(repo), author) = (self.repo.clone(), self.author()) else { return };
        self.jobs.push(spawn(move || Done::Recorded(repo.snapshot(&message, &author))));
    }

    /// A map was opened: its history, started now if it has none, and what changed on disk since
    /// its last version kept as one. A map not saved into its own folder yet has none.
    pub fn map_opened(&mut self, doc: &Document, author: &str) {
        let author = author.to_string();
        *self = VcsWindow { open: self.open, overlay: self.overlay, author, ..Default::default() };
        if doc.fresh || doc.source.is_some() {
            return;
        }
        let repo = Repo::of(&doc.dir);
        let msg = if repo.exists() { tr("Changes made outside openMapper", "Изменения, сделанные вне openMapper") } else { tr("The map when its history began", "Карта на момент начала истории") };
        self.repo = Some(repo);
        self.record(msg.to_string());
        self.stale = true;
    }

    /// The map was saved: kept as a version, its message the undo steps since the last one.
    pub fn saved(&mut self, doc: &Document, steps: Vec<String>, author: &str) {
        self.author = author.to_string();
        if self.repo.is_none() && !doc.fresh && doc.source.is_none() {
            self.repo = Some(Repo::of(&doc.dir));
        }
        let msg = vcs::message_of_steps(&self.steps_seen, &steps);
        self.steps_seen = steps;
        self.record(if msg.is_empty() { tr("Saved", "Сохранено").to_string() } else { msg });
    }

    fn poll(&mut self, ed: &mut Editor) {
        let mut done = Vec::new();
        self.jobs.retain(|rx| match rx.try_recv() {
            Ok(d) => {
                done.push(d);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => false,
        });
        for d in done {
            match d {
                Done::Recorded(Ok(_)) => self.stale = true,
                Done::Recorded(Err(e)) => ed.error(format!("{}: {e}", tr("Could not keep the version in the map's history", "Не удалось сохранить версию в истории карты"))),
                Done::Diffed(key, r) => {
                    self.diff_running = false;
                    match r {
                        Ok(d) => self.diff = Some((key, d)),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            }
        }
    }

    fn reload(&mut self) {
        let Some(repo) = &self.repo else { return };
        self.refs = repo.refs();
        self.timeline = repo.timeline();
        self.branch = self.refs.head.clone();
        let here = self.refs.branches.get(&self.refs.head).map(|id| repo.ancestors(id)).unwrap_or_default();
        self.tips = self
            .refs
            .branches
            .iter()
            .map(|(b, id)| {
                let time = self.timeline.iter().find(|c| c.id == *id).map(|c| c.time).unwrap_or(0);
                let ahead = if *b == self.refs.head { 0 } else { repo.ancestors(id).difference(&here).count() };
                (b.clone(), (time, ahead))
            })
            .collect();
        if self.confirm_delete.as_ref().is_some_and(|b| !self.refs.branches.contains_key(b)) {
            self.confirm_delete = None;
        }
        self.selected.retain(|id| self.timeline.iter().any(|c| c.id == *id));
        self.stale = false;
    }

    /// What the selection compares: (older, newer).
    fn wanted_diff(&self, against_disk: bool) -> Option<(Src, Src)> {
        let repo = self.repo.as_ref()?;
        match self.selected.as_slice() {
            [one] if against_disk => Some((Src::Version(one.clone()), Src::Disk)),
            [one] => Some((repo.commit(one)?.parents.first().cloned().map(Src::Version).unwrap_or(Src::Nothing), Src::Version(one.clone()))),
            [a, b] => {
                let (ca, cb) = (repo.commit(a)?, repo.commit(b)?);
                let (a, b) = (Src::Version(a.clone()), Src::Version(b.clone()));
                Some(if ca.time <= cb.time { (a, b) } else { (b, a) })
            }
            _ => None,
        }
    }

    fn start_diff(&mut self, against_disk: bool) {
        let (Some(repo), Some((a, b))) = (self.repo.clone(), self.wanted_diff(against_disk)) else {
            self.diff = None;
            return;
        };
        let key = format!("{a:?}{b:?}");
        if self.diff.as_ref().is_some_and(|(k, _)| *k == key) && b != Src::Disk {
            return;
        }
        self.diff_running = true;
        self.jobs.push(spawn(move || {
            let files = |s: &Src| -> anyhow::Result<vcs::Files> {
                match s {
                    Src::Nothing => Ok(vcs::Files::new()),
                    Src::Version(id) => Ok(repo.commit(id).map(|c| c.files).unwrap_or_default()),
                    Src::Disk => Ok(repo.files_now()?.0),
                }
            };
            Done::Diffed(key, files(&a).and_then(|fa| vcs::diff::diff(&repo, &fa, &files(&b)?)))
        }));
    }

    /// After the map's files were written: read it again.
    fn reopen(&mut self, actions: &mut Vec<Action>) {
        self.stale = true;
        self.diff = None;
        actions.push(Action::Force(Box::new(Action::ReloadFromDisk)));
    }

    fn failed(&mut self, ed: &mut Editor, what: &str, e: anyhow::Error) {
        ed.error(format!("{what}: {e}"));
    }

    pub fn window(&mut self, ctx: &egui::Context, ed: &mut Editor, actions: &mut Vec<Action>) {
        self.poll(ed);
        self.merge_window(ctx, ed, actions);
        if !self.open {
            return;
        }
        if self.stale {
            self.reload();
        }
        let mut open = self.open;
        egui::Window::new(icons::labelled(Icon::History, tr("History and branches", "История и ветки"))).id(egui::Id::new("map history")).open(&mut open).default_pos([320.0, 90.0]).default_size([520.0, 640.0]).resizable(true).show(ctx, |ui| {
            // (the history of the map open now only)
            let Some(repo) = self.repo.clone().filter(|r| ed.doc.as_ref().is_some_and(|d| d.dir == r.map_dir)) else {
                ui.label(tr("The map's history begins once it is saved into its own folder.", "История карты начнётся, когда она будет сохранена в свою папку."));
                return;
            };
            let dirty = ed.doc.as_ref().is_some_and(|d| d.is_dirty());
            self.branches(ui, ed, &repo, dirty, actions);
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.message).hint_text(tr("What this version is", "Что это за версия")).desired_width(240.0));
                if ui.add_enabled(!dirty, egui::Button::new(icons::labelled(Icon::Bookmark, tr("Keep a version", "Сохранить версию")))).on_hover_text(tr("The map as saved, kept in its history with this message", "Карта в сохранённом виде попадёт в историю с этим описанием")).on_disabled_hover_text(tr("Save the map first: a version is the map as saved", "Сначала сохраните карту: версия это карта в сохранённом виде")).clicked() {
                    let m = std::mem::take(&mut self.message);
                    self.record(if m.trim().is_empty() { tr("Version", "Версия").to_string() } else { m });
                }
            });
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(pal().error));
            }
            ui.separator();
            self.timeline_list(ui);
            ui.separator();
            self.details(ui, ed, &repo, dirty, actions);
            self.blame_line(ui, ed, &repo);
        });
        self.open = open;
    }

    fn branches(&mut self, ui: &mut egui::Ui, ed: &mut Editor, repo: &Repo, dirty: bool, actions: &mut Vec<Action>) {
        let head = self.refs.head.clone();
        let head_tip = self.refs.branches.get(&head).cloned();
        // Where the map is: one line, always in sight.
        ui.horizontal(|ui| {
            ui.label(Icon::Split.text(16.0).color(pal().accent));
            ui.label(RichText::new(tr("You are on branch", "Вы на ветке")).color(pal().text_dim));
            ui.label(RichText::new(&head).strong().color(pal().accent));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(Icon::Info.text(14.0)).frame(false)).on_hover_text(tr("What are branches?", "Что такое ветки?")).clicked() {
                    self.help = !self.help;
                }
            });
        });
        if self.help {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(RichText::new(tr(
                    "Every save of the map is kept as a version on the branch you are on.\n\
                     A branch is a separate line of versions: make one to try something out (a new district, another timetable) without touching the main map.\n\
                     Switching branch puts that branch's map on disk and opens it. Your other branches stay as they were.\n\
                     Happy with a branch? Switch back to main and merge it in. Not happy? Delete it.",
                    "Каждое сохранение карты становится версией на текущей ветке.\n\
                     Ветка это отдельная линия версий: создайте её, чтобы попробовать что-то (новый район, другое расписание), не трогая основную карту.\n\
                     При переключении ветки её карта записывается на диск и открывается. Остальные ветки остаются как были.\n\
                     Ветка удалась? Вернитесь на main и влейте её. Не удалась? Удалите её.",
                )).small());
            });
        }
        if dirty {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Unsaved changes: save the map before switching or merging.", "Есть несохранённые изменения: сохраните карту перед переключением или слиянием.")).color(pal().warn));
                if ui.small_button(icons::labelled(Icon::Save, tr("Save", "Сохранить"))).clicked() {
                    actions.push(Action::Save);
                }
            });
        }
        let ago_of = |tips: &BTreeMap<String, (u64, usize)>, b: &str| tips.get(b).map(|(t, _)| if *t > 0 { ago(*t) } else { String::new() }).unwrap_or_default();
        let mut switch_to: Option<String> = None;
        let mut merge_from: Option<String> = None;
        let mut send_from: Option<String> = None;
        let mut open_proposal = false;
        ui.horizontal_wrapped(|ui| {
            // Switch: pick a branch and the map is on it.
            egui::ComboBox::from_id_salt("vcs branch").width(200.0).selected_text(icons::labelled(Icon::Swap, tr("Switch branch", "Сменить ветку"))).show_ui(ui, |ui| {
                for b in self.refs.branches.keys() {
                    let here = *b == head;
                    let when = ago_of(&self.tips, b);
                    let text = if here { format!("✓ {b}   {}", tr("(you are here)", "(вы здесь)")) } else { format!("    {b}   {when}") };
                    let r = ui.add_enabled(!here && !dirty, egui::Button::selectable(here, text));
                    let r = if dirty { r.on_disabled_hover_text(tr("Save the map first", "Сначала сохраните карту")) } else { r };
                    if r.clicked() {
                        switch_to = Some(b.clone());
                    }
                }
            })
            .response
            .on_hover_text(tr("The map's files become the chosen branch's and the map is opened again. Nothing is lost: the branch you leave keeps its versions.", "Файлы карты станут файлами выбранной ветки, и карта откроется заново. Ничего не теряется: ветка, с которой вы уходите, сохраняет свои версии."));
            if ui.add_enabled(head_tip.is_some(), egui::Button::new(icons::labelled(Icon::Add, tr("New branch", "Новая ветка")))).on_hover_text(tr("A new branch starting from the map as it is now", "Новая ветка, начиная с карты в её нынешнем виде")).clicked() {
                let (from, from_label) = match self.selected.as_slice() {
                    [one] => (one.clone(), self.timeline.iter().find(|c| c.id == *one).map(short).unwrap_or_default()),
                    _ => (head_tip.clone().unwrap_or_default(), format!("{} {head}", tr("the latest version of", "последней версии ветки"))),
                };
                self.form = Some(BranchForm::New { name: String::new(), from, from_label, switch: true });
            }
            let others: Vec<String> = self.refs.branches.keys().filter(|b| **b != head).cloned().collect();
            ui.add_enabled_ui(!others.is_empty() && !dirty, |ui| {
                ui.menu_button(icons::labelled(Icon::Merge, &format!("{} {head}…", tr("Merge into", "Влить в"))), |ui| {
                    ui.label(RichText::new(tr("Bring a branch's changes into the one you are on:", "Перенести изменения ветки в текущую:")).small().color(pal().text_dim));
                    for b in &others {
                        let ahead = self.tips.get(b).map(|t| t.1).unwrap_or(0);
                        let text = if ahead == 0 { format!("{b}   ({})", tr("nothing new", "ничего нового")) } else { format!("{b}   (+{ahead} {})", tr("versions", "версий")) };
                        if ui.button(text).clicked() {
                            merge_from = Some(b.clone());
                            ui.close();
                        }
                    }
                });
            })
            .response
            .on_disabled_hover_text(if dirty { tr("Save the map first", "Сначала сохраните карту") } else { tr("There is no other branch to merge yet", "Пока нет другой ветки для слияния") });
            ui.menu_button(tr("More", "Ещё"), |ui| {
                if ui.button(icons::labelled(Icon::Edit, &format!("{} «{head}»…", tr("Rename", "Переименовать")))).clicked() {
                    self.form = Some(BranchForm::Rename { name: head.clone() });
                    ui.close();
                }
                ui.menu_button(icons::labelled(Icon::Delete, tr("Delete a branch", "Удалить ветку")), |ui| {
                    if others.is_empty() {
                        ui.label(RichText::new(tr("Only the branch you are on: it cannot be deleted", "Только текущая ветка: её нельзя удалить")).small().color(pal().text_dim));
                    }
                    for b in &others {
                        if ui.button(b).clicked() {
                            self.confirm_delete = Some(b.clone());
                            ui.close();
                        }
                    }
                });
                ui.separator();
                ui.menu_button(icons::labelled(Icon::Share, tr("Send a branch as a proposal", "Отправить ветку как предложение")), |ui| {
                    ui.label(RichText::new(tr("Its changes, as one file someone else can open in their copy of the map", "Её изменения одним файлом, который другой человек откроет в своей копии карты")).small().color(pal().text_dim));
                    for b in self.refs.branches.keys() {
                        if ui.button(b).clicked() {
                            send_from = Some(b.clone());
                            ui.close();
                        }
                    }
                });
                if ui.button(icons::labelled(Icon::Import, tr("Open a proposal…", "Открыть предложение…"))).clicked() {
                    open_proposal = true;
                    ui.close();
                }
            });
        });
        self.branch_form(ui, ed, repo, dirty, actions);
        if let Some(b) = self.confirm_delete.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} «{b}»? {}", tr("Delete the branch", "Удалить ветку"), tr("Its versions that no other branch has are no longer shown.", "Её версии, которых нет в других ветках, больше не будут показаны."))).color(pal().warn));
                if ui.button(icons::labelled(Icon::Delete, tr("Delete", "Удалить"))).clicked() {
                    match repo.delete_branch(&b) {
                        Ok(()) => ed.toast(format!("{} {b}", tr("Branch deleted:", "Ветка удалена:"))),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                    self.confirm_delete = None;
                    self.stale = true;
                }
                if ui.button(tr("Cancel", "Отмена")).clicked() {
                    self.confirm_delete = None;
                }
            });
        }
        if let Some(b) = switch_to {
            match repo.switch(&b, &self.author()) {
                Ok(()) => {
                    ed.toast(format!("{} {b}", tr("Now on branch", "Теперь на ветке")));
                    self.reopen(actions);
                }
                Err(e) => self.failed(ed, tr("Could not switch", "Не удалось переключиться"), e),
            }
        }
        if let Some(b) = merge_from {
            if let Some(c) = self.refs.branches.get(&b).and_then(|id| repo.commit(id)) {
                self.preview_merge(ed, repo, c);
            }
        }
        if let Some(b) = send_from {
            self.branch = b;
            self.send_proposal(ed, repo);
            self.branch = head.clone();
        }
        if open_proposal {
            self.open_proposal(ed, repo);
        }
    }

    /// The form under the branch bar: a new branch's name (and whether to go onto it), or the
    /// current branch's new name.
    fn branch_form(&mut self, ui: &mut egui::Ui, ed: &mut Editor, repo: &Repo, dirty: bool, actions: &mut Vec<Action>) {
        let Some(form) = self.form.as_mut() else { return };
        let mut close = false;
        let mut submit = false;
        egui::Frame::group(ui.style()).show(ui, |ui| match form {
            BranchForm::New { name, from_label, switch, .. } => {
                ui.label(RichText::new(format!("{} {from_label}", tr("New branch, starting from", "Новая ветка, начиная с"))).strong());
                let r = ui.add(egui::TextEdit::singleline(name).hint_text(tr("its name, e.g. new-district", "её имя, например new-district")).desired_width(240.0));
                r.request_focus();
                ui.add_enabled(!dirty, egui::Checkbox::new(switch, tr("Switch to it now (your changes go on it)", "Сразу перейти на неё (изменения пойдут в неё)"))).on_disabled_hover_text(tr("Save the map first", "Сначала сохраните карту"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty() && !self.refs.branches.contains_key(name.trim());
                    if ui.add_enabled(ok, egui::Button::new(icons::labelled(Icon::Add, tr("Create", "Создать")))).on_disabled_hover_text(tr("Type a name no other branch has", "Введите имя, которого нет у других веток")).clicked() || (ok && enter) {
                        submit = true;
                    }
                    if ui.button(tr("Cancel", "Отмена")).clicked() {
                        close = true;
                    }
                });
            }
            BranchForm::Rename { name } => {
                ui.label(RichText::new(format!("{} «{}»", tr("Rename the branch", "Переименовать ветку"), self.refs.head)).strong());
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                r.request_focus();
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty() && name.trim() != self.refs.head && !self.refs.branches.contains_key(name.trim());
                    if ui.add_enabled(ok, egui::Button::new(icons::labelled(Icon::Edit, tr("Rename", "Переименовать")))).clicked() || (ok && enter) {
                        submit = true;
                    }
                    if ui.button(tr("Cancel", "Отмена")).clicked() {
                        close = true;
                    }
                });
            }
        });
        let done = submit.then(|| form.clone());
        match done {
            Some(BranchForm::New { name, from, switch, .. }) => {
                let name = name.trim().to_string();
                let r = repo.create_branch(&name, &from).and_then(|_| if switch && !dirty { repo.switch(&name, &self.author()) } else { Ok(()) });
                match r {
                    Ok(()) if switch && !dirty => {
                        ed.toast(format!("{} {name}", tr("Branch created; now on", "Ветка создана; теперь на")));
                        self.reopen(actions);
                    }
                    Ok(()) => {
                        ed.toast(format!("{} {name}", tr("Branch created:", "Ветка создана:")));
                        self.stale = true;
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
                self.form = None;
            }
            Some(BranchForm::Rename { name }) => {
                match repo.rename_branch(&self.refs.head, &name) {
                    Ok(()) => self.stale = true,
                    Err(e) => self.error = Some(e.to_string()),
                }
                self.form = None;
            }
            None if close => self.form = None,
            None => {}
        }
    }

    fn timeline_list(&mut self, ui: &mut egui::Ui) {
        let mut tips: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (b, id) in &self.refs.branches {
            tips.entry(id.as_str()).or_default().push(b.as_str());
        }
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("vcs timeline").max_height(ui.available_height() * 0.45).auto_shrink([false, true]).show(ui, |ui| {
            if self.timeline.is_empty() {
                ui.label(RichText::new(tr("No versions yet: one is kept every time the map is saved.", "Версий пока нет: версия сохраняется при каждом сохранении карты.")).color(pal().text_dim));
            }
            for c in &self.timeline {
                ui.horizontal(|ui| {
                    let mut job = egui::text::LayoutJob::default();
                    let f = |color: Color32| egui::TextFormat { color, ..Default::default() };
                    if c.parents.len() > 1 {
                        job.append(&Icon::Merge.ch().to_string(), 0.0, egui::TextFormat { font_id: Icon::font(13.0), color: pal().info, ..Default::default() });
                        job.append(" ", 0.0, f(pal().text_dim));
                    }
                    for b in tips.get(c.id.as_str()).into_iter().flatten() {
                        let color = if *b == self.refs.head { pal().ok } else { pal().accent };
                        job.append(&format!("[{b}] "), 0.0, f(color));
                    }
                    job.append(&short(c), 0.0, f(ui.visuals().text_color()));
                    job.append(&format!("   {} · {}", c.author, ago(c.time)), 0.0, f(pal().text_dim));
                    let on = self.selected.contains(&c.id);
                    if ui.selectable_label(on, job).on_hover_text(format!("{}\n{} · {} · {}", c.message, c.branch, date(c.time), &c.id[..8.min(c.id.len())])).clicked() {
                        clicked = Some((c.id.clone(), ui.input(|i| i.modifiers.command || i.modifiers.shift)));
                    }
                });
            }
        });
        if let Some((id, add)) = clicked {
            if add && !self.selected.contains(&id) {
                self.selected.push(id);
                if self.selected.len() > 2 {
                    self.selected.remove(0);
                }
            } else if add {
                self.selected.retain(|x| *x != id);
            } else {
                self.selected = vec![id];
            }
            self.edit = None;
            self.start_diff(false);
        }
    }

    fn details(&mut self, ui: &mut egui::Ui, ed: &mut Editor, repo: &Repo, dirty: bool, actions: &mut Vec<Action>) {
        if self.selected.is_empty() {
            ui.label(RichText::new(tr("Click a version to see what it changed; Ctrl+click a second one to compare the two.", "Кликните версию, чтобы увидеть её изменения; Ctrl+клик по второй: сравнить две.")).color(pal().text_dim));
            return;
        }
        if let [one] = self.selected.as_slice() {
            let Some(c) = repo.commit(one) else { return };
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} · {} · {}", c.author, date(c.time), c.branch)).color(pal().text_dim));
            });
            match &mut self.edit {
                Some((id, text)) if *id == c.id => {
                    ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
                    if ui.small_button(tr("Keep the message", "Сохранить описание")).clicked() {
                        if let Err(e) = repo.set_message(&c.id, text) {
                            self.error = Some(e.to_string());
                        }
                        self.edit = None;
                        self.stale = true;
                    }
                }
                _ => {
                    ui.label(&c.message);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(icons::labelled(Icon::Edit, tr("Edit the message", "Изменить описание"))).clicked() {
                    self.edit = Some((c.id.clone(), c.message.clone()));
                }
                if ui.add_enabled(!dirty, egui::Button::new(icons::labelled(Icon::Undo, tr("Restore this version", "Вернуть эту версию"))).small()).on_hover_text(tr("The map as it was then, kept as a new version: nothing after it is lost", "Карта, какой она была тогда, станет новой версией: ничего после неё не теряется")).on_disabled_hover_text(tr("Save the map first", "Сначала сохраните карту")).clicked() {
                    match repo.restore(&c.id, &self.author()) {
                        Ok(_) => {
                            ed.toast(tr("The map is back as it was in that version", "Карта возвращена к той версии"));
                            self.reopen(actions);
                        }
                        Err(e) => self.failed(ed, tr("Could not restore", "Не удалось вернуть"), e),
                    }
                }
                if ui.add(egui::Button::new(icons::labelled(Icon::Split, tr("New branch from here", "Новая ветка отсюда"))).small()).on_hover_text(tr("A new branch that starts from this version", "Новая ветка, которая начинается с этой версии")).clicked() {
                    self.form = Some(BranchForm::New { name: String::new(), from: c.id.clone(), from_label: short(&c), switch: true });
                }
                if ui.small_button(tr("Compare with the map as saved", "Сравнить с сохранённой картой")).clicked() {
                    self.start_diff(true);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.overlay, tr("Mark the changes on the map", "Показать изменения на карте"));
            if self.diff_running {
                ui.spinner();
            }
        });
        let Some((_, d)) = &self.diff else { return };
        if d.is_empty() {
            ui.label(RichText::new(tr("Nothing changed.", "Ничего не изменилось.")).color(pal().text_dim));
            return;
        }
        let count = |k: Kind| d.items.iter().filter(|i| i.kind == k).count();
        ui.label(format!(
            "{} {} · {} {} · {} {} · {} {} · {} {}",
            tr("added", "добавлено"),
            count(Kind::Added),
            tr("removed", "удалено"),
            count(Kind::Removed),
            tr("moved", "сдвинуто"),
            count(Kind::Moved),
            tr("changed", "изменено"),
            count(Kind::Changed),
            tr("tiles with ground changes", "тайлов с изменённой землёй"),
            d.ground.len()
        ));
        let mut go = None;
        egui::ScrollArea::vertical().id_salt("vcs diff").auto_shrink([false, true]).max_height(ui.available_height() - 60.0).show(ui, |ui| {
            for f in &d.files {
                ui.label(format!("{}  {}: {}", f.rel, f.about, f.kind.label()));
            }
            for k in &d.ground {
                if ui.add(egui::Label::new(format!("{} {} {}: {}", tr("tile", "тайл"), k.0, k.1, tr("terrain, painting or water", "рельеф, раскраска или вода"))).sense(egui::Sense::click())).on_hover_text(tr("Click to fly there", "Клик: перелететь туда")).clicked() {
                    go = Some((crate::vcs::diff::world(*k, DVec2::splat(crate::doc::tile_size() / 2.0)), None));
                }
            }
            for it in d.items.iter().take(2000) {
                let what = match it.what {
                    What::Object => tr("object", "объект"),
                    What::Spline => tr("spline", "сплайн"),
                    What::Row => tr("row of objects", "ряд объектов"),
                };
                let text = RichText::new(format!("{} {what} {} {}", it.kind.label(), it.id, it.file)).color(kind_color(it.kind));
                if ui.add(egui::Label::new(text).sense(egui::Sense::click()).truncate()).on_hover_text(tr("Click to fly there", "Клик: перелететь туда")).clicked() {
                    go = Some((it.at, Some((it.tile, it.what, it.id))));
                }
            }
        });
        if let Some((at, sel)) = go {
            actions.push(Action::LookAt(at));
            if let (Some((k, w, id)), Some(doc)) = (sel, ed.doc.as_ref()) {
                if let Some(s) = sel_of(doc, k, w, id) {
                    ed.select(Some(s));
                }
            }
        }
    }

    /// Who added the selected object or spline, and who changed it last.
    fn blame_line(&mut self, ui: &mut egui::Ui, ed: &mut Editor, repo: &Repo) {
        let Some(sel) = ed.selected else { return };
        let (Some(doc), Some(head)) = (ed.doc.as_ref(), self.refs.branches.get(&self.refs.head)) else { return };
        let (k, what, id) = match sel {
            Sel::Object(k, id) => (k, What::Object, id),
            Sel::Spline(k, id) => (k, What::Spline, id),
            Sel::Attached(k, id) => (k, What::Row, id),
        };
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(format!("{} {id}", tr("Selected:", "Выбрано:")));
            if ui.small_button(icons::labelled(Icon::Search, tr("Who changed it?", "Кто изменял?"))).clicked() {
                let rel = crate::doc::save::file_of(doc, k).replace('\\', "/").to_lowercase();
                self.blame = Some((sel, vcs::blame::blame(repo, head, &rel, what, id).map_err(|e| e.to_string())));
            }
        });
        match &self.blame {
            Some((s, Ok(b))) if *s == sel => {
                let line = |c: &Option<Commit>| c.as_ref().map(|c| format!("{}: {}, {}", short(c), c.author, date(c.time))).unwrap_or_else(|| tr("not in the history", "нет в истории").to_string());
                ui.label(format!("{} {}", tr("Added:", "Добавлен:"), line(&b.added)));
                ui.label(format!("{} {}", tr("Last changed:", "Последнее изменение:"), line(&b.changed)));
            }
            Some((s, Err(e))) if *s == sel => {
                ui.label(RichText::new(e).color(pal().error));
            }
            _ => {}
        }
    }

    fn preview_merge(&mut self, ed: &mut Editor, repo: &Repo, theirs: Commit) {
        let Some(mine) = repo.head() else { return };
        let base = repo.merge_base(&mine.id, &theirs.id).and_then(|b| repo.commit(&b)).map(|b| b.files).unwrap_or_default();
        match vcs::merge::merge(repo, &base, &mine.files, &theirs.files, &BTreeMap::new()) {
            Ok(m) if m.parts.is_empty() => ed.toast(tr("Nothing to merge: the current branch has it all", "Нечего вливать: в текущей ветке это уже есть")),
            Ok(m) => self.merge = Some(MergeView { theirs, parts: m.parts, choice: BTreeMap::new(), renumbered: m.renumbered.len() }),
            Err(e) => self.failed(ed, tr("Could not merge", "Не удалось слить"), e),
        }
    }

    fn merge_window(&mut self, ctx: &egui::Context, ed: &mut Editor, actions: &mut Vec<Action>) {
        let Some(mv) = self.merge.as_mut() else { return };
        let mut open = true;
        let mut apply = false;
        let mut go = None;
        let title = format!("{} «{}»", tr("Merge", "Слияние"), mv.theirs.branch);
        egui::Window::new(icons::labelled(Icon::Merge, &title)).id(egui::Id::new("map merge")).open(&mut open).default_size([520.0, 480.0]).resizable(true).show(ctx, |ui| {
            let conflicts = mv.parts.iter().filter(|p| p.conflict).count();
            ui.label(RichText::new(tr("Ticked: taken from the branch merged in. A conflict (changed on both sides) keeps yours unless you choose theirs.", "Отмечено: берётся из вливаемой ветки. Конфликт (изменено с обеих сторон) оставляет ваше, если не выбрать их вариант.")).small().color(pal().text_dim));
            if conflicts > 0 {
                ui.label(RichText::new(format!("{} {conflicts}", tr("Conflicts:", "Конфликтов:"))).color(pal().warn));
            }
            if mv.renumbered > 0 {
                ui.label(format!("{} {}", tr("New objects and splines on both sides took the same IDCodes; theirs get new ones:", "Новые объекты и сплайны с обеих сторон получили одинаковые IDCode; их объекты получат новые:"), mv.renumbered));
            }
            ui.horizontal(|ui| {
                if ui.small_button(tr("Take all of theirs", "Взять всё их")).clicked() {
                    mv.choice = mv.parts.iter().map(|p| (p.key.clone(), Side::Theirs)).collect();
                }
                if ui.small_button(tr("Keep all of mine", "Оставить всё моё")).clicked() {
                    mv.choice = mv.parts.iter().map(|p| (p.key.clone(), Side::Mine)).collect();
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height(ui.available_height() - 40.0).show(ui, |ui| {
                for p in mv.parts.iter().filter(|p| p.conflict).chain(mv.parts.iter().filter(|p| !p.conflict)) {
                    let side = mv.choice.get(&p.key).copied().unwrap_or(if p.conflict { Side::Mine } else { Side::Theirs });
                    ui.horizontal(|ui| {
                        if p.conflict {
                            ui.label(Icon::Warning.text(14.0).color(pal().warn));
                            let mut s = side;
                            ui.radio_value(&mut s, Side::Mine, tr("mine", "моё"));
                            ui.radio_value(&mut s, Side::Theirs, tr("theirs", "их"));
                            mv.choice.insert(p.key.clone(), s);
                        } else {
                            let mut take = side == Side::Theirs;
                            if ui.checkbox(&mut take, "").changed() {
                                mv.choice.insert(p.key.clone(), if take { Side::Theirs } else { Side::Mine });
                            }
                        }
                        let r = ui.add(egui::Label::new(&p.label).sense(egui::Sense::click()).truncate());
                        if let (Some(at), true) = (p.at, r.clicked()) {
                            go = Some(at);
                        }
                    });
                }
            });
            ui.separator();
            apply = ui.button(icons::labelled(Icon::Merge, tr("Merge", "Слить"))).clicked();
        });
        if let Some(at) = go {
            actions.push(Action::LookAt(at));
        }
        if apply {
            let Some(mv) = self.merge.take() else { return };
            let Some(repo) = self.repo.clone() else { return };
            if ed.doc.as_ref().is_some_and(|d| d.is_dirty()) {
                ed.error(tr("The map has unsaved changes: save it before merging.", "На карте есть несохранённые изменения: сохраните её перед слиянием."));
                self.merge = Some(mv);
                return;
            }
            match repo.merge_into_head(&mv.theirs.id, &mv.choice, &self.author()) {
                Ok(_) => {
                    ed.toast(tr("Merged", "Слито"));
                    self.reopen(actions);
                }
                Err(e) => self.failed(ed, tr("Could not merge", "Не удалось слить"), e),
            }
        } else if !open {
            self.merge = None;
        }
    }

    fn send_proposal(&mut self, ed: &mut Editor, repo: &Repo) {
        let Some(tip) = self.refs.branches.get(&self.branch).cloned() else { return };
        let head = self.refs.branches.get(&self.refs.head).cloned().unwrap_or_default();
        // (since the version selected, if it is one the branch came through; else since it left the current branch)
        let base = self.selected.first().filter(|s| repo.ancestors(&tip).contains(*s) && **s != tip).cloned().or_else(|| if tip != head { repo.merge_base(&head, &tip) } else { None }).or_else(|| repo.commit(&tip).and_then(|c| c.parents.first().cloned()));
        let Some(base) = base else {
            ed.error(tr("The branch has no changes to send", "В ветке нет изменений для отправки"));
            return;
        };
        let name = format!("{}.{}", self.branch.replace('/', "-"), vcs::patch::EXTENSION);
        let Some(out) = rfd::FileDialog::new().add_filter(tr("openMapper proposal", "Предложение openMapper"), &[vcs::patch::EXTENSION]).set_file_name(name).set_title(tr("Send a proposal", "Отправить предложение")).save_file() else { return };
        match vcs::patch::export(repo, &tip, &base, &out) {
            Ok(n) => ed.toast(format!("{} {} ({n} {})", tr("Proposal saved:", "Предложение сохранено:"), out.display(), tr("files", "файлов"))),
            Err(e) => self.failed(ed, tr("Could not save the proposal", "Не удалось сохранить предложение"), e),
        }
    }

    fn open_proposal(&mut self, ed: &mut Editor, repo: &Repo) {
        let Some(p) = rfd::FileDialog::new().add_filter(tr("openMapper proposal", "Предложение openMapper"), &[vcs::patch::EXTENSION]).set_title(tr("Open a proposal", "Открыть предложение")).pick_file() else { return };
        match vcs::patch::import(repo, &p) {
            Ok(imp) => {
                if !imp.base_known {
                    ed.toast(tr("This map never had the version the proposal was made against: it is compared with the copies the proposal brings", "У этой карты не было версии, от которой сделано предложение: сравнение идёт с копиями из самого предложения"));
                }
                ed.toast(format!("{} {} ({})", tr("Proposal opened as branch", "Предложение открыто как ветка"), imp.branch, imp.manifest.author));
                self.branch = imp.branch;
                self.selected = vec![imp.commit.id];
                self.stale = true;
                self.start_diff(false);
            }
            Err(e) => self.failed(ed, tr("Could not open the proposal", "Не удалось открыть предложение"), e),
        }
    }
}

/// The changes shown in the window, marked over the view: green added, red removed, yellow
/// moved or changed, the tiles whose ground changed outlined.
pub fn paint(ctx: &egui::Context, w: &VcsWindow, ed: &Editor, cam: &crate::camera::Camera, view: egui::Rect) {
    let (true, true, Some((_, d)), Some(doc)) = (w.open, w.overlay, &w.diff, ed.doc.as_ref()) else { return };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("history changes"))).with_clip_rect(view);
    let at = |p: DVec2, up: f64| crate::selection::project(cam, DVec3::new(p.x, p.y, doc.ground(p) + up), view.width(), view.height()).map(|(x, y)| view.min + egui::vec2(x, y));
    let size = crate::doc::tile_size();
    for k in &d.ground {
        let o = crate::doc::tile_origin(*k);
        let corners: Option<Vec<egui::Pos2>> = [(0.0, 0.0), (size, 0.0), (size, size), (0.0, size), (0.0, 0.0)].iter().map(|(x, y)| at(o + DVec2::new(*x, *y), 0.5)).collect();
        if let Some(c) = corners {
            painter.add(egui::Shape::line(c, egui::Stroke::new(2.0, Color32::from_rgb(90, 170, 230))));
        }
    }
    for it in d.items.iter().take(5000) {
        if let Some(p) = at(it.at, 1.0) {
            if view.contains(p) {
                painter.circle(p, 6.0, kind_color(it.kind).gamma_multiply(0.85), egui::Stroke::new(1.5, Color32::BLACK));
            }
        }
    }
}
