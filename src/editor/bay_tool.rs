//! The Roads tool's bus bay tool: over a road it shows the bay where it would go, on the side
//! of the road the cursor is on, its stop centred where the cursor is along the road; a press
//! lays it, all of it one step. The geometry and the road types are [`crate::bay`]'s.

use super::*;
use crate::bay::{self, RoadLine, Section, Side, Sizes};

/// The road types a bay on one road type is made of, written into the content folder.
#[derive(Debug, Clone)]
pub(super) struct BayTypes {
    stretch: String,
    footway: String,
    lane: Option<String>,
    section: Section,
}

/// What a new piece of a bay is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    /// The road over the bay's stretch (shown only: the road's own pieces are retyped).
    Stretch,
    Footway,
    Lane,
    Mark,
}

/// A bay where it would be laid: what the tool shows under the cursor and lays on a press.
#[derive(Debug, Clone)]
pub(super) struct BayPlan {
    road: (TileKey, i64),
    /// Where along the road's chain it starts and ends.
    from: f64,
    to: f64,
    side: Side,
    stretch: String,
    gone_paths: Vec<usize>,
    /// The new splines in world coordinates (`pos` from the map's origin), each part's in order.
    pieces: Vec<(Part, MapSpline)>,
    /// A stop in the bay: where, the way it faces, how long it is.
    stop: Option<(DVec3, f64, f64)>,
    /// The new kerb's line and the bus lane's, drawn over the view.
    lines: Vec<Vec<DVec3>>,
    /// The tiles it changes.
    tiles: Vec<TileKey>,
    /// How wide the footway is.
    footway_w: f64,
}

/// The bay's sizes as the tool's settings give them.
fn sizes(ed: &Editor) -> Sizes {
    let taper_in = ed.pocket_in_m.clamp(5.0, 60.0);
    Sizes { stop: ed.pocket_len.clamp(4.0, 80.0), depth: (ed.pocket_width as f64).clamp(1.5, 6.0), taper_in, taper_out: if ed.pocket_alike { taper_in } else { ed.pocket_out_m.clamp(5.0, 60.0) } }
}

/// A new spline along `g`, beside the road: its heights the road's where it lies beside it,
/// `lift` m higher.
fn beside(file: &str, g: &Seg, road: &RoadLine, mirror: bool, lift: f64, chain_at: f64) -> MapSpline {
    let (end, _) = bay::seg_end(g);
    let (s0, _) = road.project(g.start);
    let (s1, _) = road.project(end);
    let (z0, z1) = (road.point(s0).z + lift, road.point(s1).z + lift);
    // (the road's gradient, over the piece's own length: a piece beside a bend is longer or
    // shorter than the road it runs beside)
    let k = if g.length > 1e-6 { (s1 - s0) / g.length } else { 1.0 };
    MapSpline {
        file: file.to_string(),
        pos: [g.start.x, g.start.y, z0],
        heading: g.heading.rem_euclid(360.0),
        length: g.length,
        radius: g.radius,
        grad_start: road.slope(s0) * 100.0 * k,
        grad_end: road.slope(s1) * 100.0 * k,
        delta_h: Some(z1 - z0),
        is_h: true,
        mirror,
        tex_offset: chain_at,
        map_chain_offset: Some(chain_at),
        ..Default::default()
    }
}

/// Splines along the segments, linked as one chain: their textures run on from `chain_at`.
fn chain_of_segs(file: &str, segs: &[Seg], road: &RoadLine, mirror: bool, lift: f64, chain_at: f64) -> Vec<MapSpline> {
    let mut at = chain_at;
    segs.iter().filter(|g| g.length > 0.02).map(|g| {
        let s = beside(file, g, road, mirror, lift, at);
        at += g.length;
        s
    }).collect()
}

