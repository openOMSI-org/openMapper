//! A plan of the map (File > Export a plan of the map): its ground, water, roads with their
//! pavements and verges, junctions and streets laid as objects, tracks, wires, houses, trees,
//! the bus lines' ways, the stops and the street names, seen from above at a scale, with a
//! legend, a scale bar and north. Saved as an SVG made to be edited further (a layer per kind
//! of thing) or as a PNG, in a style of its own (`style`), shown first in the window
//! `ui_plan`. To share with players or print.
//!
//! `gather` reads the map into shapes once, `scene` lays them on the page in a style, `svg`
//! and `raster` write the page.

pub mod gather;
pub mod geom;
mod names;
pub mod raster;
pub mod scene;
pub mod style;
pub mod svg;

use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

use crate::doc::Document;

pub use gather::{Input, PlanData};
pub use scene::Area;
pub use style::PlanStyle;

/// The map's whole plan in a style, as SVG (read on this thread).
#[cfg(test)]
pub fn svg_of(doc: &Document, roots: &[PathBuf], st: &PlanStyle) -> String {
    let d = gather::build(&Input::of(doc, roots), &|_| {});
    svg::write(&scene::compose(&d, st, &Area::Whole))
}

/// A style by a preset's or a saved style's name, or from a style file (`.json`).
pub fn style_named(name: &str) -> Option<PlanStyle> {
    let n = name.trim();
    if n.to_ascii_lowercase().ends_with(".json") {
        return std::fs::read_to_string(n).ok().and_then(|s| serde_json::from_str(&s).ok());
    }
    let key = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    style::presets().into_iter().chain(style::load_saved()).find(|s| key(&s.name) == key(n) || key(&s.name).contains(&key(n)))
}

/// `openmapper --plan path/to/global.cfg out.svg` (or `out.png`; no window). The style is
/// `OPENMAPPER_PLAN_STYLE` (a preset's name, a saved style's, or a `.json` file), the
/// picture's resolution `OPENMAPPER_PLAN_DPI` (150).
pub fn cli(cfg: &Path, out: &Path) -> i32 {
    let prefs = crate::install::Prefs::load();
    let Some(omsi) = crate::install::find_omsi_root(&prefs) else {
        eprintln!("no OMSI 2 installation found");
        return 2;
    };
    let roots = crate::install::Roots::new(omsi);
    let st = match std::env::var("OPENMAPPER_PLAN_STYLE") {
        Ok(n) => match style_named(&n) {
            Some(s) => s,
            None => {
                eprintln!("no plan style {n}");
                return 2;
            }
        },
        Err(_) => PlanStyle::default(),
    };
    let doc = match Document::load(&roots, cfg, |_| {}) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{}: {e}", cfg.display());
            return 2;
        }
    };
    let t0 = std::time::Instant::now();
    let d = gather::build(&Input::of(&doc, &omsi_cfg::content_roots()), &|_| {});
    let sc = scene::compose(&d, &st, &Area::Whole);
    log::info!("plan: {} ground shapes, {} houses, {} trees, {} tracks, {} stops, {} street names, {} types unread, {:.1} s", d.areas.len(), d.buildings.len(), d.trees.len(), d.rails.len(), d.stops.len(), d.streets.len(), d.missing, t0.elapsed().as_secs_f64());
    let png = out.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let bytes = if png {
        let dpi = std::env::var("OPENMAPPER_PLAN_DPI").ok().and_then(|v| v.parse().ok()).unwrap_or(150.0);
        match raster::png(&sc, dpi) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        }
    } else {
        svg::write(&sc).into_bytes()
    };
    match std::fs::write(out, bytes) {
        Ok(()) => {
            println!("{}", out.display());
            0
        }
        Err(e) => {
            eprintln!("{}: {e}", out.display());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::tests::flat_map;

    #[test]
    fn a_plan_of_a_map_names_each_pair_of_stops_once() {
        let mut doc = flat_map(2);
        doc.global.friendly_name = "Town & Country".into();
        doc.tiles.get_mut(&(1, 0)).unwrap().water = Some([5.0; 4]);
        let s = svg_of(&doc, &[], &PlanStyle::default());
        assert!(s.contains("<svg") && s.trim_end().ends_with("</svg>"));
        assert!(s.contains("Town &amp; Country"));
        // (the flat ground lies under the water all over its tile)
        assert!(s.contains(r#"<g id="water""#) && s.contains("#a9cfe8"));
    }

    #[test]
    fn styles_are_found_by_name() {
        assert_eq!(style_named("blueprint").map(|s| s.font), Some(style::Font::Mono));
        assert!(style_named("transit").is_some());
        assert!(style_named("no such style").is_none());
    }
}
