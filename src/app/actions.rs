//! What the menus, keys and windows ask for, done.

use super::*;

impl App {
    // ------------------------------------------------------------------ actions

    pub(super) fn open_map(&mut self, cfg: &Path) {
        let Some(roots) = &self.roots else { return };
        // (what was open is saved or its changes were dropped; an autosave of an earlier
        // session still offered is not this map's)
        if self.ed.doc.is_some() && self.recover.is_none() {
            crate::doc::autosave::clear(&roots.content);
        }
        // (a big map is read and its tiles made ready for the view here, the window waiting:
        // the log says so if that wait is long enough for the watchdog to write)
        crate::logging::busy("opening the map");
        // (what other programs wrote since is read: openOMSI's listings of folders start afresh)
        omsi_cfg::content_changed();
        // an installation's map that openMapper saved is edited as its copy in the content
        // folder; what OMSI 2's editor changed in the installation's since is offered then
        let copy = crate::doc::sync::copy_of(roots, cfg);
        if copy.is_some() {
            self.ed.toast(tr("Opened openMapper's copy of this map in the content folder (the OMSI 2 folder's own is never written)", "Открыта копия этой карты openMapper в папке контента (карта в папке OMSI 2 не изменяется)"));
        }
        let cfg = copy.as_deref().unwrap_or(cfg);
        let loaded = Document::load(roots, cfg, |_| {});
        match loaded {
            Ok(doc) => {
                self.prefs.push_recent(cfg);
                self.ui.vcs.map_opened(&doc, &self.collab.name);
                self.after_open(doc);
            }
            Err(e) => self.ed.error(format!("{}: {e}", tr("Could not open the map", "Не удалось открыть карту"))),
        }
        crate::logging::busy("");
    }

    /// The camera kept for the map open now, to open it there next time.
    pub(super) fn remember_view(&mut self) {
        if let Some(doc) = &self.ed.doc {
            let c = &self.cam;
            self.prefs.remember_view(&doc.dir, [c.target.x, c.target.y, c.target.z, c.yaw, c.pitch, c.distance]);
        }
    }

