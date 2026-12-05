//! Doing what was chosen in the menu. What the app guards itself (the clipboard, the windows,
//! the crossing editor holding the map) goes through an [`Action`]; the rest is the editor's.

use glam::{DVec2, DVec3};

use super::items::{Coords, Do, Target};
use crate::assets::Assets;
use crate::camera::Camera;
use crate::doc::{tile_of, tile_origin, Sel};
use crate::editor::menu_ops::Axis;
use crate::editor::Editor;
use crate::i18n::tr;
use crate::library::Library;
use crate::ui::Action;

/// What a menu entry works on.
pub struct Run<'a> {
    pub ed: &'a mut Editor,
    pub lib: &'a Library,
    pub assets: Option<&'a mut Assets>,
    pub cam: Option<&'a mut Camera>,
    pub actions: &'a mut Vec<Action>,
    /// Text to go to the system clipboard (the drawing puts it there).
    pub clipboard: Option<String>,
}

/// The road type "Copy its profile" remembered for this session (offered first in Road type).
static PROFILE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn copied_profile() -> Option<String> {
    PROFILE.lock().ok().and_then(|p| p.clone())
}

/// MERGE HOOK (presets toolbox): "Save as preset…" for the selection. The preset system is
/// being built on its own branch; at the merge this pushes its "save as preset" action instead.
/// Until then the selection is kept for other maps as a saved group, the nearest thing there is.
fn save_as_preset(actions: &mut Vec<Action>) {
    actions.push(Action::SavedGroups);
}

/// The one thing `t` names (an object or a road), made the selection when it is not in it.
fn the_one(ed: &Editor, t: Target) -> Option<Sel> {
    match t {
        Target::Object(s) => Some(s),
        Target::Spline(k, id) => Some(Sel::Spline(k, id)),
        _ => ed.selected,
    }
}

