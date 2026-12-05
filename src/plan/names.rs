//! What a texture or a file's name says it is: a carriageway, a pavement, grass, water, a
//! house, a tree, a street sign. The words are those of openOMSI's city map
//! (`omsi_scene::mapgen` and `open`), so the plan and the game's own map agree.

use super::geom::Class;

fn has_any(name: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| name.contains(k))
}

fn stem(file: &str) -> String {
    file.replace('\\', "/").to_ascii_lowercase()
}

fn base(n: &str) -> &str {
    n.rsplit('/').next().unwrap_or(n)
}

/// A texture of a carriageway, a pavement, grass, or none of them.
pub fn paving_of(texture: &str) -> Option<Class> {
    let n = stem(texture);
    let b = base(&n);
    if has_any(b, &["gruen", "grün", "gras", "rasen", "wiese", "lawn"]) {
        return Some(Class::Green);
    }
    if has_any(b, &["gehweg", "gw_", "sidewalk", "pavement", "trottoir", "bordst", "kerb", "curb", "fussweg", "fußweg", "footpath", "plaster_gw", "radweg", "cycle", "str_side", "side1", "side2", "sdwk"]) {
        return Some(Class::Foot);
    }
    if road_surface_name(texture) || has_any(b, &["asphalt", "asph", "teer", "tarmac", "fahrbahn", "kopfstein", "cobble", "pflaster", "beton", "concrete", "parkpl"]) {
        return Some(Class::Road);
    }
    None
}

pub fn water_name(texture: &str) -> bool {
    let n = stem(texture);
    let b = base(&n);
    has_any(b, &["wasser", "water", "fluss", "river", "bach", "kanal", "canal", "see_", "lake", "teich", "pond", "havel", "spree"]) && !has_any(b, &["rinne", "gully", "puddle", "pfuetze", "drain"])
}

/// What a `[groundtex]` painted on the terrain is, by its name: paving (asphalt, cobbles,
/// gravel), water, or (grass, sand, earth, a name that says nothing) none of them.
pub fn ground_of(texture: &str) -> Option<Option<Class>> {
    let n = stem(texture);
    let b = base(&n);
    if water_name(texture) {
        return Some(Some(Class::Water));
    }
    if has_any(b, &["gras", "wiese", "rasen", "lawn", "moos", "moss", "wald", "forest", "laub", "nadel", "sand", "erde", "dirt", "earth", "acker", "feld", "field", "snow", "schnee", "rock", "fels"]) {
        return Some(None);
    }
    match paving_of(texture) {
        Some(Class::Green) => Some(None),
        Some(_) => Some(Some(Class::Ground)),
        None if has_any(b, &["schotter", "kies", "gravel", "platten", "pflaster", "kopfstein", "split", "asph", "beton", "concrete", "str_", "road", "weg"]) => Some(Some(Class::Ground)),
        None => None,
    }
}

