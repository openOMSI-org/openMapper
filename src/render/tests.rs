use super::*;

/// A frame's overlay always fits a graphics card's smallest buffer (256 MB): the paths
/// round a crossing once filled a 12 GB one, and the game ended with a wgpu error.
#[test]
fn an_overlay_fits_the_smallest_graphics_card() {
    let bytes = OVERLAY_POINTS * std::mem::size_of::<OverlayVertex>();
    assert!(bytes <= 256 * 1024 * 1024, "{bytes} bytes is more than a 256 MB buffer");
    // (and the paths round the crossing stay well inside it)
    assert!(NEIGHBOUR_POINTS * std::mem::size_of::<OverlayVertex>() <= 16 * 1024 * 1024);
}

/// Bad Hügelsdorf paints its ground in more than nine layers: those past the eighth were
/// left out, and the car park at Augustaplatz stood unpainted. The shader takes all the
/// layers the renderer hands it, and still compiles.
#[test]
fn the_terrain_shader_takes_every_ground_layer() {
    let src = format!("{COMMON}\n{}", include_str!("terrain.wgsl"));
    let module = wgpu::naga::front::wgsl::parse_str(&src).expect("terrain.wgsl parses");
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::all()).validate(&module).expect("terrain.wgsl validates");
    assert!(src.contains(&format!("layers: array<vec4<f32>, {GROUND_LAYERS}>")), "terrain.wgsl's Ground holds GROUND_LAYERS layers");
    assert!(GROUND_LAYERS > 9);
}

fn a_material(alpha: Alpha, texture: Option<&str>) -> Material {
    Material { texture: texture.map(PathBuf::from), color: [1.0; 4], alpha, glow: None }
}

/// Roads built on the builder's threads after the scene's key settled (a map whose files
/// are read quickly) brought materials the list collected before them did not hold: their
/// tile's chunk was drawn without bind groups for them, and the roads were not there. A
/// mesh bringing a material not put up yet makes the list stale, though the key is the same.
#[test]
fn a_spline_bringing_a_new_material_makes_the_materials_list_stale() {
    let pictures = HashMap::new();
    let (yard, street) = (a_material(Alpha::Opaque, Some("texture/Dvor2.jpg")), a_material(Alpha::Opaque, Some("texture/Doroga4.jpg")));
    let mut have: HashMap<MatKey, ()> = HashMap::new();
    have.insert(mat_key_with(&street, Alpha::Opaque), ());
    assert!(!brings_new_material(&have, &pictures, std::slice::from_ref(&street)));
    assert!(brings_new_material(&have, &pictures, &[street.clone(), yard.clone()]));
    // (collected for scene 7 with none such; a yard drive's mesh comes in: the key stays 7)
    assert!(!warm_list_stale((7, 0), (7, 0)));
    assert!(warm_list_stale((7, 0), (7, 1)));
    assert!(warm_list_stale((7, 1), (8, 1)));
    have.insert(mat_key_with(&yard, Alpha::Opaque), ());
    assert!(!brings_new_material(&have, &pictures, &[street, yard]));
}

#[test]
fn a_tinted_slot_keeps_blending() {
    let mut pictures = HashMap::new();
    pictures.insert(PathBuf::from("texture/white.bmp"), Alpha::Opaque);
    // (a glass panel gets its look from a tint and a picture that is opaque: the blend has
    // to stay, or it would be drawn as a white board)
    let tinted = Material { color: [1.0, 1.0, 1.0, 0.4], ..a_material(Alpha::Blend, Some("texture/white.bmp")) };
    assert_eq!(effective_alpha(&tinted, &pictures), Alpha::Blend);
    // (and the water: a colour of its own with no picture at all)
    let water = Material { texture: None, color: [0.22, 0.38, 0.45, 0.72], alpha: Alpha::Blend, glow: None };
    assert_eq!(effective_alpha(&water, &pictures), Alpha::Blend);
}