    /// Once, the first time a map is opened with this version: load the map 100 tiles at a
    /// time, as OMSI 2's editor does, or all of it (the default).
    pub(super) fn ask_tile_streaming(&mut self) {
        if self.prefs.tile_streaming.is_some() || self.shot.is_some() || std::env::var_os("OPENMAPPER_SHOT").is_some() {
            return;
        }
        let yes = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Info)
            .set_title("openMapper")
            .set_buttons(rfd::MessageButtons::YesNo)
            .set_description(tr(
                "Load a big map 100 tiles at a time, as OMSI 2's own editor does?\n\nOnly the 100 tiles round the camera are kept in graphics memory; the others load as you go there. It keeps very big maps light. You can change it any time in View > Load all tiles at once (off).",
                "Загружать большую карту по 100 тайлов, как в редакторе OMSI 2?\n\nВ графической памяти остаются только 100 тайлов вокруг камеры, остальные загружаются, когда вы туда доходите. Это сильно облегчает очень большие карты. Можно изменить в любой момент: Вид > Загружать все тайлы сразу (выключено).",
            ))
            .show();
        self.prefs.tile_streaming = Some(yes == rfd::MessageDialogResult::Yes);
        self.prefs.save();
    }

    pub(super) fn after_open(&mut self, mut doc: Document) {
        self.remember_view();
        // (scaled copies of a name OMSI 2 does not read, made by an earlier openMapper)
        if let Some(roots) = &self.roots {
            crate::scaled::renew_old_copies(roots, &mut doc);
        }
        // look at the map's middle (or its editor camera)
        let keys: Vec<_> = doc.tiles.keys().copied().collect();
        let mut c = DVec2::ZERO;
        for k in &keys {
            c += tile_origin(*k) + DVec2::splat(tile_size() * 0.5);
        }
        if !keys.is_empty() {
            c /= keys.len() as f64;
        }
        // (the tile nearest the middle: a map may be spread out)
        let near = keys.iter().map(|k| tile_origin(*k) + DVec2::splat(tile_size() * 0.5)).min_by(|a, b| (*a - c).length().total_cmp(&(*b - c).length())).unwrap_or(c);
        let h = doc.ground(near);
        self.cam.jump_to(DVec3::new(near.x, near.y, h), if keys.len() > 4 { 420.0 } else { 300.0 });
        // the map's own editor camera ([mapcam]: tile x, y, x, height, y in the tile, heading,
        // pitch, distance), where OMSI's editor opens it
        let mc = &doc.global.map_cam;
        if mc.len() == 8 {
            let (x, y) = omsi_map::tile_local_to_world(mc[0] as i32, mc[1] as i32, mc[2], mc[4]);
            let p = DVec2::new(x, y);
            if doc.height_at(p).is_some() {
                self.cam.jump_to(DVec3::new(x, y, doc.ground(p)), (mc[7] * 4.0).clamp(150.0, 600.0));
                self.cam.yaw = mc[5];
                self.cam.pitch = 40.0;
            }
        }
        // where it was left last time (not for checks without a person at the screen)
        if let (Some(v), None) = (self.prefs.last_view(&doc.dir), &self.shot) {
            if doc.height_at(DVec2::new(v[0], v[1])).is_some() {
                self.cam.jump_to(DVec3::new(v[0], v[1], v[2]), v[5]);
                self.cam.yaw = v[3];
                self.cam.pitch = v[4];
                self.cam.snap();
            }
        }
        log::info!("camera at ({:.1}, {:.1}, {:.1}), tile size {:.2} m, {} tiles", self.cam.target.x, self.cam.target.y, self.cam.target.z, tile_size(), keys.len());
        if let Some(g) = &mut self.gfx {
            g.renderer.reset_map();
        }
        if let Some(assets) = &mut self.assets {
            assets.set_map_scope(doc.source.as_deref().unwrap_or(&doc.dir), doc._publisher_mounts.clone());
        }
        self.crossing.map_gone();
        self.ed.open(doc);
        self.sync.rebase(self.ed.doc.as_ref());
        self.ed.set_tool(Tool::Select);
        // (the loaded window of tiles starts round where the map opened)
        self.stream_at = None;
        self.stream_set = None;
        self.ask_tile_streaming();
        // OPENMAPPER_CAM=x,y,distance,yaw,pitch (checks without a person at the screen)
        if let Some(v) = std::env::var("OPENMAPPER_CAM").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 5) {
            let h = self.ed.doc.as_ref().map(|d| d.ground(DVec2::new(v[0], v[1]))).unwrap_or(0.0);
            self.cam.jump_to(DVec3::new(v[0], v[1], h), v[2]);
            self.cam.yaw = v[3];
            self.cam.pitch = v[4];
            // (the window of tiles loaded round where the camera now is)
            self.stream_at = None;
            self.stream_set = None;
            self.ask_tile_streaming();
        }
        // OPENMAPPER_SELECT=x,y[,spline|chain]: the object (or the spline starting) nearest there
        // selected (checks of its properties)
        let select = std::env::var("OPENMAPPER_SELECT").unwrap_or_default();
        if let (Some(v), Some(doc)) = (Some(select.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 2), self.ed.doc.as_ref()) {
            let at = DVec2::new(v[0], v[1]);
            let near = |k: crate::doc::TileKey, p: [f64; 3]| (crate::doc::tile_origin(k) + DVec2::new(p[0], p[1]) - at).length();
            let best = if select.ends_with("spline") || select.ends_with("chain") {
                doc.tiles.iter().flat_map(|(k, t)| t.tile.splines.iter().filter(|s| !s.deleted).map(move |s| (Sel::Spline(*k, s.id), near(*k, s.pos)))).min_by(|a, b| a.1.total_cmp(&b.1))
            } else {
                doc.tiles.iter().flat_map(|(k, t)| t.tile.objects.iter().map(move |o| (Sel::Object(*k, o.id), near(*k, o.pos)))).min_by(|a, b| a.1.total_cmp(&b.1))
            };
            if let Some((sel, _)) = best {
                self.ed.select(Some(sel));
                // (`chain`: all the road, as a double click selects it)
                if let (Sel::Spline(k, id), true) = (sel, select.ends_with("chain")) {
                    self.ed.select_chain(k, id);
                }
            }
        }
        // OPENMAPPER_JUNCTION_END=start|end: the first junction piece that fits the road
        // OPENMAPPER_SELECT selected put onto its start or its far end
        if let (Ok(which), Some(Sel::Spline(k, id))) = (std::env::var("OPENMAPPER_JUNCTION_END"), self.ed.selected) {
            while self.lib.scanning {
                self.lib.poll();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let file = self.ed.doc.as_ref().and_then(|d| d.spline(k, id)).map(|s| s.file.clone()).unwrap_or_default();
            let piece = self.lib.junction_pieces(&file).0.first().map(|a| a.rel.clone());
            if let (Some(piece), Some(assets)) = (piece, self.assets.as_mut()) {
                log::info!("junction end: {piece}: {:?}", self.ed.junction_at_end(assets, &self.lib, k, id, which == "end", &piece));
            }
        }
        // OPENMAPPER_SHAPE=<n>,x,y: shape n of `primitives::ALL` put there as an object of its
        // own and selected; OPENMAPPER_EDIT=vertex|edge|face[,all][,<op>]: its mesh edited
        // (`signal` or `lamp` in place of n: a signal head or a street lamp; several split by
        // `;` are all selected, the first in the properties)
        let mut placed = Vec::new();
        for shape in std::env::var("OPENMAPPER_SHAPE").unwrap_or_default().split(';').filter(|s| !s.is_empty()) {
            let made = match shape.split(',').next().unwrap_or("") {
                "signal" => Some(crate::signal_maker::signal_head(&[])),
                "lamp" => Some(crate::signal_maker::street_lamp()),
                n => n.parse::<usize>().ok().and_then(|i| openmapper_mesh::primitives::ALL.get(i).copied()).map(crate::editable::primitive_source),
            };
            let v: Vec<f64> = shape.split(',').skip(1).filter_map(|x| x.trim().parse::<f64>().ok()).collect();
            let (Some(src), true, Some(roots)) = (made, v.len() >= 2, self.roots.clone()) else { continue };
            let rel = crate::editable::new_rel(&roots, "Checks", &crate::editable::safe_name(&src.name));
            if crate::editable::save(&roots, &rel, &src).is_ok() {
                let at = DVec2::new(v[0], v[1]);
                let z = self.ed.doc.as_ref().map(|d| d.ground(at)).unwrap_or(0.0) + v.get(2).copied().unwrap_or(0.0);
                placed.extend(self.add_map_object_at(&rel, DVec3::new(at.x, at.y, z)));
            }
        }
        if !placed.is_empty() {
            self.ed.set_selection(placed);
        }
        // OPENMAPPER_MESHOP=union|difference|intersection|slice|join|separate: done to the
        // selection (after OPENMAPPER_SHAPE)
        if let (Ok(op), Some(roots)) = (std::env::var("OPENMAPPER_MESHOP"), self.roots.clone()) {
            use crate::meshops::Bool;
            let r = match op.as_str() {
                "join" => crate::meshops::join(&mut self.ed, &roots, &self.lib).map(|_| ()),
                "separate" => self.ed.selected.map(|s| crate::meshops::separate_parts(&mut self.ed, &roots, &self.lib, s).map(|_| ())).unwrap_or(Ok(())),
                o => {
                    let b = match o {
                        "union" => Bool::Union,
                        "intersection" => Bool::Intersection,
                        "slice" => Bool::Slice,
                        _ => Bool::Difference,
                    };
                    crate::meshops::boolean(&mut self.ed, &roots, &self.lib, b, false).map(|_| ())
                }
            };
            if let Err(e) = r {
                log::warn!("mesh op {op}: {e}");
            }
        }
        self.hook_edit = std::env::var("OPENMAPPER_EDIT").ok();
        // OPENMAPPER_UV=1: the UV editor open (on what OPENMAPPER_SHAPE and OPENMAPPER_EDIT made)
        if std::env::var_os("OPENMAPPER_UV").is_some() {
            self.ui.uv_open = true;
        }
        // OPENMAPPER_ASSETS=1: the assets panel open
        if std::env::var_os("OPENMAPPER_ASSETS").is_some() {
            self.ui.assets.open = true;
        }
        // OPENMAPPER_XFORM=move|rotate|scale: the Select tool's handles shown on the selection
        if let Ok(x) = std::env::var("OPENMAPPER_XFORM") {
            use crate::editor::Xform;
            self.ed.xform = match x.as_str() {
                "move" => Xform::Move,
                "rotate" => Xform::Rotate,
                "scale" => Xform::Scale,
                _ => Xform::Select,
            };
            if let (Some(Sel::Object(k, id)), Some(doc)) = (self.ed.selected, self.ed.doc.as_ref()) {
                if let Some(o) = doc.object(k, id) {
                    let org = crate::doc::tile_origin(k);
                    log::info!("selected {} at ({:.1}, {:.1})", o.file, org.x + o.pos[0], org.y + o.pos[1]);
                }
            }
        }
        // OPENMAPPER_JOIN_NEXT=<n>: the spline OPENMAPPER_SELECT selected joined with the next
        // piece n times; OPENMAPPER_CUT=x,y: the road there cut in two
        if let Some(n) = std::env::var("OPENMAPPER_JOIN_NEXT").ok().and_then(|v| v.parse::<usize>().ok()) {
            if let Some(Sel::Spline(k, id)) = self.ed.selected {
                for _ in 0..n {
                    self.ed.join_with_next(k, id);
                }
            }
        }
        if let Some(v) = std::env::var("OPENMAPPER_CUT").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 2) {
            self.ed.cut_road_at(DVec2::new(v[0], v[1]));
        }
        // OPENMAPPER_PAINT_ALONG=<layer>,<width>[,under]: that layer painted along what
        // OPENMAPPER_SELECT selected
        if let Ok(a) = std::env::var("OPENMAPPER_PAINT_ALONG") {
            let v: Vec<&str> = a.split(',').collect();
            if let (Some(l), Some(w)) = (v.first().and_then(|x| x.parse().ok()), v.get(1).and_then(|x| x.parse().ok())) {
                // (the catalogue read first: the roads' widths come from it)
                while self.lib.scanning {
                    self.lib.poll();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                self.ed.paint_along = crate::roadpaint::Along { layer: l, width: w, under: v.get(2) == Some(&"under"), ..Default::default() };
                let n = self.ed.paint_along_selected(&self.lib);
                log::info!("painted along: {n} texels");
            }
        }
        // OPENMAPPER_STOP=x,y[,one]: a bus stop placed there with the Game logic tool (on both
        // sides unless `one`)
        if let Some(v) = std::env::var("OPENMAPPER_STOP").ok().map(|a| a.split(',').map(str::to_string).collect::<Vec<_>>()) {
            while self.lib.scanning {
                self.lib.poll();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if let (Some(x), Some(y), Some(assets)) = (v.first().and_then(|x| x.parse::<f64>().ok()), v.get(1).and_then(|y| y.parse::<f64>().ok()), self.assets.as_mut()) {
                self.ed.set_tool(Tool::Logic);
                self.ed.set_logic(crate::editor::LogicMode::Stops);
                self.ed.stop_both_sides = v.get(2).map(|s| s != "one").unwrap_or(true);
                self.ed.object_type = self.lib.assets.iter().find(|a| a.is_bus_stop).map(|a| a.rel.clone());
                let z = self.ed.doc.as_ref().map(|d| d.ground(DVec2::new(x, y))).unwrap_or(0.0);
                // (the roads' models loaded first: their lanes are what it stands by)
                for _ in 0..500 {
                    assets.poll();
                    if self.ed.doc.as_ref().map(|d| crate::lanes::near(d, assets, DVec2::new(x, y), 25.0).0.iter().filter(|l| l.kind == 0).count() >= 2).unwrap_or(true) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                self.ed.cursor_in_view = true;
                self.ed.hover_point(assets, &self.lib, DVec3::new(x, y, z));
                self.ed.left_press(assets, &self.lib, false);
                self.ed.hover_point(assets, &self.lib, DVec3::new(x, y, z));
            }
        }
        // OPENMAPPER_WIRE=<spline>: that wire laid on what OPENMAPPER_SELECT selected
        if let Ok(w) = std::env::var("OPENMAPPER_WIRE") {
            let n = self.ed.wire_along(&w);
            log::info!("wire: {n} pieces");
        }
        // OPENMAPPER_HIDE=trees,objects,splines,technical: those layers hidden
        if let Ok(h) = std::env::var("OPENMAPPER_HIDE") {
            self.ed.show_technical = !h.split(',').any(|x| x.trim() == "technical");
            for (i, name) in ["trees", "objects", "splines"].iter().enumerate() {
                self.ed.hide[i] = h.split(',').any(|x| x.trim() == *name);
            }
        }
        // OPENMAPPER_SETTINGS=1: the map settings open (=calendar: the calendar and place)
        match std::env::var("OPENMAPPER_SETTINGS").as_deref() {
            Ok("calendar") => self.calendar.open = true,
            Ok("signals") => self.signals.open = true,
            Ok("trolley") => self.trolley.open = true,
            // (=kit:<id>: a trolleybus wire kit's window open on it)
            Ok(k) if k.starts_with("kit:") => self.trolley.edit_kit(&k[4..]),
            Ok("chrono") => self.chrono.open = true,
            Ok(_) => self.map_settings.open = true,
            Err(_) => {}
        }
        // OPENMAPPER_GROUPS=1: the groups open
        if std::env::var_os("OPENMAPPER_GROUPS").is_some() {
            self.ui.groups.open = true;
        }
        // OPENMAPPER_VIEWS=<n>: the saved views open (n: view n gone to)
        if let Ok(v) = std::env::var("OPENMAPPER_VIEWS") {
            self.ui.views.open = true;
            self.ui.views.follow(self.ed.doc.as_ref().map(|d| d.dir.as_path()));
            if let Some(n) = v.parse::<usize>().ok().filter(|n| *n > 0) {
                self.ui.views.go(n - 1, &mut self.cam);
                self.cam.snap();
            }
        }
        // OPENMAPPER_CJ=<layout.json>: the complex junction editor open on that drawing
        if let Ok(p) = std::env::var("OPENMAPPER_CJ") {
            if let Some(l) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<crate::cjunction::Layout>(&t).ok()) {
                self.cj.layout = l;
            }
            self.cj.open = true;
            // OPENMAPPER_CJ_LANES=1: with the lanes drawn
            self.cj.show_lanes(std::env::var_os("OPENMAPPER_CJ_LANES").is_some());
            // OPENMAPPER_CJ_PREVIEW=1: on the Preview tab
            self.cj.show_preview(std::env::var_os("OPENMAPPER_CJ_PREVIEW").is_some());
        }
        // OPENMAPPER_MAKER=1: the Road types window open on a new road type in the road maker
        // (`pocket`: with a bus pocket)
        if let Ok(m) = std::env::var("OPENMAPPER_MAKER") {
            self.road_types.open_maker(m == "pocket");
            if m == "marked" {
                self.road_types.mark_maker();
            }
            if m == "canvas" {
                self.road_types.mark_maker();
                self.road_types.mark_canvas_sample();
            }
        }
        // OPENMAPPER_PALETTE=<text>: the command search open with that typed
        if let Ok(q) = std::env::var("OPENMAPPER_PALETTE") {
            self.ui.palette.show_with(&q);
        }
        // OPENMAPPER_MERGE=<global.cfg>[,add]: Tiles from another map open on that map (`add`:
        // all its tiles added beside this one)
        if let Ok(a) = std::env::var("OPENMAPPER_MERGE") {
            let (cfg, add) = a.strip_suffix(",add").map(|c| (c, true)).unwrap_or((&a, false));
            if let Some(r) = &self.roots {
                self.ui.merge.show(install::list_maps(r));
            }
            self.ui.merge.open_on(cfg.into(), &mut self.ed, &self.lib, add);
        }
        // OPENMAPPER_TRACE=<file>[,build]: GPS tracks to trace open with that file loaded (and
        // its first line built into a road of the first road type, after OPENMAPPER_GEO)
        if let Ok(a) = std::env::var("OPENMAPPER_TRACE") {
            let (f, build) = a.strip_suffix(",build").map(|f| (f, true)).unwrap_or((&a, false));
            self.trace.add_file(std::path::Path::new(f));
            self.trace.open = true;
            if build {
                while self.lib.scanning {
                    self.lib.poll();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                if let Some(rt) = self.lib.assets.iter().find(|x| x.category == crate::library::Category::Roads && x.half_width > 3.0).map(|x| x.rel.clone()) {
                    self.trace.build_first(rt);
                }
            }
        }
        // OPENMAPPER_GAMECHECK=1: Check in openOMSI run at the start
        if std::env::var_os("OPENMAPPER_GAMECHECK").is_some() {
            self.game_check();
        }
        // OPENMAPPER_DRIVE=1: the Test drive window open
        if std::env::var_os("OPENMAPPER_DRIVE").is_some() {
            self.drive.button();
        }
        // OPENMAPPER_HISTORY=1: the edit history open
        if std::env::var_os("OPENMAPPER_HISTORY").is_some() {
            self.ui.history_open = true;
        }
        // OPENMAPPER_VCS=1: History and branches open
        if std::env::var_os("OPENMAPPER_VCS").is_some() {
            self.ui.vcs.open = true;
        }
        // OPENMAPPER_LEVEL=1: the ground levelled under what OPENMAPPER_SELECT selected
        if std::env::var_os("OPENMAPPER_LEVEL").is_some() {
            self.ed.level_request = true;
        }
        // OPENMAPPER_MENU=x,y[,gx,gy]: the view's right-click menu open there (window points),
        // as if clicked on the ground at world gx, gy
        if let Some(v) = std::env::var("OPENMAPPER_MENU").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 2 || v.len() == 4) {
            let ground = (v.len() == 4).then(|| glam::DVec3::new(v[2], v[3], 0.0));
            self.ui.view_menu = Some(crate::ui_menu::ViewMenu { at: egui::pos2(v[0] as f32, v[1] as f32), ground });
        }
        // OPENMAPPER_RULER=x0,y0,x1,y1: the ruler laid between those points; OPENMAPPER_GRID=<step>:
        // grid snapping on, the cursor at the camera's target
        if let Some(v) = std::env::var("OPENMAPPER_RULER").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 4) {
            if let Some(doc) = &self.ed.doc {
                let p = |x: f64, y: f64| DVec3::new(x, y, doc.ground(DVec2::new(x, y)));
                self.ed.ruler = Some((Some(p(v[0], v[1])), Some(p(v[2], v[3]))));
            }
        }
        // OPENMAPPER_RULER_AREA=x,y;x,y;…: the ruler's outline through those corners
        if let (Ok(c), Some(doc)) = (std::env::var("OPENMAPPER_RULER_AREA"), &self.ed.doc) {
            let pts: Vec<DVec3> = c.split(';').filter_map(|q| q.split_once(',')).filter_map(|(x, y)| Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?))).map(|(x, y)| DVec3::new(x, y, doc.ground(DVec2::new(x, y)))).collect();
            self.ed.ruler = Some((None, None));
            self.ed.ruler_area = pts;
        }
        if let Some(s) = std::env::var("OPENMAPPER_GRID").ok().and_then(|s| s.parse::<f64>().ok()) {
            self.ed.snap_grid = true;
            self.ed.grid_step = s;
            self.ed.cursor = Some(self.cam.target);
            self.ed.cursor_in_view = true;
        }
        // OPENMAPPER_KNIFE=x,y: the knife on, the cursor there
        if let Some(v) = std::env::var("OPENMAPPER_KNIFE").ok().map(|c| c.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 2) {
            self.ed.toggle_cutting();
            if let Some(doc) = &self.ed.doc {
                self.pinned_cursor = Some(DVec3::new(v[0], v[1], doc.ground(DVec2::new(v[0], v[1]))));
            }
        }
        // OPENMAPPER_OUTLINER=[text]: the Select panel's Objects tab, that searched for
        if let Ok(q) = std::env::var("OPENMAPPER_OUTLINER") {
            self.ui.outliner.show_with(&q);
        }
        // OPENMAPPER_FIND=<text>: Find in map open with that typed
        if let Ok(q) = std::env::var("OPENMAPPER_FIND") {
            self.ui.find.show_with(&q);
        }
        // OPENMAPPER_CHECK=1: the map check open from the start
        if std::env::var_os("OPENMAPPER_CHECK").is_some() {
            self.ui.check.open = true;
            self.ui.check.issues = None;
        }
        // OPENMAPPER_SCRIPTS=1: the Scripts window open from the start
        if let Ok(f) = std::env::var("OPENMAPPER_SCRIPTS") {
            // (a project file to open; OPENMAPPER_SCRIPTS_RUN=1 runs the scripts too, stopping at
            // the line OPENMAPPER_SCRIPTS_BREAK names)
            let file = if f == "1" { String::new() } else { f };
            let line = std::env::var("OPENMAPPER_SCRIPTS_BREAK").ok().and_then(|l| l.parse().ok());
            self.scripts.open_on(&file, std::env::var_os("OPENMAPPER_SCRIPTS_RUN").is_some(), line);
        }
        // OPENMAPPER_TIMETABLE=<line>: the Lines window open on that line (checks without a person at the screen)
        if let Ok(l) = std::env::var("OPENMAPPER_TIMETABLE") {
            self.tt.open_at(&l);
        }
        // OPENMAPPER_GUIDE: Getting started open
        if std::env::var_os("OPENMAPPER_GUIDE").is_some() {
            self.guide.open = true;
        }
        // OPENMAPPER_GROW=<n>: n rings of new tiles round the map (checks of bigger maps)
        if let Some(n) = std::env::var("OPENMAPPER_GROW").ok().and_then(|n| n.parse::<usize>().ok()) {
            for _ in 0..n {
                self.ed.grow_map();
            }
        }
        // OPENMAPPER_GEO=lat,lon[,load][,hide]: placed there, the Satellite and terrain window open
        if let Ok(a) = std::env::var("OPENMAPPER_GEO") {
            self.geo.scripted(&mut self.ed, &self.prefs, &a);
        }
        // OPENMAPPER_OSM=<main type>[;<street type>[;<stop>]]: roads and stops from OpenStreetMap built (after
        // OPENMAPPER_GEO placed the map)
        if let Ok(t) = std::env::var("OPENMAPPER_OSM") {
            // (the catalogue read first: the buildings' models come from it)
            while self.lib.scanning {
                self.lib.poll();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            self.osm.scripted(&self.ed, &self.lib, self.geo.georef(), &t);
        }
        // OPENMAPPER_TRAFFIC=day|groups|lists|depots[,make][,stops|routes]: the Traffic and AI
        // window open on that tab; `make`: a depot file made from the map's lines
        if let Ok(t) = std::env::var("OPENMAPPER_TRAFFIC") {
            let mut parts = t.split(',');
            let tab = parts.next().unwrap_or("");
            let rest: Vec<&str> = parts.collect();
            let make = rest.contains(&"make");
            self.traffic.open_at(tab);
            if let Some(p) = rest.iter().find(|p| **p != "make") {
                self.traffic.depots_part(p);
            }
            if let (true, Some(doc)) = (make, self.ed.doc.as_mut()) {
                let n = crate::ui_hof::make_from_lines(doc);
                log::info!("depot file made from the lines: {} destinations, {} stops, {} routes", n.0, n.1, n.2);
            }
        }
        // OPENMAPPER_TOOL=roads|objects|logic|terrain|paint (checks without a person at the screen)
        match std::env::var("OPENMAPPER_TOOL").as_deref() {
            Ok("roads") => self.ed.set_tool(Tool::Roads),
            Ok("objects") => self.ed.set_tool(Tool::Objects),
            Ok("logic") => self.ed.set_tool(Tool::Logic),
            Ok("terrain") => self.ed.set_tool(Tool::Terrain),
            Ok("paint") => self.ed.set_tool(Tool::Paint),
            _ => {}
        }
        // OPENMAPPER_SEASON=<texture folder>: the view in that season (Winter, WinterSnow, Fall…)
        if let Ok(f) = std::env::var("OPENMAPPER_SEASON") {
            self.set_season(Some(Box::leak(f.into_boxed_str())));
        }
        // OPENMAPPER_DAYTIME=<hour>: the view lit at that hour
        if let Some(h) = std::env::var("OPENMAPPER_DAYTIME").ok().and_then(|h| h.parse::<f32>().ok()) {
            self.ui.daytime = Some(h);
        }
        // OPENMAPPER_HEIGHTMAP=<picture>[,apply]: the Terrain tool with that picture to import
        // (laid on the map at once with `apply`)
        if let Ok(a) = std::env::var("OPENMAPPER_HEIGHTMAP") {
            let (file, apply) = a.strip_suffix(",apply").map(|f| (f, true)).unwrap_or((&a, false));
            self.ed.set_tool(Tool::Terrain);
            self.ui.heightmap.open(&mut self.ed, file.into());
            if apply {
                self.ui.heightmap.apply(&mut self.ed);
            }
        }
        // OPENMAPPER_LAY=1: every road selected and laid on the ground
        if std::env::var_os("OPENMAPPER_LAY").is_some() {
            self.ed.select_all();
            self.ed.lay_selected_on_ground();
        }
        // OPENMAPPER_PLANT=<plant>;x,y;x,y;…[;open]: the plant brush's outline clicked round
        // there and filled (left open with `open`)
        if let Ok(a) = std::env::var("OPENMAPPER_PLANT") {
            let mut parts = a.split(';');
            self.ed.set_tool(Tool::Objects);
            self.ed.plant_brush = true;
            self.ed.plant_area = true;
            self.ed.object_type = parts.next().map(str::to_string);
            let mut open = false;
            for p in parts {
                let v: Vec<f64> = p.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                match v[..] {
                    [x, y] => self.ed.plant_outline.push(DVec2::new(x, y)),
                    _ => open |= p == "open",
                }
            }
            if let (false, Some(assets)) = (open, self.assets.as_mut()) {
                let n = self.ed.finish_plant_outline(assets);
                log::info!("plant outline: {n} planted");
            }
        }
        // OPENMAPPER_PUT=<object>;x,y: one object put there (and selected), for checks of what it looks like
        if let Ok(a) = std::env::var("OPENMAPPER_PUT") {
            let mut parts = a.split(';');
            let rel = parts.next().unwrap_or("").to_string();
            let v: Vec<f64> = parts.next().unwrap_or("").split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if let [x, y] = v[..] {
                let z = self.ed.doc.as_ref().map(|d| d.ground(DVec2::new(x, y))).unwrap_or(0.0);
                let placed = self.add_map_object_at(&rel, DVec3::new(x, y, z));
                if let Some(sel) = placed {
                    self.ed.select(Some(sel));
                }
                log::info!("put: {} placed", placed.is_some());
            }
        }
        // OPENMAPPER_CROSSING=paths|lights: the crossing editor open on the selected object,
        // or on the first crossing of the map's list (checks of the window without a person
        // at the screen)
        if let Ok(page) = std::env::var("OPENMAPPER_CROSSING") {
            if let Some(roots) = self.roots.clone() {
                while self.lib.scanning {
                    self.lib.poll();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                self.crossing.open_page(page.eq_ignore_ascii_case("lights"));
                self.crossing.request(&mut self.ed, &roots, &self.lib);
                if !self.crossing.has_sheet() {
                    self.crossing.open_first_candidate(&mut self.ed, &roots);
                }
                // (`3d`: the paths on the map itself, in 3D - a check of that view)
                if page.eq_ignore_ascii_case("3d") {
                    self.crossing.show_on_map();
                }
                // (`OPENMAPPER_NEARBY`: the nearby-path mode on, a check of it)
                if std::env::var_os("OPENMAPPER_NEARBY").is_some() {
                    self.crossing.set_from_nearby(true);
                }
                // (`OPENMAPPER_COMPLETE`: the complete-to mode on, a check of it)
                if std::env::var_os("OPENMAPPER_COMPLETE").is_some() {
                    self.crossing.set_complete_to(true);
                }
                // (the crossing editor holds the map: the object's own selection is let go, so
                // its gizmo cannot move it while its paths are being edited)
                if self.crossing.open {
                    self.ed.select(None);
                }
                log::info!("crossing editor: {page}, window {}, a crossing: {}, selected {:?}", self.crossing.open, self.crossing.has_sheet(), self.ed.selected);
            }
        }
        // OPENMAPPER_AUTOPAINT=<layer>: the Paint tool's rule by slope and height applied to that layer
        if let Some(layer) = std::env::var("OPENMAPPER_AUTOPAINT").ok().and_then(|l| l.parse::<usize>().ok()) {
            self.ed.set_tool(Tool::Paint);
            self.ed.paint_layer = layer;
            if let Some(doc) = self.ed.doc.as_mut() {
                crate::autopaint::apply(doc, &mut self.ed.history, layer, &self.ui.autopaint);
            }
        }
    }

    pub(super) fn new_map(&mut self, folder: &str, friendly: &str, size: i32, options: &crate::ui_newmap::NewMapOptions) {
        let Some(roots) = &self.roots else { return };
        if self.ed.doc.is_some() && self.recover.is_none() {
            crate::doc::autosave::clear(&roots.content);
        }
        let mut folder = folder.to_string();
        // (a folder of that name may be there already)
        let base = folder.clone();
        let mut i = 2;
        while roots.content.join("maps").join(&folder).exists() || roots.omsi.join("maps").join(&folder).exists() {
            folder = format!("{base} {i}");
            i += 1;
        }
        let mut doc = Document::new_map(roots, &folder, friendly, size);
        if let (Some(g), Some(base)) = (&options.ground, doc.global.ground_textures.first_mut()) {
            base.texture = g.clone();
        }
        let g = &mut doc.global;
        g.description = options.description.trim().to_string();
        g.left_hand_traffic = options.left_hand;
        g.real_rail = options.real_rail;
        g.years = (options.years.0.min(options.years.1), options.years.0.max(options.years.1));
        g.real_year_offset = options.year_offset;
        if !options.money.is_empty() {
            g.money_system = options.money.clone();
        }
        if !options.tickets.is_empty() {
            g.ticket_pack = options.tickets.clone();
        }
        for d in &mut g.traffic_density_road {
            d.1 *= options.traffic;
        }
        for d in &mut g.traffic_density_passenger {
            d.1 *= options.passengers;
        }
        use crate::ui_newmap::Seasons;
        use omsi_map::global::Season;
        g.seasons = match options.seasons {
            Seasons::Summer => Vec::new(),
            // (days from 1 January: spring from March, autumn from mid September, winter from
            // December to February)
            Seasons::Four => vec![Season { kind: 4, start_day: 0, end_day: 59 }, Season { kind: 1, start_day: 59, end_day: 151 }, Season { kind: 2, start_day: 258, end_day: 334 }, Season { kind: 4, start_day: 334, end_day: 366 }],
            Seasons::Mild => vec![Season { kind: 3, start_day: 0, end_day: 59 }, Season { kind: 1, start_day: 59, end_day: 151 }, Season { kind: 2, start_day: 258, end_day: 334 }, Season { kind: 3, start_day: 334, end_day: 366 }],
        };
        if options.height != 0.0 {
            for t in doc.tiles.values_mut() {
                for h in t.terrain.heights.iter_mut() {
                    *h = options.height;
                }
                t.touch_terrain();
            }
        }
        self.after_open(doc);
        self.ed.set_tool(Tool::Roads);
        if options.real_place {
            self.osm.open = true;
            self.ed.toast(tr("Find the place in the window and build from it", "Найдите место в окне и постройте карту по нему"));
        } else {
            self.ed.toast(tr("Your map is ready. Start with a road!", "Карта готова. Начните с дороги!"));
        }
        self.guide.map_made(&self.prefs);
    }

    /// Save the map and pack it into a .zip (`crate::export`) where the user says.
    pub(super) fn export(&mut self) {
        if !self.save() {
            return;
        }
        let (Some(doc), Some(roots)) = (&self.ed.doc, &self.roots) else { return };
        let folder = doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
        let Some(out) = rfd::FileDialog::new().add_filter("zip", &["zip"]).set_file_name(format!("{folder}.zip")).set_title(tr("Export the map for sharing", "Экспорт карты для обмена")).save_file() else { return };
        let planned = crate::export::plan(doc, roots);
        let rights = if planned.rights_available {
            let references = tr("Use dependencies", "Использовать зависимости");
            let rights = tr("I hold the redistribution rights", "У меня есть права на распространение");
            let detail = format!("{}\n\n{}: {}\n{}: {}", planned.warnings.iter().take(8).cloned().collect::<Vec<_>>().join("\n"), tr("Yes", "Да"), references, tr("No", "Нет"), rights);
            match rfd::MessageDialog::new()
                .set_title(tr("Export the map for sharing", "Экспорт карты для обмена"))
                .set_description(&detail)
                .set_level(rfd::MessageLevel::Warning)
                .set_buttons(rfd::MessageButtons::YesNoCancelCustom(references.into(), rights.into(), tr("Cancel", "Отмена").into()))
                .show()
            {
                rfd::MessageDialogResult::No => true,
                rfd::MessageDialogResult::Yes => false,
                rfd::MessageDialogResult::Custom(choice) if choice == rights => true,
                rfd::MessageDialogResult::Custom(choice) if choice == references => false,
                _ => return,
            }
        } else { false };
        let result = if rights {
            crate::export::export_with_rights(doc, roots, &out, true)
        } else {
            crate::export::write_zip(&planned, &crate::export::readme(doc, &planned), &out).map(|bytes| (planned, bytes))
        };
        match result {
            Ok((plan, bytes)) => {
                self.ed.toast(format!("{} {} ({} {}, {:.1} MB)", tr("Exported:", "Экспортировано:"), out.display(), plan.files.len(), tr("files", "файлов"), bytes as f64 / 1e6));
                if !plan.warnings.is_empty() {
                    self.ed.error(plan.warnings.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
                }
                if !plan.missing.is_empty() {
                    self.ed.error(format!("{} {}", plan.missing.len(), tr("files the map names were not found: the readme lists them", "файлов, которые называет карта, не найдено: они перечислены в readme")));
                }
            }
            Err(e) => self.ed.error(format!("{}: {e}", tr("Could not export", "Не удалось экспортировать"))),
        }
    }

    /// The sample on the new map: a ring road with a bus line (`crate::sample`).
    pub(super) fn sample(&mut self) {
        while self.lib.scanning {
            self.lib.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (Some(assets), Some(roots)) = (self.assets.as_mut(), self.roots.as_ref()) else { return };
        let centre = self.ed.doc.as_ref().map(|d| {
            let n = d.tiles.len().max(1) as f64;
            d.tiles.keys().fold(DVec2::ZERO, |a, k| a + tile_origin(*k) + DVec2::splat(tile_size() * 0.5)) / n
        });
        let Some(centre) = centre else { return };
        match crate::sample::build(&mut self.ed, assets, &self.lib, roots, centre) {
            Ok(()) => {
                self.ed.history.clear();
                self.cam.jump_to(DVec3::new(centre.x, centre.y, 0.0), 380.0);
                self.cam.yaw = 0.0;
                self.cam.pitch = 50.0;
                self.ed.toast(tr("A ring road with line 1 on it: save, then try it in openOMSI (F5).", "Кольцевая дорога с линией 1: сохраните и попробуйте в openOMSI (F5)."));
            }
            Err(e) => self.ed.error(format!("{}: {e}", tr("The sample could not be made", "Пример не получился"))),
        }
    }

    /// `OPENMAPPER_POCKET`: a bus pocket laid on the sample's ring (a check of the bay tool).
    pub(super) fn demo_pocket(&mut self, at: &str) {
        let v: Vec<f64> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let Some(doc) = self.ed.doc.as_ref() else { return };
        let n = doc.tiles.len().max(1) as f64;
        let centre = doc.tiles.keys().fold(DVec2::ZERO, |a, k| a + tile_origin(*k) + DVec2::splat(tile_size() * 0.5)) / n;
        self.ed.pocket_width = v.get(2).copied().unwrap_or(3.0) as f32;
        self.ed.bus_pocket = true;
        self.ed.set_tool(Tool::Roads);
        let Some(assets) = self.assets.as_mut() else { return };
        let p = centre + DVec2::new(v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(-70.0));
        let z = self.ed.doc.as_ref().map(|d| d.ground(p)).unwrap_or(0.0);
        self.ed.hover_point(assets, &self.lib, DVec3::new(p.x, p.y, z));
        self.ed.pocket_click(assets);
        for t in &self.ed.toasts {
            log::info!("pocket check: toast ({}) {}", t.error, t.text);
        }
        if let Some(doc) = self.ed.doc.as_ref() {
            for (k, t) in &doc.tiles {
                let org = tile_origin(*k);
                for s in t.tile.splines.iter().filter(|s| !s.deleted && (DVec2::new(org.x + s.pos[0], org.y + s.pos[1]) - p).length() < 80.0) {
                    log::info!("pocket check: spline {} {} at ({:.1}, {:.1}) h {:.1} len {:.1} r {:.1} mirror {} prev {} next {}", s.id, s.file, org.x + s.pos[0], org.y + s.pos[1], s.heading, s.length, s.radius, s.mirror, s.prev_id, s.next_id);
                }
                for o in t.tile.objects.iter().filter(|o| (DVec2::new(org.x + o.pos[0], org.y + o.pos[1]) - p).length() < 80.0) {
                    log::info!("pocket check: object {} at ({:.1}, {:.1})", o.file, org.x + o.pos[0], org.y + o.pos[1]);
                }
            }
        }
        self.cam.jump_to(DVec3::new(p.x + 14.0, p.y - 6.0, 0.0), 95.0);
        self.cam.yaw = 0.0;
        self.cam.pitch = 80.0;
        self.save();
    }

    pub(super) fn save(&mut self) -> bool {
        if self.ed.doc.as_ref().is_some_and(|doc| doc._publisher_protected_source) {
            self.ed.error(format!("{}: protected publisher maps support playback only", tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)")));
            return false;
        }
        if self.collab.is_guest() {
            self.ed.error(tr("In multiplayer the host saves the map. Leave the session to save this as a copy of your own.", "В совместной правке карту сохраняет хост. Выйдите из сессии, чтобы сохранить копию для себя."));
            return false;
        }
        if self.save_flight.is_some() && !self.finish_save() {
            return false;
        }
        self.save_blocking()
    }

    /// Ctrl+S: the files are written on another thread, and the view keeps drawing.
    pub(super) fn save_smooth(&mut self) {
        if self.collab.is_guest() {
            self.ed.error(tr("In multiplayer the host saves the map. Leave the session to save this as a copy of your own.", "В совместной правке карту сохраняет хост. Выйдите из сессии, чтобы сохранить копию для себя."));
            return;
        }
        if self.save_flight.is_some() {
            self.ed.toast(tr("Still saving", "Ещё сохраняется"));
            return;
        }
        if !self.prepare_for_save() {
            return;
        }
        let Some(doc) = self.ed.doc.as_ref() else { return };
        let job = crate::doc::save::prepare_save(doc);
        let (tx, rx) = std::sync::mpsc::channel();
        if std::thread::Builder::new().name("save".into()).spawn(move || {
            let _ = tx.send(job.run());
        }).is_err() {
            self.ed.error(tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)"));
            return;
        }
        self.save_flight = Some(rx);
        self.ed.toast(tr("Saving…", "Сохранение…"));
    }

    /// A save that has to be finished before the next step (a test drive, closing).
    pub(super) fn save_blocking(&mut self) -> bool {
        if self.collab.is_guest() {
            self.ed.error(tr("In multiplayer the host saves the map. Leave the session to save this as a copy of your own.", "В совместной правке карту сохраняет хост. Выйдите из сессии, чтобы сохранить копию для себя."));
            return false;
        }
        if !self.prepare_for_save() {
            return false;
        }
        let Some(doc) = self.ed.doc.as_mut() else { return false };
        crate::logging::busy("saving the map");
        let saved = crate::doc::save(doc);
        crate::logging::busy("");
        match saved {
            Ok(()) => {
                self.after_saved();
                true
            }
            Err(e) => {
                self.ed.error(format!("{}: {e}", tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)")));
                false
            }
        }
    }

    /// Bookkeeping the files do not contain: the history closed, start points, signal routes.
    pub(super) fn prepare_for_save(&mut self) -> bool {
        self.chrono.end_session(&mut self.ed);
        let Some(doc) = self.ed.doc.as_mut() else { return false };
        self.ed.history.commit();
        crate::editor::sync_entry_points(doc);
        self.tt.before_save(doc, self.roots.as_ref());
        crate::timetable::follow_stop_tiles(doc);
        let order = doc.order.clone();
        doc.timetable.follow_order(&order);
        doc.sync_mask_slots();
        if let Some(r) = &self.roots {
            if !doc.traffic.signal_routes.is_empty() {
                let mut routes = std::mem::take(&mut doc.traffic.signal_routes);
                let changed = crate::signals::reindex(&mut routes, doc, r);
                doc.traffic.signal_routes = routes;
                if changed {
                    doc.traffic.touch(crate::traffic::File::SignalRoutes);
                }
            }
        }
        true
    }

    /// A background save that has finished since the last frame.
    pub(super) fn poll_save(&mut self) {
        let done = match self.save_flight.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!(tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)")))),
            },
            None => return,
        };
        let Some(r) = done else { return };
        self.save_flight = None;
        match r {
            Ok(stamp) => self.save_landed(stamp),
            Err(e) => self.ed.error(format!("{}: {e}", tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)"))),
        }
    }

    /// Wait for the background save (a test drive or closing must not go on without the files).
    pub(super) fn finish_save(&mut self) -> bool {
        let Some(rx) = self.save_flight.take() else { return true };
        match rx.recv() {
            Ok(Ok(stamp)) => {
                self.save_landed(stamp);
                true
            }
            Ok(Err(e)) => {
                self.ed.error(format!("{}: {e}", tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)")));
                false
            }
            Err(_) => {
                self.ed.error(tr("Could not save (the changes are still here, nothing is lost)", "Не удалось сохранить (изменения остались здесь, ничего не потеряно)"));
                false
            }
        }
    }

    /// A background save is on disk: its changes are forgotten, if this is still that map.
    pub(super) fn save_landed(&mut self, stamp: crate::doc::save::SaveStamp) {
        let Some(doc) = self.ed.doc.as_mut() else { return };
        if crate::doc::save::apply_stamp(doc, &stamp) {
            self.after_saved();
        }
    }

    pub(super) fn after_saved(&mut self) {
        let Some(doc) = self.ed.doc.as_ref() else { return };
        omsi_cfg::content_changed();
        if let (Some(r), None) = (&self.roots, &self.recover) {
            crate::doc::autosave::clear(&r.content);
        }
        self.autosave.reset();
        // (the files written now are the map's own, not a change from outside)
        self.sync.rebase(Some(doc));
        let cfg = doc.dir.join("global.cfg");
        let dir = doc.dir.display().to_string();
        let has_start = !doc.global.entry_points.is_empty();
        self.prefs.push_recent(&cfg);
        if let Some(r) = &self.roots {
            self.ui.maps = install::list_maps(r);
        }
        // (kept as a version in the map's history)
        let steps = self.ed.history.steps().0.into_iter().map(str::to_string).collect();
        self.ui.vcs.saved(doc, steps, &self.collab.name);
        self.ed.toast(format!("{} {dir}", tr("Saved:", "Сохранено:")));
        let gone = self.ed.clean_junction_files();
        if gone > 0 {
            log::info!("removed {gone} unused junction file(s)");
        }
        if !has_start {
            self.ed.toast(tr("Tip: place a start point (Game logic > Start points) so the bus has somewhere to appear", "Совет: поставьте точку старта (Служебное > Точки старта), чтобы автобусу было где появиться"));
        }
    }

    /// Parts of the map were read from disk again: what the editor kept of the old ones (the
    /// selection, the undo steps) goes, the view follows the revisions.
    pub(super) fn read_in_again(&mut self, done: &crate::doc::sync::Changes) {
        if let Some(doc) = self.ed.doc.take() {
            self.ed.open(doc);
        }
        self.ed.toast(format!("{} {}", tr("Read in again, changed on disk by another program:", "Загружено заново, изменено на диске другой программой:"), done.describe()));
    }

    /// Bring an autosave's changes back (or drop them).
    pub(super) fn recover_autosave(&mut self, yes: bool, meta: &crate::doc::autosave::Meta) {
        let Some(roots) = &self.roots else { return };
        if !yes {
            crate::doc::autosave::clear(&roots.content);
            return;
        }
        match crate::doc::autosave::restore(roots, meta) {
            Ok(doc) => {
                self.after_open(doc);
                self.ed.toast(tr("The unsaved changes are back. Save to keep them.", "Несохранённые изменения возвращены. Сохраните, чтобы оставить их."));
            }
            Err(e) => self.ed.error(format!("{}: {e}", tr("Could not restore the changes", "Не удалось вернуть изменения"))),
        }
    }

    /// Map > Check in openOMSI: saved, then run by the game offscreen with its checks, its
    /// picture taken from the view as it is.
    pub(super) fn game_check(&mut self) {
        if self.game.is_none() {
            self.ed.error(tr("openOMSI was not found", "openOMSI не найдена"));
            return;
        }
        if !self.save() {
            return;
        }
        let (Some(game), Some(roots), Some(doc)) = (&self.game, &self.roots, &self.ed.doc) else { return };
        let folder = doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let eye = self.cam.wanted_eye();
        let cam = [eye.x, eye.y, eye.z, self.cam.yaw, -self.cam.pitch, (self.cam.fov_y as f64).to_degrees()];
        self.gamecheck.start(game, roots, &folder, cam, doc.tiles.len());
    }

    /// openOMSI's arguments for a drive from the start point nearest the view (its place in
    /// global.cfg's list); None, with a word why, when the map has none.
    pub(super) fn nearest_entry_args(&mut self) -> Option<Vec<String>> {
        let doc = self.ed.doc.as_ref()?;
        let here = self.cam.target.truncate();
        let at = |id: i64| doc.tiles.iter().find_map(|(k, t)| t.tile.objects.iter().find(|o| o.id == id).map(|o| tile_origin(*k) + DVec2::new(o.pos[0], o.pos[1])));
        let best = doc.global.entry_points.iter().enumerate().filter_map(|(i, e)| at(e.object_id).map(|p| (i, (p - here).length(), e.name.clone()))).min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((i, _, name)) => {
                self.ed.toast(format!("{} «{name}»", tr("From the start point", "С точки старта")));
                Some(vec!["--entry".into(), i.to_string()])
            }
            None => {
                self.ed.error(tr("The map has no start point: place one with Game logic > Start points", "На карте нет точки старта: поставьте её в «Служебное» > «Точки старта»"));
                None
            }
        }
    }

    /// openOMSI's arguments for a free camera where the view is.
    pub(super) fn view_args(&self) -> Option<Vec<String>> {
        let eye = self.cam.wanted_eye();
        Some(vec!["--view".into(), "free".into(), "--cam".into(), format!("{:.2},{:.2},{:.2},{:.1},{:.1}", eye.x, eye.y, eye.z, self.cam.yaw, -self.cam.pitch)])
    }

    pub(super) fn play(&mut self, extra: Vec<String>) -> bool {
        // (one session at a time: a second click or key press must not start another)
        if self.drive.is_running() {
            self.ed.toast(tr("A test drive is running: close it first", "Тест-драйв уже запущен: сначала закройте его"));
            return false;
        }
        if !self.save() {
            return false;
        }
        let (Some(game), Some(roots), Some(doc)) = (&self.game, &self.roots, &self.ed.doc) else { return false };
        let folder = doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let mut cmd = std::process::Command::new(game);
        cmd.arg("--root").arg(&roots.omsi).arg("--map").arg(format!("maps/{folder}/global.cfg")).args(&extra);
        if let Some(dir) = game.parent() {
            cmd.current_dir(dir);
        }
        cmd.env("OMSI_CONTENT", &roots.content);
        match cmd.spawn() {
            Ok(child) => {
                self.drive.started(child);
                self.ed.toast(tr("Starting openOMSI…", "Запускаем openOMSI…"));
                true
            }
            Err(e) => {
                self.ed.error(format!("openOMSI: {e}"));
                false
            }
        }
    }

    /// A test drive in OMSI 2 itself: the saved map and the files made for it are copied into
    /// the installation (asked once: the installation is otherwise never written to) and
    /// OMSI 2 is started (on Windows; elsewhere it is only copied).
    pub(super) fn play_original(&mut self) {
        let Some(root) = self.roots.as_ref().map(|r| r.omsi.clone()) else { return };
        if self.ed.doc.is_none() {
            return;
        }
        if !self.prefs.omsi2_copy_ok {
            let yes = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("openMapper")
                .set_buttons(rfd::MessageButtons::YesNo)
                .set_description(format!(
                    "{}\n\n{}",
                    tr("To drive the map in OMSI 2 itself it has to be copied into the OMSI 2 folder (Maps, and the objects, roads and textures made for it). Nothing that is there is replaced except earlier copies of this map. Copy it there?", "Чтобы проехать карту в самом OMSI 2, её нужно скопировать в папку OMSI 2 (Maps, а также объекты, дороги и текстуры, сделанные для неё). Ничего из имеющегося не заменяется, кроме прежних копий этой карты. Копировать?"),
                    root.display()
                ))
                .show();
            if yes != rfd::MessageDialogResult::Yes {
                return;
            }
            self.prefs.omsi2_copy_ok = true;
            self.prefs.save();
        }
        if !self.save() {
            return;
        }
        let (Some(roots), Some(doc)) = (&self.roots, &self.ed.doc) else { return };
        let plan = crate::export::plan(doc, roots);
        let folder = doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        match crate::export::install_into(&plan, &root) {
            Ok((copied, same)) => {
                log::info!("OMSI 2 test drive: {copied} files copied into {}, {same} already there", root.display());
                match crate::install::omsi2_exe(&root) {
                    Some(exe) if cfg!(windows) => {
                        let mut cmd = std::process::Command::new(&exe);
                        cmd.current_dir(&root);
                        match cmd.spawn() {
                            Ok(_) => self.ed.toast(format!("{} \"{folder}\"", tr("Starting OMSI 2: choose the map", "Запускаем OMSI 2: выберите карту"))),
                            Err(e) => self.ed.error(format!("OMSI 2: {e}")),
                        }
                    }
                    _ => self.ed.toast(format!("{} {}", tr("The map is copied into the OMSI 2 folder; OMSI 2 itself runs on Windows only:", "Карта скопирована в папку OMSI 2; сам OMSI 2 работает только в Windows:"), root.display())),
                }
            }
            Err(e) => self.ed.error(format!("{}: {e}", tr("Could not copy the map into OMSI 2", "Не удалось скопировать карту в OMSI 2"))),
        }
    }

    /// Content files changed on disk: the catalogue, models and pictures are read again.
    /// The view in a season's textures: the models and the ground read again with them.
    pub(super) fn set_season(&mut self, f: Option<&'static str>) {
        self.ui.season = f;
        omsi_texture::set_season_folder(f.map(str::to_string));
        if let Some(a) = &mut self.assets {
            a.clear();
        }
        if let Some(g) = &mut self.gfx {
            g.renderer.reset_models();
        }
    }

    /// Look for the ground textures on a thread of its own; `poll_textures` takes the result.
    pub(super) fn scan_textures(&mut self, roots: &Roots) {
        let (tx, rx) = std::sync::mpsc::channel();
        let roots = roots.clone();
        std::thread::spawn(move || {
            let _ = tx.send(ground_texture_files(&roots));
        });
        self.texture_scan = Some(rx);
    }

    pub(super) fn poll_textures(&mut self) {
        if let Some(rx) = &self.maps_scan {
            match rx.try_recv() {
                Ok(list) => {
                    self.ui.maps = list;
                    self.maps_scan = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.maps_scan = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.texture_scan {
            match rx.try_recv() {
                Ok(files) => {
                    self.texture_files = files;
                    self.texture_scan = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.texture_scan = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// Wait for the ground textures (scripted runs that need them at once).
    pub(super) fn wait_textures(&mut self) {
        if let Some(rx) = self.texture_scan.take() {
            if let Ok(files) = rx.recv() {
                self.texture_files = files;
            }
        }
    }

    pub(super) fn reload_content(&mut self) {
        let Some(roots) = &self.roots else { return };
        omsi_cfg::content_changed();
        self.lib.start_scan(roots);
        if let Some(a) = &mut self.assets {
            a.clear();
        }
        if let Some(g) = &mut self.gfx {
            g.renderer.reset_models();
            g.renderer.thumbs.clear();
        }
        let roots = roots.clone();
        self.scan_textures(&roots);
        self.ui.pbr_made = None;
    }

    pub(super) fn import(&mut self, paths: Vec<PathBuf>) {
        let Some(roots) = &self.roots else { return };
        let mut placed = None;
        for p in paths {
            match crate::import::import(&p, &roots.content) {
                Ok(r) => {
                    self.ed.toast(r.message);
                    if let Some(o) = r.objects.first() {
                        placed = Some(o.clone());
                    }
                }
                Err(e) => self.ed.error(e.to_string()),
            }
        }
        // look again: the new things show in the catalogue
        self.reload_content();
        if let (Some(o), true) = (placed, self.ed.doc.is_some()) {
            self.ed.set_tool(Tool::Objects);
            self.ed.object_type = Some(o);
            self.ed.toast(tr("Click on the map to place it", "Кликните по карте, чтобы поставить"));
        }
    }

    pub(super) fn do_action(&mut self, a: Action, el: &ActiveEventLoop) {
        let guarded = matches!(a, Action::Close | Action::Open(_) | Action::OpenDialog | Action::NewMap { .. } | Action::Quit | Action::RestoreBackup(_) | Action::ReloadFromDisk);
        // (the map is about to be left or its files replaced: a save still writing lands first,
        // so it is not cut short, nor counted as changes to lose)
        if guarded {
            self.finish_save();
            // (the crossing editor's edits are not the map's: it asks about them itself)
            if !self.unguarded && !self.crossing.may_leave_map() {
                return;
            }
        }
        let dirty = self.ed.doc.as_ref().map(|d| d.is_dirty()).unwrap_or(false);
        if guarded {
            self.chrono.end_session(&mut self.ed);
        }
        if guarded && dirty && !self.unguarded {
            self.ui.confirm = Some(a);
            return;
        }
        match a {
            Action::Force(inner) => {
                // the user chose to drop the changes: not asked again. (The map keeps them,
                // marked as changes, until it is really replaced: a file dialog cancelled or a
                // map that does not open leaves it as it was.)
                self.unguarded = true;
                self.do_action(*inner, el);
                self.unguarded = false;
            }
            Action::SaveThen(inner) => {
                if self.save() {
                    self.do_action(Action::Force(inner), el);
                }
            }
            Action::NewMap { folder, friendly, size, options } => self.new_map(&folder, &friendly, size, &options),
            Action::Open(p) => self.open_map(&p),
            Action::OpenDialog => {
                let start = self.roots.as_ref().map(|r| r.content.join("maps"));
                let mut dlg = rfd::FileDialog::new().add_filter("OMSI map", &["cfg"]).set_title(tr("Open a map (its global.cfg)", "Открыть карту (её global.cfg)"));
                if let Some(s) = start {
                    dlg = dlg.set_directory(s);
                }
                if let Some(p) = dlg.pick_file() {
                    self.open_map(&p);
                }
            }
            Action::Save => {
                self.save_smooth();
            }
            Action::ReloadFromDisk => {
                if let Some(dir) = self.ed.doc.as_ref().and_then(crate::doc::sync::read_dir) {
                    self.open_map(&dir.join("global.cfg"));
                }
            }
            Action::RestoreBackup(b) => {
                let Some(dir) = self.ed.doc.as_ref().map(|d| d.dir.clone()) else { return };
                match crate::doc::safe::restore(&dir, &b) {
                    Ok(n) => {
                        omsi_cfg::content_changed();
                        if let Some(d) = self.ed.doc.as_mut() {
                            // (what is on disk now is what gets opened)
                            d.global_dirty = false;
                            d.timetable.dirty = false;
                            d.tiles.values_mut().for_each(|t| t.dirty = false);
                        }
                        self.open_map(&dir.join("global.cfg"));
                        self.ed.toast(format!("{} ({n})", tr("The map is back as it was before that save", "Карта возвращена к виду до того сохранения")));
                    }
                    Err(e) => self.ed.error(format!("{}: {e}", tr("Could not go back", "Не удалось вернуть"))),
                }
            }
            Action::ExportPlan => {
                if let Some(doc) = &self.ed.doc {
                    let name = doc.dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
                    if let Some(out) = rfd::FileDialog::new().add_filter("SVG", &["svg"]).set_file_name(format!("{name} plan.svg")).set_title(tr("Export a plan of the map", "Экспорт плана карты")).save_file() {
                        match std::fs::write(&out, crate::plan::svg(doc, &self.lib, &omsi_cfg::content_roots())) {
                            Ok(()) => {
                                self.ed.toast(format!("{} {}", tr("Plan saved:", "План сохранён:"), out.display()));
                                reveal(&out);
                            }
                            Err(e) => self.ed.error(format!("{}: {e}", out.display())),
                        }
                    }
                }
            }
            Action::MergeTiles => {
                if let Some(r) = &self.roots {
                    self.ui.merge.show(install::list_maps(r));
                }
            }
            Action::Close => {
                self.remember_view();
                if let (Some(r), None) = (&self.roots, &self.recover) {
                    crate::doc::autosave::clear(&r.content);
                }
                self.ed.doc = None;
                self.ed.history.clear();
                self.crossing.map_gone();
                if let Some(r) = &self.roots {
                    self.ui.maps = install::list_maps(r);
                }
            }
            Action::Quit => {
                self.remember_view();
                self.quit = true;
                el.exit();
            }
            Action::BindKey(cmd, chord) => {
                let preset = Preset::of(&self.prefs.keys_set, self.prefs.omsi_controls);
                crate::controls::bind(&mut self.prefs.keys, preset, cmd, chord);
                self.prefs.save();
            }
            Action::ResetKeys => {
                self.prefs.keys.clear();
                self.prefs.save();
            }
            // (the bottom bar's button and F5: close the session that runs, else ask what to drive)
            Action::Play => self.drive.button(),
            Action::RunCmd(c) => {
                let mut more = Vec::new();
                self.run_cmd(c, false, &mut more);
                for a in more {
                    self.do_action(a, el);
                }
            }
            Action::DriveStart(req) => {
                let view = self.view_args().unwrap_or_default();
                let args = match &self.ed.doc {
                    Some(doc) => crate::drive::args(&req, doc, self.cam.target.truncate(), self.cam.yaw, view),
                    None => return,
                };
                self.prefs.drive = req.settings.clone();
                self.prefs.save();
                if self.play(args) {
                    self.guide.driven = true;
                }
            }
            Action::PlayOriginal => self.play_original(),
            Action::PlayHere(look) => {
                let args = if look { self.view_args() } else { self.nearest_entry_args() };
                if let Some(a) = args {
                    if self.play(a) {
                        self.guide.driven = true;
                    }
                }
            }
            Action::Undo => {
                // (the crossing being edited has its own steps: the map's are not what takes
                // the key while its window holds one - not even past its first step, which would
                // undo a change of the map nobody can see while the map is held)
                if self.crossing_holds() {
                    self.crossing.undo();
                } else {
                    self.ed.undo();
                }
            }
            Action::Redo => {
                if self.crossing_holds() {
                    self.crossing.redo();
                } else {
                    self.ed.redo();
                }
            }
            Action::Mesh(a) => self.mesh_action(a),
            Action::ExportTiles => {
                if let Err(e) = self.export_tiles() {
                    self.ed.error(e.to_string());
                }
            },
            Action::Import => {
                let files = rfd::FileDialog::new().add_filter(tr("Mods, models and pictures", "Моды, модели и картинки"), &["zip", "obj", "gltf", "glb", "fbx", "x", "o3d", "sco", "sli", "png", "jpg", "jpeg", "webp", "bmp", "tga", "tif"]).set_title(tr("Import assets", "Импорт ассетов")).pick_files();
                if let Some(f) = files {
                    self.import(f);
                } else if let Some(d) = rfd::FileDialog::new().set_title(tr("…or choose a mod folder", "…или выберите папку мода")).pick_folder() {
                    self.import(vec![d]);
                }
            }
            Action::CreatePrimitive(i) => {
                let (Some(roots), Some(p)) = (&self.roots, openmapper_mesh::primitives::ALL.get(i).copied()) else { return };
                let map = self.ed.doc.as_ref().and_then(|d| d.dir.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "Shared".into());
                let mut src = crate::editable::primitive_source(p);
                src.name = crate::ui_mesh::primitive_label(&p).to_string();
                let rel = crate::editable::new_rel(roots, &map, p.name());
                match crate::editable::save(roots, &rel, &src) {
                    Ok(()) => {
                        self.lib.start_scan(roots);
                        if self.ed.doc.is_some() {
                            self.ed.set_tool(Tool::Objects);
                            self.ed.object_type = Some(rel);
                            self.ed.toast(tr("Click on the map to put it there", "Кликните по карте, чтобы поставить"));
                        }
                    }
                    Err(e) => self.ed.error(format!("{}: {e}", tr("Could not make the shape", "Не удалось создать фигуру"))),
                }
            }
            Action::ChooseOmsi => {
                if let Some(d) = rfd::FileDialog::new().set_title(tr("Choose the OMSI 2 folder", "Выберите папку OMSI 2")).pick_folder() {
                    let ok = omsi_cfg::install_search::root_guesses(&d).into_iter().find(|g| install::is_omsi_root(g));
                    match ok {
                        Some(r) => {
                            self.prefs.omsi_root = r.to_string_lossy().to_string();
                            self.prefs.save();
                            self.setup_roots();
                        }
                        None => self.ed.error(tr("That is not an OMSI 2 folder (Omsi.exe, maps and Vehicles must be in it)", "Это не папка OMSI 2 (в ней должны быть Omsi.exe, maps и Vehicles)")),
                    }
                }
            }
            Action::SetLang(l) => {
                i18n::set(l);
                // (a script the interface font has not is drawn by a system font)
                if let Some(g) = &self.gfx {
                    g.egui_ctx.set_fonts(crate::icons::fonts());
                }
                self.prefs.language = i18n::code(l).to_string();
                self.prefs.save();
                if let Some(r) = &self.roots {
                    // (category names are in the language)
                    self.lib.start_scan(r);
                }
            }
            Action::SetGraphics(q) => {
                self.prefs.graphics = q.code().to_string();
                self.prefs.save();
                // (edge smoothing is built into the renderer's pipelines: it is made again,
                // and fills itself in from the loaded models within a few frames)
                if let Some(g) = &mut self.gfx {
                    for t in g.renderer.thumbs.values().flatten() {
                        g.egui_renderer.free_texture(&t.id);
                    }
                    g.gpu.set_samples(q.samples());
                    let roots = std::mem::take(&mut g.renderer.roots);
                    g.renderer = Renderer::new(&g.gpu, q);
                    g.renderer.roots = roots;
                }
            }
            Action::PbrForObject(rel) => {
                if let (Some(a), Some(r)) = (self.assets.as_mut(), &self.roots) {
                    let textures = object_textures(a, &rel);
                    if textures.is_empty() {
                        self.ed.toast(tr("This object has no textures to make PBR maps of", "У этого объекта нет текстур для PBR-карт"));
                    } else {
                        self.pbr.open_for(textures, r);
                    }
                }
            }
            Action::RoadTypes => self.road_types.open = !self.road_types.open,
            Action::SplineEditor(rel) => {
                if let Some(rel) = rel {
                    self.spline_ed.open_rel(&rel, self.roots.as_ref());
                } else {
                    self.spline_ed.open = !self.spline_ed.open;
                }
            }
            Action::SplineSaved(path) => {
                self.reload_content();
                let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                self.ed.toast(format!("{}: {name}", tr("Spline saved and reloaded", "Сплайн сохранён и перезагружен")));
            }
            Action::SplineUseOnMap(path) => {
                self.reload_content();
                let rel = self.roots.as_ref().and_then(|roots| {
                    let norm_p = path.canonicalize().unwrap_or_else(|_| path.clone());
                    roots.all().into_iter().find_map(|r| {
                        let norm_r = r.canonicalize().unwrap_or_else(|_| r.to_path_buf());
                        norm_p.strip_prefix(&norm_r).ok().map(|s| s.to_string_lossy().replace('/', "\\"))
                    })
                });
                if let Some(rel) = rel {
                    self.ed.set_tool(Tool::Roads);
                    self.ed.road_type = Some(rel.clone());
                    self.spline_ed.open = false;
                    self.ed.toast(format!("{}: {rel}", tr("Ready to lay on the map", "Готово к укладке на карте")));
                } else {
                    self.ed.toast(tr("Save the .sli inside your OMSI Splines folder to place it on the map", "Сохраните .sli в папку Splines OMSI, чтобы уложить его на карте"));
                }
            }
            Action::ComplexJunctions => self.cj.open = !self.cj.open,
            Action::CrossingPaths => {
                // (its copy of the object would be on this disk only, and the map's others would get a path they lack)
                if self.collab.is_guest() {
                    self.ed.error(tr("In multiplayer the host saves the map. Leave the session to save this as a copy of your own.", "В совместной правке карту сохраняет хост. Выйдите из сессии, чтобы сохранить копию для себя."));
                } else if let Some(roots) = self.roots.clone() {
                    self.crossing.request(&mut self.ed, &roots, &self.lib);
                    // (the crossing editor holds the map while it is open: the object is let
                    // go of, so no gizmo of the map's own can move or turn it)
                    if self.crossing.open {
                        self.ed.select(None);
                    }
                } else {
                    self.ed.toast(tr("Choose the OMSI installation first", "Сначала укажите установку OMSI"));
                }
            }
            Action::PlaceComplex(layout, turn) => {
                let at = self.cam.target.truncate();
                if let Some(assets) = self.assets.as_mut() {
                    self.ed.place_layout(assets, &layout, at, turn);
                }
            }
            Action::SaveComplexObject(layout) => {
                let mut layout = *layout;
                layout.baked = None;
                let (Some(roots), Some(assets)) = (self.roots.clone(), self.assets.as_mut()) else { return };
                match crate::cjunction::bake(&roots, &layout, assets, false) {
                    Ok(_) => {
                        self.reload_content();
                        self.cj.succeeded(tr("Saved as an object", "Сохранён как объект").into());
                        self.ed.toast(tr("Saved as an object: it is in the catalogue under Objects, to place like any other", "Сохранён как объект: он в каталоге «Объекты», ставится как любой другой"));
                    }
                    Err(e) => self.cj.failed(e.to_string()),
                }
            }
            Action::SaveCustomJunction(layout) => {
                let mut layout = *layout;
                let (Some(roots), Some(assets)) = (self.roots.clone(), self.assets.as_mut()) else { return };
                match crate::cjunction::bake(&roots, &layout, assets, true).and_then(|rel| {
                    layout.baked = Some(rel.clone());
                    layout.save(&roots.content)?;
                    Ok(rel)
                }) {
                    Ok(rel) => {
                        self.ed.custom_layouts = None;
                        self.cj.saved_as(rel);
                        self.reload_content();
                        self.ed.toast(tr("Custom junction saved: the Roads tool's automatic junctions use it where roads meet as it was drawn", "Свой перекрёсток сохранён: автоматические перекрёстки «Дорог» ставят его там, где дороги сходятся как нарисовано"));
                    }
                    Err(e) => self.cj.failed(e.to_string()),
                }
            }
            Action::Scripts => self.scripts.toggle(),
            Action::ScriptObject { lua } => {
                if let Err(e) = self.script_object(lua) {
                    self.ed.error(e.to_string());
                }
            }
            Action::PlaceAsset(rel) => {
                self.ed.set_tool(Tool::Objects);
                self.ed.object_type = Some(rel);
                self.ed.place_heading = 0.0;
                if let Some(a) = self.assets.as_mut() {
                    self.ed.place_now(a, &self.lib);
                }
            }
            Action::JunctionAtEnd(k, id, at_end, piece) => {
                if let Some(a) = self.assets.as_mut() {
                    if let Err(e) = self.ed.junction_at_end(a, &self.lib, k, id, at_end, &piece) {
                        self.ed.error(e);
                    }
                }
            }
            Action::RevealMap(cfg) => reveal(&cfg),
            Action::CopyMap(cfg) => {
                if let Some(r) = &self.roots {
                    match copy_map(r, &cfg) {
                        Ok(to) => {
                            self.ui.maps = install::list_maps(r);
                            self.ui.welcome_pick = Some(to);
                        }
                        Err(e) => self.ed.error(format!("{}: {e:#}", tr("Could not copy the map", "Не удалось скопировать карту"))),
                    }
                }
            }
            Action::BinMap(cfg) => {
                if let Some(r) = &self.roots {
                    match bin_map(&r.content, &cfg) {
                        Ok(()) => {
                            self.ui.maps = install::list_maps(r);
                            self.ui.welcome_pick = None;
                        }
                        Err(e) => self.ed.error(format!("{}: {e:#}", tr("Could not move the map", "Не удалось перенести карту"))),
                    }
                }
            }
            Action::RevealAsset(rel) => {
                if let Some(r) = &self.roots {
                    reveal(&r.resolve(&rel));
                }
            }
            Action::DeleteAsset(rel) => {
                if let Some(r) = &self.roots {
                    match bin_asset(&r.content, &rel) {
                        Ok(()) => self.reload_content(),
                        Err(e) => self.ed.error(e.to_string()),
                    }
                }
            }
            Action::LeanToSurface => {
                if let Some(assets) = self.assets.as_mut() {
                    if self.ed.lean_objects_to_surface(assets) == 0 {
                        self.ed.toast(tr("No object or spline surface underneath", "Под объектом нет поверхности объекта или сплайна"));
                    }
                }
            }
            Action::FlattenTerrain => {
                let n = self.ed.flatten_terrain();
                self.ed.toast(format!("{} {n}", tr("Terrain flattened; splines laid on it:", "Рельеф убран; сплайнов уложено:")));
            }
            Action::DetachLanes => {
                if let (Some(a), Some(r)) = (self.assets.as_mut(), &self.roots) {
                    self.ed.detach_lanes(a, r);
                }
            }
            Action::RailPathType => {
                if let Some(r) = &self.roots {
                    match crate::lanes_edit::rail_path_spline(r) {
                        Ok(rel) => {
                            self.ed.set_path_type(rel);
                            self.lib.start_scan(r);
                        }
                        Err(e) => self.ed.error(format!("{e}")),
                    }
                }
            }
            Action::PbrForSpline(rel) => {
                if let (Some(a), Some(r)) = (self.assets.as_mut(), &self.roots) {
                    let textures = spline_textures(a, &rel);
                    if textures.is_empty() {
                        self.ed.toast(tr("This road type has no textures to make PBR maps of", "У этого типа дороги нет текстур для PBR-карт"));
                    } else {
                        self.pbr.open_for(textures, r);
                    }
                }
            }
            Action::PbrMaker => {
                if let (Some(f), Some(r)) = (rfd::FileDialog::new().add_filter(tr("Pictures", "Картинки"), &["png", "jpg", "jpeg", "bmp", "tga", "dds"]).pick_file(), &self.roots) {
                    self.pbr.open_for(vec![f], r);
                }
            }
            Action::SetSeason(f) => self.set_season(f),
            Action::SetAlpha(file, mesh, texture, index, alpha) => {
                let path = self.roots.as_ref().map(|r| omsi_cfg::resolve_path(&r.content, &file));
                match path.map(|p| crate::import::set_alpha(&p, mesh, &texture, index, alpha)) {
                    Some(Ok(())) => {
                        self.reload_content();
                        self.ui.pbr_made = None;
                    }
                    Some(Err(e)) => self.ed.error(e.to_string()),
                    None => {}
                }
            }
            Action::ReloadContent(msg) => {
                self.reload_content();
                self.ed.toast(msg);
            }
            Action::SetStreamTiles(n) => {
                self.prefs.stream_tiles = n;
                self.prefs.tile_streaming = Some(true);
                self.prefs.save();
                self.stream_at = None;
                self.stream_set = None;
                self.ed.toast(format!("{} {}", stream_count(n), tr("tiles round the camera are loaded; more load as you go there", "тайлов вокруг камеры загружено; остальные подгружаются, когда вы туда доходите")));
            }
            Action::SetMapWatch(on) => {
                self.prefs.map_watch_off = !on;
                self.prefs.save();
                // (switched back on, what changed meanwhile is read in, asked first where the
                // map has changes not saved: nothing on disk is written over unseen)
                self.ed.toast(if on { tr("The map is reloaded when its files change on disk", "Карта перезагружается при изменении её файлов на диске") } else { tr("The map is no longer reloaded by itself: File > Reload from disk reads it in", "Карта больше не перезагружается сама: Файл > Загрузить с диска подгрузит её") }.to_string());
            }
            Action::SetContentWatch(on) => {
                self.prefs.content_watch_off = !on;
                self.prefs.save();
                self.ed.toast(if on { tr("Objects and textures are reloaded when their files change", "Объекты и текстуры перезагружаются при изменении их файлов") } else { tr("Objects and textures are no longer reloaded by themselves", "Объекты и текстуры больше не перезагружаются сами") }.to_string());
            }
            Action::SetTileStreaming(on) => {
                self.prefs.tile_streaming = Some(on);
                self.prefs.save();
                self.stream_at = None;
                self.stream_set = None;
                self.ed.toast(if on { tr("Only the tiles round the camera are loaded; more load as you go there", "Загружены только тайлы вокруг камеры; остальные подгружаются, когда вы туда доходите") } else { tr("All tiles are loaded", "Загружены все тайлы") }.to_string());
            }
            Action::SetOmsiControls(on) => {
                self.prefs.omsi_controls = on;
                self.prefs.keys_set = if on { "omsi" } else { "mapper" }.into();
                self.prefs.save();
                self.ed.toast(if on {
                    tr("OMSI 2's editor: the middle button turns, the right button held and moved zooms, a right click goes there (Shift: menu); G moves the selection, N makes a new object, Enter confirms, the tile grid is on Shift+G", "Редактор OMSI 2: средняя кнопка вращает, правая зажатая с движением приближает, правый клик переходит туда (Shift: меню); G двигает выделенное, N создаёт объект, Enter подтверждает, сетка тайлов на Shift+G").to_string()
                } else {
                    tr("openMapper's own controls: the camera as chosen under Camera, the keys as in Help > Controls", "Собственное управление openMapper: камера как выбрано в «Камера», клавиши как в «Справка > Управление»").to_string()
                });
            }
            Action::SetKeySet(p) => {
                self.prefs.keys_set = p.id().to_string();
                // (OMSI 2's editor is its mouse and its keys together; the other two sets go
                // with openMapper's own mouse)
                self.prefs.omsi_controls = p == Preset::Omsi;
                self.prefs.save();
                self.ed.toast(match p {
                    Preset::Blender => tr("Blender's keys: G moves the selection, Shift+S scales it, X deletes, Tab edits the mesh, Shift+A adds an object, Shift+D duplicates, F3 searches. W A S D and Q E move the camera as they always do", "Клавиши Blender: G двигает выделенное, Shift+S масштабирует, X удаляет, Tab правит меш, Shift+A добавляет объект, Shift+D дублирует, F3 ищет. W A S D и Q E двигают камеру, как всегда"),
                    _ => tr("The keys as in Help > Controls", "Клавиши как в «Справка > Управление»"),
                }.to_string());
            }
            Action::SetCamTune(t) => {
                let t = t.sane();
                self.cam.fly_speed = t.fly_speed;
                self.cam.tune = t;
                self.prefs.cam_tune = t;
                self.prefs.save();
            }
            Action::SetGraphicsApi(a) => {
                self.prefs.graphics_api = a.code().to_string();
                self.prefs.save();
                self.ed.toast(tr("The graphics API changes the next time openMapper starts", "Графический API сменится при следующем запуске openMapper").to_string());
            }
            Action::SetCamera(c) => {
                self.prefs.camera = c;
                self.prefs.save();
            }
            Action::SetScale(z) => {
                self.prefs.ui_scale = z;
                self.prefs.save();
                if let Some(g) = &self.gfx {
                    g.egui_ctx.set_zoom_factor(z);
                }
            }
            Action::SetTheme(c) => {
                self.prefs.theme = c.code().to_string();
                self.prefs.save();
                if let Some(g) = &self.gfx {
                    c.apply(&g.egui_ctx);
                }
            }
            Action::Copy => {
                self.ed.copy(&self.lib);
            }
            Action::Cut => self.ed.cut(&self.lib),
            Action::Paste => self.ed.paste(&self.lib),
            Action::PasteAt(at) => {
                if at.is_some() {
                    self.ed.cursor = at;
                }
                self.ed.paste(&self.lib);
            }
            Action::SavedGroups => self.ui.groups.open = true,
            Action::Duplicate => self.ed.duplicate(&self.lib),
            Action::SelectAll => {
                if self.crossing_holds() {
                    self.crossing.select_all();
                } else {
                    self.ed.select_all();
                }
            }
            Action::BuildRoad => {
                if let Some(assets) = self.assets.as_mut() {
                    self.ed.confirm_road(assets, &self.lib);
                }
            }
            Action::FocusSelection => {
                if let (Some(sel), Some(doc)) = (self.ed.selected, &self.ed.doc) {
                    let p = match sel {
                        Sel::Object(k, id) => doc.object(k, id).map(|o| doc.object_world(k, o, false)),
                        Sel::Spline(k, id) => doc.spline(k, id).map(|s| omsi_geometry::SplineCurve::from_map(s, tile_origin(k)).point_at(s.length * 0.5)),
                        Sel::Attached(k, id) => crate::selection::attachment_first(doc, k, id).map(|f| f.pose.pos),
                    };
                    if let Some(p) = p {
                        self.cam.target = p;
                        self.cam.distance = self.cam.distance.min(120.0);
                    }
                }
            }
            Action::CrossingFrame => {
                // (the crossing, seen from above and close: its paths fill the view)
                if let Some((world, _)) = self.crossing_place() {
                    let span = self.crossing.span();
                    self.cam.target = world;
                    self.cam.distance = (span * 1.15).clamp(14.0, 220.0);
                }
            }
            Action::CrossingSaved(rel) => {
                // (only this object's files were written: read its model again, but not the
                // catalogue, the other models or the whole map)
                if let Some(roots) = &self.roots {
                    let (dir, _) = crate::editable::folder_of(roots, &rel);
                    if let Some(g) = &mut self.gfx {
                        g.renderer.forget_model(&rel, &dir);
                    }
                }
            }
            Action::Timetable => self.tt.open = !self.tt.open,
            Action::Traffic => self.traffic.open = !self.traffic.open,
            Action::Geo => self.geo.open = !self.geo.open,
            Action::Osm => self.osm.open = !self.osm.open,
            Action::Trace => self.trace.open = !self.trace.open,
            Action::GameCheck => self.game_check(),
            Action::Guide => self.guide.open = !self.guide.open,
            Action::Multiplayer => self.collab.open = !self.collab.open,
            Action::MapHistory => self.ui.vcs.open = true,
            Action::Updates => self.updater.window = true,
            Action::Export => self.export(),
            Action::ToggleFavourite(rel) => {
                self.prefs.toggle_favourite(&rel);
                self.ui.favourites = self.prefs.favourites.clone();
            }
            Action::RulePresets(list) => {
                self.prefs.rule_presets = list.clone();
                self.ui.rule_presets = list;
                self.prefs.save();
            }
            Action::UsedAsset(rel) => {
                self.prefs.push_recent_asset(&rel);
                self.ui.recent_assets = self.prefs.recent_assets.clone();
            }
            Action::ImportMapPicture => {
                let Some(file) = rfd::FileDialog::new().add_filter(tr("Pictures", "Картинки"), &["png", "jpg", "jpeg", "bmp", "tga", "webp", "gif"]).set_title(tr("Import the map's thumbnail", "Импорт картинки карты")).pick_file() else { return };
                if let Some(doc) = &self.ed.doc {
                    let done = image::open(&file).map_err(anyhow::Error::from).and_then(|img| {
                        let img = img.to_rgba8();
                        let crop = [0, 0, img.width(), img.height()];
                        save_map_picture(img, crop, &doc.dir.join("picture.jpg"))
                    });
                    match done {
                        Ok(()) => self.ed.toast(tr("The map's thumbnail is set: openOMSI shows it where maps are chosen.", "Картинка карты задана: openOMSI показывает её при выборе карты.")),
                        Err(e) => self.ed.error(format!("{}: {e}", tr("Could not use the picture", "Не удалось использовать картинку"))),
                    }
                }
            }
            Action::ViewPicture => self.snapshot = true,
            Action::MapSettings => self.map_settings.open = true,
            Action::Calendar => self.calendar.open = true,
            Action::SignalRoutes => self.signals.open = true,
            Action::Trolley => self.trolley.open = true,
            Action::Chrono => self.chrono.open = true,
            Action::OpenLines => self.tt.open = true,
            Action::OpenTraffic => self.traffic.open = true,
            Action::Depots => self.traffic.open_at("depots"),
            Action::SetMapCamera => {
                if let Some(doc) = self.ed.doc.as_mut() {
                    let p = self.cam.target.truncate();
                    let k = crate::doc::tile_of(p);
                    let l = p - tile_origin(k);
                    self.ed.history.push_snapshot(tr("Map camera", "Камера карты"), crate::history::Snapshot { global: Some((doc.global.clone(), doc.order.clone())), ..Default::default() });
                    doc.global.map_cam = vec![k.0 as f64, k.1 as f64, l.x, self.cam.target.z, l.y, self.cam.yaw, self.cam.pitch, self.cam.distance / 4.0];
                    doc.global_dirty = true;
                    self.ed.toast(tr("The map opens with this view from now on.", "Теперь карта открывается с этого вида."));
                }
            }
            Action::LookAt(p) => {
                if let Some(doc) = &self.ed.doc {
                    self.cam.target = DVec3::new(p.x, p.y, doc.ground(p));
                }
            }
            Action::SetGroundTexture(layer, detail, rel) => self.ed.set_ground_texture(layer, detail, &rel),
            Action::AddGroundTexture(rel) => {
                if let Some(doc) = self.ed.doc.as_mut() {
                    self.ed.history.begin(tr("Add ground texture", "Добавление текстуры земли"));
                    self.ed.history.touch_global(doc);
                    let detail = if rel.to_lowercase().contains("gras") { "Texture\\gras_det.bmp" } else { "Texture\\noise_low.bmp" };
                    doc.global.ground_textures.push(omsi_map::GroundTex { texture: rel, detail_texture: detail.into(), params: [8.0, 16.0, 4.0] });
                    doc.sync_mask_slots();
                    doc.global_dirty = true;
                    doc.global_rev = crate::doc::next_rev();
                    self.ed.history.commit();
                    self.ed.paint_layer = doc.global.ground_textures.len() - 1;
                    self.ed.set_tool(Tool::Paint);
                }
            }
        }
    }
}