/// The same told by a texture's mean colour (red, green, blue, 0 to 1) where its name says
/// nothing: grey is paving, blue water, the rest none.
pub fn ground_by_colour(c: [f32; 3]) -> Option<Class> {
    let (r, g, b) = (c[0], c[1], c[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
    if b > r * 1.15 && b > g * 1.05 && sat > 0.2 {
        Some(Class::Water)
    } else if sat < 0.12 && max > 0.2 {
        Some(Class::Ground)
    } else {
        None
    }
}

/// A file named as a road's surface (whole words of its name: `StreetLight` is no road).
pub fn road_surface_name(file: &str) -> bool {
    let n = stem(file);
    let b = base(&n);
    let stem = b.rsplit_once('.').map(|(s, _)| s).unwrap_or(b);
    let tokens: Vec<&str> = stem.split(|c: char| !c.is_ascii_alphanumeric() && c != 'ß').filter(|t| !t.is_empty()).collect();
    let excludes = ["light", "lamp", "sign", "schild", "rail", "track", "gleis", "tram", "strab", "wire", "mast", "wall", "fence", "leitplanke", "gehweg", "side", "bord", "pavement", "fahrrad", "radweg", "cycle", "parking", "parkplatz", "gruen", "gras", "trottoir", "pieton"];
    if tokens.iter().any(|t| excludes.iter().any(|x| t.contains(x))) {
        return false;
    }
    stem.starts_with("str_") || tokens.iter().any(|t| ["str", "strasse", "straße", "road", "roads", "street", "streets", "fahrbahn", "pflaster", "kopfstein", "cobble", "route", "routes", "rue", "chaussee", "bitume"].contains(t) || t.starts_with("asph"))
}

/// Objects that are no house however big they are (street furniture, vehicles, walls,
/// bridges, the ground itself...).
pub fn never_a_house(file: &str) -> bool {
    let n = stem(file);
    let (dir, b) = n.rsplit_once('/').unwrap_or(("", &n));
    let mut words = n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    has_any(&n, &["/streetobjects", "/verkehrszeichen", "/trees", "/static_vehicles", "/animals", "/agriculture", "/generic/", "/vegetation", "/terrain"])
        || words.any(|w| {
            matches!(w, "bus" | "buses" | "car" | "cars" | "truck" | "trucks" | "lkw" | "pkw" | "tram" | "trams" | "wall" | "walls" | "mur" | "murs" | "mauer" | "fence" | "abri" | "abribus" | "shelter" | "shelters" | "statique" | "statiques" | "static" | "vehicle" | "vehicles" | "fahrzeug" | "fahrzeuge" | "busstop" | "haltestelle") || w.ends_with("bus")
        })
        || has_any(dir, &["vehicule", "vehicle", "fahrzeug", "statique", "busstop", "haltestelle", "wartehalle"])
        || has_any(
            b,
            &[
                "bruecke", "brücke", "bridge", "viadukt", "viaduct", "tunnel", "mauer", "wall", "zaun", "fence", "laerm", "lärm", "noise", "baum", "tree", "hecke", "hedge", "busch", "bush", "gleis", "track", "mast", "lampe", "lamp", "ampel", "signal", "schild", "sign", "dummy", "helper", "invis", "unsicht", "kreuzung", "crossing", "junction", "strasse", "straße", "road", "parkplatz", "parking", "haltestelle", "busstop", "wartehalle", "shelter", "terrain", "boden", "ground", "wiese", "wald", "forest", "water", "wasser", "berg", "felsen", "rock", "pkw", "lkw", "_car", "vehicle", "fahrzeug", "bus_", "tram", "strab", "zug", "train", "oberleitung", "catenary", "wire", "kabel", "pole", "embankment", "damm", "fountain", "brunnen", "arbor", "waterside", "backdrop",
            ],
        )
}

pub fn tree_name(file: &str) -> bool {
    let n = stem(file);
    let b = base(&n);
    has_any(&n, &["/trees/", "/baeume/", "/bäume/", "/vegetation/", "/pflanzen/"])
        || has_any(b, &["baum", "tree", "busch", "bush", "strauch", "hecke", "hedge", "tanne", "fichte", "kiefer", "birke", "eiche", "linde", "buche", "ahorn", "kastanie", "pappel", "weide", "pine", "spruce", "birch", "oak", "maple", "poplar", "willow", "conifer", "shrub"])
}

/// A street name sign (its first text is the street's name).
pub fn is_street_sign(file: &str) -> bool {
    let f = file.to_ascii_lowercase().replace(['\\', '_', ' ', '-'], "");
    let name = f.rsplit('/').next().unwrap_or(&f);
    ["streetsign", "streetname", "strschild", "strassenschild", "straßenschild", "strassenname", "roadsignname", "roadname"].iter().any(|k| name.contains(k))
}

/// A name plate of some other kind (an add-on's sign).
pub fn is_plate(file: &str) -> bool {
    let f = file.to_ascii_lowercase();
    ["schild", "sign", "name", "plate", "tafel"].iter().any(|k| f.contains(k))
}

/// A sign's text without the codes its script reads ("F_Hamburger Str": the plate's face).
pub fn clean_sign_text(text: &str) -> String {
    let t = text.trim();
    let mut c = t.chars();
    let t = match (c.next(), c.next()) {
        (Some(a), Some('_')) if a.is_ascii_alphabetic() => &t[2..],
        _ => t,
    };
    t.replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text that reads as a street's name ("Hauptstraße", "ul. Piotrkowska"), not a stop's
/// or a crossing's ("U Rathaus Spandau", "Heerstr/Wilhelmstr").
pub fn street_name_of(text: &str) -> Option<String> {
    let cleaned = clean_sign_text(text);
    let t = cleaned.trim_matches(|c: char| c == '"' || c == '\'');
    if t.contains('/') || t.contains('|') || t.chars().filter(|c| c.is_alphabetic()).count() < 4 || t.chars().count() > 48 {
        return None;
    }
    let lower = t.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| c.is_whitespace() || c == '-' || c == ',').filter(|w| !w.is_empty()).collect();
    let first = *words.first()?;
    let last = *words.last()?;
    let ends = [
        "straße", "strasse", "str.", "str", "weg", "allee", "platz", "damm", "ring", "chaussee", "gasse", "ufer", "steig", "pfad", "zeile", "promenade", "markt", "brücke", "bruecke", "steinweg", "straat", "laan", "plein", "gracht", "gatan", "gata", "vägen", "vej", "gade", "veien", "road", "rd", "rd.", "street", "st", "st.", "lane", "avenue", "ave", "drive", "way", "close", "crescent", "hill", "place", "square", "terrace", "grove", "gardens", "row", "walk", "parade", "broadway", "boulevard", "highway", "bypass", "mews", "court", "rue", "via", "viale", "piazza", "calle", "avenida", "rua", "strada", "bulevar",
    ];
    let starts = ["rue", "avenue", "boulevard", "chemin", "via", "viale", "piazza", "calle", "avenida", "rua", "ul.", "ul", "ulica", "aleja", "al.", "plac", "ulice", "náměstí", "třída", "улица", "ул.", "проспект", "пр.", "шоссе", "переулок", "бульвар", "площадь", "вулиця", "вул."];
    let ok = words.len() >= 2 && (ends.contains(&last) || starts.contains(&first))
        || ends.iter().any(|e| e.len() >= 4 && last.len() > e.len() + 2 && last.ends_with(e))
        || (last.len() > 5 && (last.ends_with("str") || last.ends_with("str.")))
        || words.iter().any(|w| ["utca", "út", "útja", "ulica", "улица", "проспект", "шоссе", "переулок"].contains(w));
    let station = ["u", "s", "s+u", "u+s", "bf", "bf.", "bhf", "bhf.", "hbf"].contains(&first);
    (ok && !station).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_are_told_apart_as_the_game_map_tells_them() {
        assert_eq!(paving_of("Splines\\texture\\gehweg_1.bmp"), Some(Class::Foot));
        assert_eq!(paving_of("asphalt_rissig.jpg"), Some(Class::Road));
        assert_eq!(paving_of("str_2spur.bmp"), Some(Class::Road));
        assert_eq!(paving_of("Rasenkante.bmp"), Some(Class::Green));
        assert_eq!(paving_of("schotter.bmp"), None);
        assert!(water_name("havel_wasser.dds") && !water_name("gully.bmp"));
        assert!(!road_surface_name("StreetLight.sli"));
        assert_eq!(ground_of("Texture\\str_asphdrk.bmp"), Some(Some(Class::Ground)));
        assert_eq!(ground_of("Sceneryobjects\\Railroad_MC\\texture\\Schotter.bmp"), Some(Some(Class::Ground)));
        assert_eq!(ground_of("texture\\gras.bmp"), Some(None));
        assert_eq!(ground_of("Texture\\noise_low.bmp"), None);
        assert_eq!(ground_by_colour([0.4, 0.4, 0.42]), Some(Class::Ground));
        assert_eq!(ground_by_colour([0.3, 0.5, 0.2]), None);
    }

    #[test]
    fn street_names_and_stop_names_are_told_apart() {
        assert_eq!(street_name_of("F_Hamburger Str").as_deref(), Some("Hamburger Str"));
        assert!(street_name_of("Westerwaldstraße").is_some());
        assert!(street_name_of("U Rathaus Spandau").is_none());
        assert!(street_name_of("Heerstr/Wilhelmstr").is_none());
        assert!(is_street_sign("Sceneryobjects\\Verkehrszeichen\\Strassenschild_1.sco"));
        assert!(never_a_house("Sceneryobjects\\Generic\\bus_stop.sco"));
        assert!(tree_name("Sceneryobjects\\Trees\\Linde_gross.sco"));
    }
}