#[test]
fn a_blended_slot_with_nothing_to_fade_by_is_drawn_opaque() {
    let mut pictures = HashMap::new();
    pictures.insert(PathBuf::from("texture/arrow.png"), Alpha::Test);
    pictures.insert(PathBuf::from("texture/sign.bmp"), Alpha::Opaque);
    pictures.insert(PathBuf::from("texture/glass.tga"), Alpha::Blend);
    // (a sign panel or marking whose picture is 255 throughout: drawn opaque, so it writes
    // depth and the surfaces drawn after it cannot eat it in bands)
    assert_eq!(effective_alpha(&a_material(Alpha::Blend, Some("texture/sign.bmp")), &pictures), Alpha::Opaque);
    // (a picture missing from the content: bare, as Omsi.exe leaves it, and never faded)
    assert_eq!(effective_alpha(&a_material(Alpha::Blend, Some("texture/missing.bmp")), &pictures), Alpha::Opaque);
    // (a hard-edged picture: cut out, so its solid part writes depth and the rest is discarded)
    assert_eq!(effective_alpha(&a_material(Alpha::Blend, Some("texture/arrow.png")), &pictures), Alpha::Test);
    // (a picture with a real fade stays blended: glass, a soft shadow, a feathered border)
    assert_eq!(effective_alpha(&a_material(Alpha::Blend, Some("texture/glass.tga")), &pictures), Alpha::Blend);
    // (a slot that already says opaque or cut out is left as it says)
    assert_eq!(effective_alpha(&a_material(Alpha::Opaque, Some("texture/arrow.png")), &pictures), Alpha::Opaque);
    assert_eq!(effective_alpha(&a_material(Alpha::Test, Some("texture/glass.tga")), &pictures), Alpha::Test);
}

#[test]
fn a_merged_chunk_groups_its_parts_by_the_mode_they_are_drawn_with() {
    // (draw_mesh looks a merged part up by the mode it is really drawn with. Grouped by
    // the slot's own mode instead, a part whose picture changes the mode would be left
    // out of the bind groups and not drawn at all.)
    let mut pictures = HashMap::new();
    pictures.insert(PathBuf::from("texture/sign.bmp"), Alpha::Opaque);
    let mat = Material { texture: Some(PathBuf::from("texture/sign.bmp")), color: [1.0; 4], alpha: Alpha::Blend, glow: None };
    let mesh = MeshData { ranges: vec![(0, 3, 0)], indices: vec![0, 1, 2], one_sided: true, ..Default::default() };
    let mats = [mat];
    let aabb = Aabb::EMPTY;
    let (merged, materials, _) = merge_meshes(&[(&mesh, &mats, aabb)], &pictures);
    assert_eq!(materials.len(), 1);
    // the slot the draw loop will look for is the effective one
    let want = mat_key_with(&materials[0], effective_alpha(&materials[0], &pictures));
    assert_eq!(want.alpha, 0, "a picture with no transparency is drawn opaque");
    assert_eq!(merged.ranges[0].2, 0, "the merged part is in the first slot");
}

#[test]
fn the_key_of_a_material_follows_the_mode_it_is_drawn_with() {
    let m = a_material(Alpha::Blend, Some("texture/bus.bmp"));
    assert_eq!(mat_key_with(&m, Alpha::Blend).alpha, 2);
    assert_eq!(mat_key_with(&m, Alpha::Test).alpha, 1);
    assert_eq!(mat_key_with(&m, Alpha::Opaque).alpha, 0);
    // (the rest of the key is the same: the texture, the glow and the colour)
    let k = mat_key(&m);
    assert_eq!(k.texture, mat_key_with(&m, Alpha::Test).texture);
    assert_eq!(k.color, mat_key_with(&m, Alpha::Test).color);
}

