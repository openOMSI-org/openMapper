//! openMapper: a simple map editor for openOMSI.
//!
//! Needs an installed OMSI 2. Maps are read with openOMSI's own readers and saved in OMSI's
//! format into openOMSI's content folder; the original installation is never written to.

// (no console window behind the editor on Windows; one it is started from is used)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod autopaint;
mod camera;
mod check;
mod controls;
mod chrono_edit;
mod chrono_tt;
mod clipboard;
mod complete;
mod collab;
mod descriptions;
mod doc;
mod drive;
mod draw;
mod export;
mod gamecheck;
mod icon;
mod geo;
mod gizmo;
mod crossing_edit;
mod editable;
mod ed_lean;
mod editor;
mod end_snap;
mod gpu;
mod heightmap;
mod history;
mod hot;
mod hof;
mod i18n;
mod icons;
mod import;
mod import_image;
mod import3d;
mod install;
mod junction;
mod join;
mod lanes;
mod lanes_edit;
mod makers;
mod mapgroups;
mod merge;
mod meshedit;
mod meshops;
mod library;
mod logging;
mod models;
mod object_paths;
mod pbr_maker;
mod onground;
mod omsi_name;
mod osm;
mod osm_map;
mod osm_buildings;
mod osm_green;
mod osm_lines;
mod osm_water;
mod cjunction;
mod parallel;
mod path_rules;
mod bay;
mod pocket;
mod fork;
mod place;
mod presets;
mod plan;
mod plants;
mod render;
mod reshape;
mod road_maker;
mod roadpaint;
mod roads;
mod roundabout;
mod rows;
mod scaled;
mod script;
mod scripting;
mod selection;
mod shape;
mod shape_edit;
mod shape_fit;
mod signals;
mod sli;
mod stops;
mod street_model;
mod road_ends;
mod street_check;
mod ed_author;
mod ed_ground;
mod ed_snap;
mod ed_surface;
mod ed_walk;
mod ed_align;
mod ruler_area;
mod trolley;
mod trolley_kit;
mod trolley_preview;
mod trolley_style;
mod ui_trolley;
mod ui_trolley_set;
mod switches;
mod texts;
mod theme;
mod timetable;
mod traffic;
mod sysfont;
mod ui;
mod markdown;
mod mcp;
mod updater;
mod uv_grid;
mod vcs;
#[cfg(test)]
mod golden;
mod ui_assets;
mod ui_crossing;
mod ui_cjunction;
mod ui_edit;
mod ui_find;
mod ui_hof;
mod ui_toolbox;
mod ui_geo;
mod sample;
mod signal_maker;
mod ui_guide;
mod ui_calendar;
mod ui_collab;
mod ui_chrono;
mod ui_mapsettings;
mod ui_signals;
mod ui_menu;
mod ctx_menu;
mod mark_spline;
mod ui_markpaint;
mod ui_mesh;
mod ui_shape;
mod ui_minimap;
mod ui_merge;
mod ui_plan;
mod ui_osm;
mod ui_outliner;
mod ui_path_rules;
mod ui_palette;
mod ui_profile;
mod ui_uv;
mod ui_views;
mod ui_xform;
mod ui_pbr;
mod ui_roads;
mod ui_spline;
mod ui_tex;
mod ui_code;
mod ui_script;
mod ui_stops;
mod ui_sync;
mod ui_newmap;
mod trace;
mod ui_timetable;
mod ui_trace;
mod ui_vcs;
mod ui_traffic;

/// A program without a console of its own (Windows' GUI subsystem) writes its log and the
/// command line modes' output into the console it was started from, if any.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    // (ATTACH_PARENT_PROCESS)
    unsafe {
        AttachConsole(u32::MAX);
    }
}

fn main() {
    #[cfg(windows)]
    attach_console();
    logging::init("info,wgpu_core=warn,wgpu_hal=warn,naga=warn");
    // `openmapper --check path/to/global.cfg` checks a map and prints what it found
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).map(|a| a == "--check").unwrap_or(false) {
        let Some(cfg) = args.get(2) else {
            eprintln!("openmapper --check path/to/global.cfg");
            std::process::exit(2);
        };
        std::process::exit(check::cli(std::path::Path::new(cfg)));
    }
    // `openmapper --mcp [path/to/global.cfg] [--allow-edit]`: an MCP server on stdin / stdout
    // (with no map named, one is opened or made with its `open_map` / `new_map` tools)
    if args.get(1).map(|a| a == "--mcp").unwrap_or(false) {
        let rest: Vec<String> = args.iter().skip(2).map(|a| a.to_string_lossy().to_string()).collect();
        let cfg = rest.iter().find(|a| !a.starts_with("--")).map(std::path::PathBuf::from);
        std::process::exit(mcp::cli(cfg.as_deref(), rest.iter().any(|a| a == "--allow-edit")));
    }
    // `openmapper --export path/to/global.cfg out.zip` / `--import file` (no window)
    match (args.get(1).and_then(|a| a.to_str()), args.get(2), args.get(3)) {
        (Some("--export"), Some(cfg), Some(out)) => std::process::exit(export::cli_export(std::path::Path::new(cfg), std::path::Path::new(out))),
        (Some("--import"), Some(f), _) => std::process::exit(export::cli_import(std::path::Path::new(f))),
        // `openmapper --plan path/to/global.cfg out.svg`: a plan of the map
        (Some("--plan"), Some(cfg), Some(out)) => std::process::exit(plan::cli(std::path::Path::new(cfg), std::path::Path::new(out))),
        // `openmapper --icon out.png [size]`: the program's icon (for the packages)
        (Some("--icon"), Some(out), size) => std::process::exit(icon::cli(std::path::Path::new(out), size.and_then(|s| s.to_str()?.parse().ok()).unwrap_or(512))),
        _ => {}
    }
    // `openmapper path/to/global.cfg` opens that map
    logging::windowed();
    logging::watchdog();
    logging::stage("cleaning up after an update");
    updater::clean_up();
    logging::stage("creating the event loop");
    let open = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| p.is_file());
    let event_loop = match winit::event_loop::EventLoop::new() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("openMapper: {e}");
            std::process::exit(1);
        }
    };
    logging::stage("reading the settings and the installation");
    let mut app = app::App::new(open);
    logging::stage("opening the window");
    let ran = event_loop.run_app(&mut app);
    if let Err(e) = &ran {
        eprintln!("openMapper: {e}");
    }
    // The end of the program: everything that needed saving was saved in `App::exiting`.
    // Tearing the rest down in order (worker threads joined while one of them lets go of its
    // share of the window) crashed on Wayland in libwayland-client, so the process ends here.
    std::process::exit(if ran.is_ok() { 0 } else { 1 });
}