/// Write `text` as `Splines\openMapper\<name>.sli` unless it is there already as it is.
fn write_type(content: &std::path::Path, name: &str, text: &str) -> Result<String, String> {
    let dir = content.join("Splines").join("openMapper");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{name}.sli"));
    let bytes = omsi_cfg::encode_text(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    if std::fs::read(&path).map(|b| b != bytes).unwrap_or(true) {
        crate::hot::own_change();
        crate::doc::safe::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(format!("Splines\\openMapper\\{name}.sli"))
}

impl Editor {
    /// The road types of a bay on `main_rel` on its side `pside` (+1 right of its line as the
    /// type is drawn, -1 left), made once and kept.
    fn bay_types_of(&mut self, assets: &mut Assets, main_rel: &str, pside: f64, depth: f64) -> Result<BayTypes, String> {
        let key = format!("{}|{pside}|{depth:.2}", main_rel.to_lowercase());
        if let Some(r) = self.bay_types.get(&key) {
            return r.clone();
        }
        let r = (|| {
            let content = self.content_dir.clone().ok_or_else(|| tr("There is no content folder to write the bay's road types into", "Нет папки контента, куда записать типы дорог кармана").to_string())?;
            let main = assets.spline_wait(main_rel, 3000).ok_or_else(|| tr("The road type could not be read", "Не удалось прочитать тип дороги").to_string())?;
            let text = omsi_cfg::vfs::read_text(&assets.resolve(main_rel)).map_err(|e| e.to_string())?;
            let t = bay::bay_texts(&text, pside, depth).ok_or_else(|| tr("This side of the road has no kerb and footway to move out: a bay is cut in behind a kerb", "На этой стороне дороги нет бордюра с тротуаром, которые можно отодвинуть: карман делается за бордюром").to_string())?;
            // (the textures the road type names, beside the new types: they are read from there)
            let tex_dir = content.join("Splines").join("openMapper").join("texture");
            std::fs::create_dir_all(&tex_dir).map_err(|e| e.to_string())?;
            for m in &main.materials {
                if let Some(tex) = &m.texture {
                    crate::junction::copy_texture(tex, &tex_dir);
                }
            }
            let stem = crate::omsi_name::ascii_stem(&std::path::Path::new(&main_rel.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
            let side = if pside >= 0.0 { "r" } else { "l" };
            // (no dot but the extension's: OMSI 2 reads no `_3.5m.sli`)
            let stretch = write_type(&content, &format!("{stem}_bay_{side}_{}", format!("{depth:.1}m").replace('.', "_")), &t.stretch)?;
            let footway = write_type(&content, &format!("{stem}_walk_{side}"), &t.footway)?;
            let lane = match t.section.lane {
                Some(l) => {
                    let w = (l.width.max(2.5) * 100.0).round() as i32;
                    Some(write_type(&content, &format!("bay_lane_w{w}_h{}", (l.y * 100.0).round() as i32), &bay::lane_text(l.y, l.width.max(2.5)))?)
                }
                None => None,
            };
            for rel in [&stretch, &footway].into_iter().chain(lane.iter()) {
                assets.spline_wait(rel, 3000).ok_or_else(|| format!("{}: {rel}", tr("A road type of the bay could not be read", "Не удалось прочитать тип дороги кармана")))?;
            }
            Ok(BayTypes { stretch, footway, lane, section: t.section })
        })();
        self.bay_types.insert(key, r.clone());
        r
    }

    /// The bay under the cursor, as the tool shows it (Roads tool, bus bay ticked). While
    /// the cursor only moves, road types not read yet are not waited for (they are next time).
    pub(super) fn plan_bay(&mut self, assets: &mut Assets) {
        self.plan_bay_waiting(assets, false);
    }

    fn plan_bay_waiting(&mut self, assets: &mut Assets, wait: bool) {
        self.bay_plan = None;
        let Some(c) = self.cursor else { return };
        let Some(doc) = self.doc.as_ref() else { return };
        let mut seen: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
        let mut wanted = |f: &str| *seen.entry(f.to_lowercase()).or_insert_with(|| if wait { assets.spline_wait(f, 1000) } else { assets.spline(f) }.map(|m| m.joinable() && !m.is_track() && !m.is_ai_path()).unwrap_or(false));
        let Some((k, id, _)) = crate::pocket::road_near(doc, c.truncate(), 12.0, &mut wanted) else { return };
        let plan = self.bay_plan_at(assets, k, id, c.truncate());
        self.bay_plan = Some(plan);
    }

    fn bay_plan_at(&mut self, assets: &mut Assets, k: TileKey, id: i64, cursor: DVec2) -> Result<BayPlan, String> {
        let doc = self.doc.as_ref().ok_or_else(String::new)?;
        let s = doc.spline(k, id).cloned().ok_or_else(String::new)?;
        if s.file.to_lowercase().contains("_bay_") {
            return Err(tr("There is a bay here already", "Здесь уже есть карман").into());
        }
        let chain = crate::pocket::chain_of(doc, k, id);
        let whole = RoadLine { pieces: chain.iter().filter_map(|(ck, cid, at)| doc.spline(*ck, *cid).map(|p| (*at, omsi_geometry::SplineCurve::from_map(p, tile_origin(*ck))))).collect() };
        let joints: Vec<f64> = chain.iter().map(|c| c.2).chain(std::iter::once(whole.total())).collect();
        let sz = sizes(self);
        let ms = if s.mirror { -1.0 } else { 1.0 };
        // the side: right or left of the roadway's middle (as the road is drawn, mirrored or not)
        let right = self.bay_types_of(assets, &s.file, 1.0, sz.depth);
        let centre = match &right {
            Ok(t) => t.section.centre as f64,
            Err(_) => assets.spline(&s.file).and_then(|m| crate::pocket::extent(&m)).map(|(lo, hi)| (lo + hi) as f64 / 2.0).unwrap_or(0.0),
        };
        let (side, at) = bay::side_of(&whole, cursor, centre * ms);
        let pside = side.sign() * ms;
        let types = if pside > 0.0 { right? } else { self.bay_types_of(assets, &s.file, -1.0, sz.depth)? };
        let doc = self.doc.as_ref().ok_or_else(String::new)?;
        let Some((from, to)) = bay::place(at, whole.total(), &sz, &joints, self.pocket_fit) else {
            return Err(if whole.total() < sz.total() + 2.0 {
                tr("The road is too short here for a bay with a taper at both ends", "Дорога здесь слишком короткая для кармана с переходом с обеих сторон")
            } else {
                tr("Too near the end of the road for the taper at both ends of the bay", "Слишком близко к концу дороги для перехода с обеих сторон кармана")
            }
            .into());
        };
        // (measured against the road near it only: a long road is not looked all along)
        let road = whole.around(from, to, 15.0);
        // (the whole bay on pieces of this road's type, laid the same way)
        for (ck, cid, a) in &chain {
            let Some(p) = doc.spline(*ck, *cid) else { continue };
            if a + p.length > from + 0.01 && *a < to - 0.01 && (!p.file.eq_ignore_ascii_case(&s.file) || p.mirror != s.mirror) {
                return Err(tr("The road changes its type where the bay would be: put the bay where the road is all one type", "Там, где был бы карман, дорога меняет тип: поставьте карман там, где тип один").into());
            }
        }
        let sec = &types.section;
        let edge = sec.edge as f64 * ms;
        let out = edge + side.sign() * sz.depth;
        let kerb = bay::bay_line(&road, from, to, sz.taper_in, sz.taper_out, edge, out).filter(|g| bay::keeps_out(&road, g, edge, out)).ok_or_else(|| tr("The road bends too tightly here for a bay of that size", "Дорога здесь изгибается слишком круто для кармана такого размера").to_string())?;
        let mut pieces: Vec<(Part, MapSpline)> = Vec::new();
        // the road over the stretch, as it will look (shown only)
        for (ck, cid, a) in &chain {
            let Some(p) = doc.spline(*ck, *cid) else { continue };
            let (l0, l1) = ((from - a).max(0.0), (to - a).min(p.length));
            if l1 - l0 < 0.02 {
                continue;
            }
            let c = omsi_geometry::SplineCurve::from_map(p, tile_origin(*ck));
            let q = c.point_at(l0);
            pieces.push((Part::Stretch, MapSpline { file: types.stretch.clone(), pos: [q.x, q.y, q.z], heading: c.heading_at(l0).rem_euclid(360.0), length: l1 - l0, radius: p.radius, grad_start: c.slope_at(l0) * 100.0, grad_end: c.slope_at(l1) * 100.0, delta_h: Some(c.point_at(l1).z - q.z), is_h: true, mirror: p.mirror, tex_offset: p.tex_offset + l0, ..Default::default() }));
        }
        // the footway along the new kerb: its textures run on from the road's where it leaves it
        let tex_at = chain.iter().rev().find(|c| c.2 <= from + 1e-6).and_then(|(ck, cid, a)| doc.spline(*ck, *cid).map(|p| p.tex_offset + from - a)).unwrap_or(from);
        pieces.extend(chain_of_segs(&types.footway, &kerb, &road, s.mirror, 0.0, tex_at).into_iter().map(|p| (Part::Footway, p)));
        let mut lines = vec![bay::samples(&kerb, 1.0).into_iter().map(|p| { let (sa, _) = road.project(p); DVec3::new(p.x, p.y, road.point(sa).z + sec.top as f64) }).collect::<Vec<_>>()];
        // the bus lane: off the road's lane nearest the kerb, through the bay's middle, back on
        // it, the way that lane's traffic goes
        let mut flow = 0.0;
        if let (Some(l), Some(file)) = (sec.lane, &types.lane) {
            let mid = edge + side.sign() * sz.depth / 2.0;
            let segs = bay::bay_line(&road, from, to, sz.taper_in, sz.taper_out, l.x as f64 * ms, mid).ok_or_else(|| tr("The road bends too tightly here for a bay of that size", "Дорога здесь изгибается слишком круто для кармана такого размера").to_string())?;
            // (a mirrored road runs its lanes the other way)
            let against = matches!((l.direction, s.mirror), (1, false) | (0, true));
            let segs = if against { bay::reversed(&segs) } else { segs };
            flow = if against { 180.0 } else { 0.0 };
            lines.push(bay::samples(&segs, 1.0).into_iter().map(|p| { let (sa, _) = road.project(p); DVec3::new(p.x, p.y, road.point(sa).z + l.y as f64 + 0.05) }).collect());
            pieces.extend(chain_of_segs(file, &segs, &road, false, 0.0, 0.0).into_iter().map(|p| (Part::Lane, p)));
        }
        // a dashed line between the lane and the bay, painted as the junction editor paints
        // its lines: a thin spline over the asphalt
        if self.pocket_marks
            && let Some(content) = self.content_dir.clone()
        {
            let paint = crate::mark_spline::Paint { style: crate::mark_spline::PaintStyle::Dashed, width: 0.25, dash: 3.0, gap: 3.0, ..Default::default() };
            let rel = match self.bay_mark.clone() {
                Some(r) => r,
                None => {
                    crate::hot::own_change();
                    let r = paint.write(&content).map_err(|e| e.to_string())?;
                    self.bay_mark = Some(r.clone());
                    r
                }
            };
            // (along the edge itself, the bay's side of it, so the road's own edge line stays seen)
            let segs = road.parallel(from, to, edge + side.sign() * 0.2).unwrap_or_default();
            pieces.extend(chain_of_segs(&rel, &segs, &road, false, sec.road_h as f64 + 0.012, 0.0).into_iter().map(|p| (Part::Mark, p)));
        }
        // a stop on the footway beside the middle of the stop, facing the bay's traffic
        let stop = self.pocket_stop.then(|| {
            let mid = from + sz.taper_in + sz.stop / 2.0;
            let p = road.offset(mid, out + side.sign() * 1.0);
            (DVec3::new(p.x, p.y, road.point(mid).z + sec.top as f64), (road.heading(mid) + flow).rem_euclid(360.0), sz.stop)
        });
        let doc = self.doc.as_ref().ok_or_else(String::new)?;
        let mut tiles: Vec<TileKey> = chain.iter().map(|c| c.0).collect();
        tiles.extend(pieces.iter().filter(|p| p.0 != Part::Stretch).map(|(_, p)| tile_of(DVec2::new(p.pos[0], p.pos[1]))));
        tiles.extend(stop.iter().map(|s| tile_of(s.0.truncate())));
        tiles.sort();
        tiles.dedup();
        if tiles.iter().any(|t| !doc.tiles.contains_key(t)) {
            return Err(tr("The bay would reach off the map's tiles", "Карман вышел бы за плитки карты").into());
        }
        Ok(BayPlan { road: (k, id), from, to, side, stretch: types.stretch.clone(), gone_paths: sec.gone_paths.clone(), pieces, stop, lines, tiles, footway_w: sec.footway as f64 })
    }

    /// A press with the bus bay tool: the bay shown under the cursor is laid, in one step.
    pub fn bay_click(&mut self, assets: &mut Assets, lib: &Library) {
        // (planned again: the map may have changed since the cursor last moved)
        self.plan_bay_waiting(assets, true);
        let plan = match self.bay_plan.take() {
            Some(Ok(p)) => p,
            Some(Err(e)) => {
                if !e.is_empty() {
                    self.error(e);
                }
                return;
            }
            None => {
                self.toast(tr("Point at a road, on the side the bay is to be", "Наведите на дорогу, с той стороны, где нужен карман"));
                return;
            }
        };
        let stop_file = plan.stop.and_then(|_| self.object_type.clone().filter(|t| lib.find(t).map(|a| a.is_bus_stop).unwrap_or(false)).or_else(|| lib.find("Sceneryobjects\\Generic\\bus_stop.sco").map(|a| a.rel.clone())).or_else(|| lib.assets.iter().find(|a| a.is_bus_stop).map(|a| a.rel.clone())));
        let Some(doc) = self.doc.as_mut() else { return };
        self.history.begin(tr("Bus bay", "Автобусный карман"));
        for k in &plan.tiles {
            self.history.touch_tile(doc, *k);
        }
        self.history.touch_global(doc);
        match lay(doc, &plan) {
            // (the bay's road and footway selected: what was laid is seen)
            Ok(laid) => {
                let mut note = None;
                if let Some((pos, heading, length)) = plan.stop {
                    match &stop_file {
                        Some(file) => add_stop(doc, file, pos, heading, length, self.stop_kind),
                        None => note = Some(tr("No bus stop in the catalogue: the bay is laid without one", "В каталоге нет остановки: карман сделан без неё")),
                    }
                }
                if self.auto_terrain && self.follow_ground {
                    let curves: Vec<omsi_geometry::SplineCurve> = plan.pieces.iter().filter(|p| p.0 == Part::Footway).map(|(_, p)| omsi_geometry::SplineCurve::from_map(p, DVec2::ZERO)).collect();
                    // (the ground under the moved footway: as high as the road beside it)
                    if !curves.is_empty() {
                        conform_ground(doc, &curves, plan.footway_w);
                    }
                }
                self.history.commit();
                self.set_selection(laid.into_iter().map(|(k, id)| Sel::Spline(k, id)).collect());
                match note {
                    Some(n) => self.error(n),
                    None => self.toast(match plan.side {
                        Side::Right => tr("Bus bay laid on the right of the road", "Автобусный карман сделан справа от дороги"),
                        Side::Left => tr("Bus bay laid on the left of the road", "Автобусный карман сделан слева от дороги"),
                    }),
                }
            }
            Err(e) => {
                if let Some(d) = self.doc.as_mut() {
                    self.history.rollback(d);
                }
                self.error(e);
            }
        }
    }

    /// The bay under the cursor over the view: its road and footway as they will be, the
    /// new kerb's line and the bus lane's.
    pub(super) fn bay_extras(&self, x: &mut FrameExtras, cam: &crate::camera::Camera, w: f32) {
        let Some(plan) = &self.bay_plan else { return };
        match plan {
            Ok(p) => {
                for (part, s) in &p.pieces {
                    if *part == Part::Lane {
                        continue;
                    }
                    let mut s = s.clone();
                    s.pos[2] += 0.02;
                    x.ghost_splines.push((s.file.clone(), s, [0.35, 0.85, 0.45, 0.45]));
                }
                for (i, l) in p.lines.iter().enumerate() {
                    let color = if i == 0 { [1.0, 1.0, 1.0, 0.85] } else { [1.0, 0.78, 0.2, 0.9] };
                    for s in l.windows(2) {
                        line(&mut x.overlay, cam, s[0] + DVec3::Z * 0.1, s[1] + DVec3::Z * 0.1, w * 0.5, color);
                    }
                }
            }
            Err(e) if !e.is_empty() => {
                if let Some(c) = self.cursor {
                    disc(&mut x.overlay, cam, c, w * 3.0, [1.0, 0.3, 0.3, 0.9]);
                }
            }
            Err(_) => {}
        }
    }

    /// Why no bay can go where the cursor is (shown beside the tool's settings).
    pub fn bay_problem(&self) -> Option<&str> {
        match &self.bay_plan {
            Some(Err(e)) if !e.is_empty() => Some(e),
            _ => None,
        }
    }
}

/// Lay the planned bay: the road cut at its two ends and its stretch retyped, the footway, the
/// bus lane and the marking laid, each its own chain. The stretch's pieces and the footway's.
fn lay(doc: &mut Document, plan: &BayPlan) -> Result<Vec<(TileKey, i64)>, String> {
    let (k, id) = plan.road;
    // (the new footway takes the road's ground alignment: without it OMSI 2 leaves the ground
    // as it was, and where that stood higher than the bay it showed through at the bay's sides)
    let align = doc.spline(k, id).map(|s| (s.terrain_align, s.terrain_align_flag));
    let cut = crate::pocket::cut_out(doc, k, id, plan.from, plan.to).map_err(|e| e.to_string())?;
    // (the cut where it was planned: the new kerb starts and ends there)
    let first = cut.inner[0];
    let (start, _) = crate::pocket::chain_position(doc, first.0, first.1).ok_or_else(String::new)?;
    let len: f64 = cut.inner.iter().filter_map(|(ck, cid)| doc.spline(*ck, *cid).map(|s| s.length)).sum();
    if (start - plan.from).abs() > 0.05 || (start + len - plan.to).abs() > 0.05 {
        return Err(tr("The road could not be cut where the bay starts and ends", "Не удалось разрезать дорогу там, где начинается и кончается карман").into());
    }
    for (ck, cid) in &cut.inner {
        if let Some(t) = doc.tiles.get_mut(ck) {
            if let Some(s) = t.tile.splines.iter_mut().find(|s| s.id == *cid) {
                s.file = plan.stretch.clone();
                s.rules = bay::renumber_rules(&s.rules, &plan.gone_paths);
            }
            t.touch_content();
        }
    }
    let mut made = cut.inner.clone();
    for part in [Part::Footway, Part::Lane, Part::Mark] {
        let mut prev: Option<(TileKey, i64)> = None;
        for (_, p) in plan.pieces.iter().filter(|p| p.0 == part) {
            let key = tile_of(DVec2::new(p.pos[0], p.pos[1]));
            let org = tile_origin(key);
            let new = doc.new_id();
            let mut s = p.clone();
            s.id = new;
            s.pos[0] -= org.x;
            s.pos[1] -= org.y;
            s.prev_id = prev.map(|p| p.1).unwrap_or(0);
            if part == Part::Footway
                && let Some((a, f)) = align
            {
                s.terrain_align = a;
                s.terrain_align_flag = f;
            }
            let t = doc.tiles.get_mut(&key).ok_or_else(|| tr("The bay would reach off the map's tiles", "Карман вышел бы за плитки карты").to_string())?;
            t.tile.splines.push(s);
            t.touch_content();
            if let Some((pk, pid)) = prev
                && let Some(t) = doc.tiles.get_mut(&pk)
            {
                if let Some(q) = t.tile.splines.iter_mut().find(|q| q.id == pid) {
                    q.next_id = new;
                }
                t.touch_content();
            }
            prev = Some((key, new));
            if part == Part::Footway {
                made.push((key, new));
            }
        }
    }
    Ok(made)
}

/// A bus stop object at `pos` (its strings a stop's, named as no stop near by is).
fn add_stop(doc: &mut Document, file: &str, pos: DVec3, heading: f64, length: f64, kind: crate::stops::StopKind) {
    let k = tile_of(pos.truncate());
    let org = tile_origin(k);
    let ground = doc.ground(pos.truncate());
    let name = crate::stops::unique_name(&crate::stops::all(doc), None, tr("New stop", "Новая остановка"), pos.truncate());
    let mut settings = crate::stops::StopSettings::new(&name, kind);
    settings.length = length.clamp(5.0, 150.0);
    let mut extra = crate::stops::StopSettings::new_strings(&name, kind);
    settings.write(&mut extra);
    let id = doc.new_id();
    let up = pos.z - ground;
    let o = MapObject { file: file.to_string(), id, pos: [pos.x - org.x, pos.y - org.y, if up.abs() > 0.05 { up } else { 0.0 }], rot: [heading, 0.0, 0.0], extra, flag: 7, ..Default::default() };
    if let Some(t) = doc.tiles.get_mut(&k) {
        t.tile.objects.push(o);
        t.touch_content();
    }
}