#[test]
fn a_merged_chunk_keeps_the_one_sidedness_of_its_parts() {
    // (a tile's chunk merges the splines drawn near it into one draw, and the merged mesh
    // is what the draw loop sees: it has to carry the flag its parts had. Begun from
    // `MeshData::default()` it was two-sided, so every merged spline - which is most of
    // them - was still drawn from both sides.)
    let one = MeshData { one_sided: true, ..Default::default() };
    let mut two = one.clone();
    two.one_sided = false;
    let aabb = Aabb::EMPTY;
    let mats: [Material; 0] = [];
    let (merged, _, _) = merge_meshes(&[(&one, &mats, aabb), (&one, &mats, aabb)], &HashMap::new());
    assert!(merged.one_sided, "merged one-sided parts came out two-sided");
    // (one two-sided part makes the whole draw two-sided: they share one pipeline)
    let (merged, _, _) = merge_meshes(&[(&one, &mats, aabb), (&two, &mats, aabb)], &HashMap::new());
    assert!(!merged.one_sided, "a two-sided part was merged into a one-sided draw");
    // (nothing to merge is nothing to cull)
    let (merged, _, _) = merge_meshes(&[], &HashMap::new());
    assert!(!merged.one_sided);
}

#[test]
fn a_one_sided_mesh_is_drawn_with_the_pipeline_that_culls_the_back() {
    // (the four pipelines a setter picks from are, in order: two-sided, two-sided blended,
    // one-sided, one-sided blended, so a one-sided mesh takes the last two)
    for blend in [false, true] {
        let two = pipeline_index(false, blend);
        let one = pipeline_index(true, blend);
        assert!(one > two, "a one-sided mesh takes a later pipeline than a two-sided one");
        assert_eq!(one % 2 == 1, blend, "the blended pipeline is the odd one");
    }
    assert_eq!([pipeline_index(false, false), pipeline_index(false, true), pipeline_index(true, false), pipeline_index(true, true)], [0, 1, 2, 3]);
}

#[test]
fn an_editor_only_spline_is_seen_with_the_switch_on() {
    // (`invis_street.sli` is `[onlyeditor]` with a 3 m profile and AI paths: `technical`.
    // Its strip is drawn by Omsi.exe's editor and never by the game, so it has to go by
    // the "what the game does not show" switch - and be seen at all with it on.)
    let mut extras = FrameExtras::default();
    assert!(spline_hidden(true, &extras), "an invisible street is out of the view by default");
    extras.show_technical = true;
    assert!(!spline_hidden(true, &extras), "and is drawn with the editor's switch on");
    let lanes = FrameExtras { show_technical: true, lanes_drawn: true, ..Default::default() };
    assert!(spline_hidden(true, &lanes), "but not under the lanes drawn as lines (#66)");
    assert!(!spline_hidden(false, &lanes));
    // (the roads' own layer still takes it away, as it takes every spline)
    extras.hide[2] = true;
    assert!(spline_hidden(true, &extras));
    assert!(spline_hidden(false, &extras), "the roads' layer hides ordinary roads too");
    // (an ordinary road is never held back by the editor switch)
    assert!(!spline_hidden(false, &FrameExtras::default()));
}

#[test]
fn an_invisible_street_shares_its_tile_and_a_road_casts_the_shadow() {
    // (a road goes in the tile's shadowed mesh)
    assert_eq!(spline_batch(false, false, true), Some(false));
    // (`invis_street.sli`: one mesh with the tile's other editor-only splines, and that
    // mesh is not the one the shadow pass draws — `Some(true)` is the editor batch)
    assert_eq!(spline_batch(true, false, true), Some(true));
    assert!(spline_batch(true, false, true).unwrap());
    // (picked: drawn on its own, so the tint can be its alone)
    assert_eq!(spline_batch(true, true, true), None);
    assert_eq!(spline_batch(false, true, true), None);
    // (no mesh yet: nothing to merge)
    assert_eq!(spline_batch(true, false, false), None);
}