/// Do `d`; `t` is what was clicked, `at` the ground point.
pub fn run(d: &Do, t: Target, at: Option<DVec3>, r: &mut Run) {
    let ed = &mut *r.ed;
    let lib = r.lib;
    let toast_n = |ed: &mut Editor, what: &str, n: usize| ed.toast(format!("{what} {n}"));
    match d {
        Do::Copy => r.actions.push(Action::Copy),
        Do::Cut => r.actions.push(Action::Cut),
        Do::Paste => r.actions.push(Action::PasteAt(at)),
        Do::Duplicate => r.actions.push(Action::Duplicate),
        Do::Delete => ed.delete_selected(),
        Do::SelectAll => r.actions.push(Action::SelectAll),
        Do::Deselect => ed.select(None),
        Do::GoTo => r.actions.push(Action::FocusSelection),
        Do::Group => ed.group_selection(),
        Do::Ungroup => ed.ungroup_selection(),
        Do::Hide => {
            let n = ed.hide_selected();
            toast_n(ed, tr("Hidden:", "Скрыто:"), n);
        }
        Do::Lock => {
            let n = ed.lock_selected();
            toast_n(ed, tr("Locked:", "Заблокировано:"), n);
        }
        Do::ShowHidden => {
            let n = ed.show_hidden();
            toast_n(ed, tr("Shown again:", "Снова видно:"), n);
        }
        Do::UnlockAll => {
            let n = ed.unlock_all();
            toast_n(ed, tr("Unlocked:", "Разблокировано:"), n);
        }
        Do::AlikeTile | Do::AlikeMap => {
            if let Some(s) = the_one(ed, t) {
                let n = if *d == Do::AlikeTile { ed.select_alike_on_tile(s) } else { ed.select_alike(s) };
                toast_n(ed, tr("Selected:", "Выбрано:"), n);
            }
        }
        Do::Replace(rel) => {
            ed.replace_selected_objects(rel);
            r.actions.push(Action::UsedAsset(rel.clone()));
        }
        Do::LeanGround => ed.lean_objects(true),
        Do::LeanSurface => r.actions.push(Action::LeanToSurface),
        Do::Upright => ed.lean_objects(false),
        Do::AlongRoad => {
            if ed.align_to_roads() == 0 {
                ed.toast(tr("No road within 60 m", "В пределах 60 м нет дороги"));
            }
        }
        Do::ResetRotation => {
            ed.reset_rotation();
        }
        Do::ResetScale => {
            if ed.reset_scale() == 0 {
                ed.toast(tr("It is not scaled", "Он не масштабирован"));
            }
        }
        Do::OntoRoad => {
            if let Err(e) = ed.attach_selected_to_road(lib)
                && !e.is_empty()
            {
                ed.toast(e);
            }
        }
        Do::OffRoad => {
            if let Some(Sel::Attached(k, id)) = the_one(ed, t)
                && let Err(e) = ed.detach_attachment(k, id)
                && !e.is_empty()
            {
                ed.toast(e);
            }
        }
        Do::LevelUnder => ed.level_request = true,
        Do::CrossingEditor => r.actions.push(Action::CrossingPaths),
        Do::Reveal(rel) => r.actions.push(Action::RevealAsset(rel.clone())),
        Do::WholeRoad => {
            if let Some(Sel::Spline(k, id)) = the_one(ed, t) {
                ed.select_chain(k, id);
            }
        }
        Do::Reverse => ed.reverse_selected(),
        Do::SplitHere => {
            if let Some(g) = at {
                ed.cut_road_at(g.truncate());
            }
        }
        Do::JoinNext => {
            if let Target::Spline(k, id) = t {
                ed.join_with_next(k, id);
            }
        }
        Do::JoinPrev => {
            if let Target::Spline(k, id) = t
                && let Some((pk, pid)) = ed.joinable_previous(k, id)
            {
                ed.join_with_next(pk, pid);
            }
        }
        Do::Retype(rel) => ed.retype_splines(rel),
        Do::Straighten => {
            if let Target::Spline(k, id) = t
                && let Err(e) = ed.straighten(k, id)
                && !e.is_empty()
            {
                ed.toast(e);
            }
        }
        Do::EvenSlope => match t {
            Target::Spline(k, id) => {
                let g = ed.doc.as_ref().and_then(|doc| doc.spline(k, id).map(|s| (s, k))).map(|(s, k)| {
                    let c = omsi_geometry::SplineCurve::from_map(s, tile_origin(k));
                    (c.end_point().z - c.point_at(0.0).z) / s.length.max(0.1) * 100.0
                });
                if let Some(g) = g {
                    ed.history.begin(tr("Even slope end to end", "Ровный уклон от начала до конца"));
                    ed.set_spline_end(k, id, false, None, Some(g));
                    ed.set_spline_end(k, id, true, None, Some(g));
                    ed.history.commit();
                }
            }
            _ => ed.even_selected_chain(),
        },
        Do::LayOnGround => ed.lay_selected_on_ground(),
        Do::CompleteTo => ed.complete_to(),
        Do::PolygonFromSplines => r.actions.push(Action::Mesh(crate::ui_mesh::MeshAction::PolygonFromSplines)),
        Do::JunctionHere => {
            if let (Some(a), Some(g)) = (r.assets.as_deref_mut(), at) {
                let (_, made) = ed.auto_junctions_on_map(a, Some((g.truncate(), 25.0)));
                if made == 0 {
                    ed.toast(tr("No roads meet or cross here", "Здесь дороги не встречаются и не пересекаются"));
                } else {
                    toast_n(ed, tr("Junctions made:", "Сделано перекрёстков:"), made);
                }
            }
        }
        Do::BayHere => {
            if let (Some(a), Some(g)) = (r.assets.as_deref_mut(), at) {
                ed.bay_at(a, lib, g);
            }
        }
        Do::SplineEditor(rel) => r.actions.push(Action::SplineEditor(Some(rel.clone()))),
        Do::CopyProfile(rel) => {
            if let Ok(mut p) = PROFILE.lock() {
                *p = Some(rel.clone());
            }
            ed.road_type = Some(rel.clone());
            r.clipboard = Some(rel.clone());
            ed.toast(tr("Profile copied: Road type offers it for other roads", "Профиль скопирован: «Тип дороги» предложит его для других дорог"));
        }
        Do::LineUp => {
            ed.line_up(true);
        }
        Do::SpaceEvenly => {
            ed.line_up(false);
        }
        Do::SameEast | Do::SameNorth => {
            ed.align_selection(if *d == Do::SameEast { Axis::East } else { Axis::North });
        }
        Do::SameHeading => ed.turn_objects(false),
        Do::RandomHeadings => ed.turn_objects(true),
        Do::SavePreset => save_as_preset(r.actions),
        Do::ExportModel => r.actions.push(Action::Mesh(crate::ui_mesh::MeshAction::ExportModel)),
        Do::PlaceHere(rel) => {
            if let Some(g) = at.filter(|_| !rel.is_empty())
                && ed.place_at(lib, rel, g).is_some()
            {
                r.actions.push(Action::UsedAsset(rel.clone()));
            }
        }
        Do::Level(radius) => {
            if let Some(g) = at {
                ed.level_round(g.truncate(), *radius as f64);
            }
        }
        Do::Measure => {
            ed.ruler = Some((at, None));
            ed.ruler_area.clear();
        }
        Do::Pivot => {
            if let (Some(c), Some(g)) = (r.cam.as_deref_mut(), at) {
                c.set_pivot(g);
            }
        }
        Do::EyeHeight(h) => {
            if let (Some(c), Some(g)) = (r.cam.as_deref_mut(), at) {
                eye_above(c, g, *h as f64);
            }
        }
        Do::CopyCoords(how) => {
            if let Some(g) = at {
                r.clipboard = Some(coords_text(*how, g));
                ed.toast(tr("Coordinates copied", "Координаты скопированы"));
            }
        }
        Do::DrawPolygon => r.actions.push(Action::Mesh(crate::ui_mesh::MeshAction::PolygonDraw)),
        Do::AddTile => {
            if let Some(g) = at {
                match ed.add_tile_at(g.truncate()) {
                    Ok(k) => ed.toast(format!("{} {}, {}", tr("Tile added:", "Тайл добавлен:"), k.0, k.1)),
                    Err(e) => ed.error(e),
                }
            }
        }
        Do::TilePick(k) => {
            ed.set_tool(crate::editor::Tool::Tiles);
            ed.pick_tile(*k);
        }
        Do::TileExport(k) => {
            ed.pick_tile(*k);
            r.actions.push(Action::ExportTiles);
        }
        Do::TileRemove(k) => ed.remove_tile_key(*k),
    }
}

/// The camera looking at `p` with its eye `h` metres above it (at least 10° down).
pub fn eye_above(c: &mut Camera, p: DVec3, h: f64) {
    let pitch = c.pitch.clamp(10.0, 89.0);
    c.pitch = pitch;
    c.jump_to(p, (h / pitch.to_radians().sin()).max(1.0));
}

/// A point's coordinates as text.
pub fn coords_text(how: Coords, p: DVec3) -> String {
    match how {
        Coords::Map => format!("{:.2}, {:.2}, {:.2}", p.x, p.y, p.z),
        Coords::Tile => {
            let k = tile_of(p.truncate());
            let o: DVec2 = p.truncate() - tile_origin(k);
            format!("{} {}, {}: {:.2}, {:.2}, {:.2}", tr("tile", "тайл"), k.0, k.1, o.x, o.y, p.z)
        }
    }
}
