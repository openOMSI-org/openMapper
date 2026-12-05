use super::edit::{self, Handle, Item, Selection};
use super::*;

/// A road as the stock files write one: a header, named parts, a texture's help text with
/// a block switched off by indenting it, a patchwork chain, a kerb of two strips meeting at
/// a corner, a lane each way and a rail of its own.
const ROAD: &str = "File created with StreetCreator v1.000\r\n\r\n---------------------------\r\n      Height Profiles\r\n---------------------------\r\n\r\n[heightprofile]\r\n-5.25\r\n5.25\r\n0.1\r\n0.1\r\n\r\n[texture]\r\nDDR_Asphalt_variety.bmp\r\n\r\n\t// Texture will be splitted longitudinally\r\n\t[patchwork_chain]\r\n\t{length of one segment in m}\r\n\r\n[patchwork_chain]\r\n5\r\nAABAC\r\n3111\r\n1100\r\n\r\n[texture]\r\nDDR-Kopfstein01.bmp\r\n\r\n[matl_alpha]\r\n1\r\n\r\nLeft kerb:\r\n\r\n[profile]\r\n1\r\n\r\n[profilepnt]\r\n-5.4\r\n0.25\r\n1.0\r\n0.3\r\n\r\n[profilepnt]\r\n-5.25\r\n0.25\r\n0.98\r\n0.3\r\n\r\n[profile]\r\n1\r\n\r\n[profilepnt]\r\n-5.25\r\n0.25\r\n0.98\r\n0.3\r\n\r\n[profilepnt]\r\n-5.25\r\n0.1\r\n0.94\r\n0.3\r\n\r\nLane:\r\n\r\n[profile]\r\n0\r\n\r\n[profilepnt]\r\n-5.25\r\n0.1\r\n0\r\n0.2\r\n\r\n[profilepnt]\r\n5.25\r\n0.1\r\n1\r\n0.2\r\n\r\n[path]\r\n0\r\n-1.75\r\n0.1\r\n3.5\r\n1\r\n\r\n[path_2]\r\n0\r\n1.75\r\n0.1\r\n3.5\r\n0\r\n0.5\r\n\r\n[rail_enh]\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n\r\n[halfcantwidth]\r\n0.75\r\n\r\n[friendlyname]\r\nNot read by the game\r\n";

fn road() -> Sli {
    Sli::from_bytes(ROAD.as_bytes())
}

#[test]
fn a_file_is_read_as_the_game_reads_it() {
    let s = road();
    assert_eq!(s.textures.len(), 2);
    assert_eq!(s.textures[0].file, "DDR_Asphalt_variety.bmp");
    // (the indented copy in the help text is not a keyword; the real one is)
    assert_eq!(s.textures[0].patchwork, Some(Patchwork { len: 5.0, chain: "AABAC".into(), weights: "3111".into(), invertable: "1100".into() }));
    assert!(s.textures[0].patchwork.as_ref().unwrap().valid());
    assert_eq!(s.textures[1].alpha, Some(1));
    assert_eq!(s.profiles.len(), 3);
    assert_eq!(s.profiles[0].tex, 1);
    assert_eq!(s.profiles[0].pts[0], Pnt { x: -5.4, h: 0.25, u: 1.0, v: 0.3 });
    assert_eq!(s.profiles[2].pts.len(), 2);
    assert_eq!(s.paths.len(), 2);
    assert_eq!(s.paths[0].dir, 1);
    assert_eq!(s.paths[1].extra, Some(0.5));
    assert_eq!(s.heights.len(), 1);
    assert_eq!(s.rails[0].vals.len(), 8);
    assert_eq!(s.half_cant(), Some(0.75));
    assert_eq!(s.profiles[0].label(), Some("Left kerb"));
    assert_eq!(s.profiles[2].label(), Some("Lane"));
}

#[test]
fn a_file_nothing_was_changed_in_is_written_back_byte_for_byte() {
    let s = road();
    assert!(s.untouched());
    assert_eq!(s.to_bytes(), ROAD.as_bytes());
    // (and its text the same, block by block)
    assert_eq!(s.to_text(), ROAD);
    // a file with LF only, no newline at the end, and a stray point before any profile
    let odd = "[profilepnt]\n1\n2\n3\n4\n[texture]\na.bmp\n[profile]\n0\n[profilepnt]\n0\n0\n0\n0.2\n[profilepnt]\n1\n0\n1\n0.2";
    let s = Sli::from_bytes(odd.as_bytes());
    assert_eq!(s.profiles[0].pts.len(), 2, "the stray point is dropped as the game drops it");
    assert_eq!(s.to_text(), odd);
}

#[test]
fn a_changed_block_is_written_anew_and_the_rest_as_it_was() {
    let mut s = road();
    s.profiles[2].pts[1].x = 6.0;
    assert!(!s.untouched());
    let text = s.to_text();
    // the lane's comment stays before it, its points are written anew
    assert!(text.contains("Lane:\r\n\r\n[profile]\r\n0\r\n\r\n[profilepnt]\r\n-5.25\r\n0.1\r\n0\r\n0.2\r\n\r\n[profilepnt]\r\n6\r\n0.1\r\n1\r\n0.2\r\n"), "{text}");
    // the help text, the kerb, the unknown block are where they were
    assert!(text.contains("\t// Texture will be splitted longitudinally\r\n\t[patchwork_chain]"));
    assert!(text.contains("[friendlyname]\r\nNot read by the game\r\n"));
    assert!(text.starts_with("File created with StreetCreator v1.000\r\n"));
    let back = Sli::parse(&text);
    assert_eq!(back.profiles[2].pts[1].x, 6.0);
    same_values(&s, &back);
}

/// Two files say the same to the game.
fn same_values(a: &Sli, b: &Sli) {
    let v = |s: &Sli| {
        (
            s.textures.iter().map(|t| t.v.clone()).collect::<Vec<_>>(),
            s.profiles.iter().map(|t| t.v.clone()).collect::<Vec<_>>(),
            s.paths.iter().map(|t| t.v.clone()).collect::<Vec<_>>(),
            s.heights.iter().map(|t| t.v).collect::<Vec<_>>(),
            s.rails.iter().map(|t| t.v.clone()).collect::<Vec<_>>(),
            s.holes.iter().map(|t| t.v.clone()).collect::<Vec<_>>(),
            s.settings.iter().map(|t| t.v).collect::<Vec<_>>(),
        )
    };
    assert_eq!(v(a), v(b));
}

#[test]
fn every_kind_of_block_survives_an_edit_and_a_second_reading() {
    let mut s = road();
    s.textures[0].by_length = true;
    s.textures[1].alpha = Some(2);
    s.paths[1].width = 3.25;
    s.rails[0].vals[3] = 4.5;
    s.set_setting(false, Some(12.0));
    s.set_only_editor(true);
    s.holes.push(El::new(Hole { pts: vec![[-1.0, 0.0, 0.5], [1.0, -0.5, 0.5]] }));
    s.rails.push(El::new(Rail { third: true, vals: vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6] }));
    let back = Sli::from_bytes(&s.to_bytes());
    same_values(&s, &back);
    assert!(back.textures[0].by_length);
    assert_eq!(back.length(), Some(12.0));
    assert!(back.only_editor());
    // (and a third time: what was written anew is read the same again)
    same_values(&back, &Sli::parse(&back.to_text()));
}

#[test]
fn a_texture_alpha_written_after_a_profile_goes_to_the_last_texture() {
    let text = "[texture]\na.bmp\n\n[profile]\n0\n\n[matl_alpha]\n2\n\n[profilepnt]\n0\n0\n0\n0.2\n";
    let mut s = Sli::from_bytes(text.as_bytes());
    assert_eq!(s.textures[0].alpha, Some(2));
    assert_eq!(s.to_bytes(), text.as_bytes());
    // set otherwise, the alpha is written once, with its texture, and read back so
    s.textures[0].alpha = Some(1);
    let back = Sli::parse(&s.to_text());
    assert_eq!(back.textures[0].alpha, Some(1), "{}", s.to_text());
    assert_eq!(s.to_text().matches("[matl_alpha]").count(), 1, "{}", s.to_text());
    // a change elsewhere leaves the alpha as it is, written once
    let mut s = Sli::from_bytes(text.as_bytes());
    s.profiles[0].pts[0].x = 1.0;
    let back = Sli::parse(&s.to_text());
    assert_eq!(back.textures[0].alpha, Some(2));
    assert_eq!(s.to_text().matches("[matl_alpha]").count(), 1, "{}", s.to_text());
}

#[test]
fn a_file_in_utf16_is_written_back_in_utf16() {
    let text = "Straße\r\n[texture]\r\nä.bmp\r\n";
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend(u.to_le_bytes());
    }
    let mut s = Sli::from_bytes(&bytes);
    assert_eq!(s.textures[0].file, "ä.bmp");
    assert_eq!(s.to_bytes(), bytes);
    s.textures[0].file = "ö.bmp".into();
    let out = s.to_bytes();
    assert_eq!(&out[..2], &[0xFF, 0xFE]);
    assert_eq!(Sli::from_bytes(&out).textures[0].file, "ö.bmp");
}

#[test]
fn new_blocks_go_after_their_kind_and_lanes_keep_their_numbers() {
    let mut s = road();
    s.paths.push(El::new(Path { kind: 1, x: 7.0, h: 0.25, width: 2.0, dir: 2, extra: None }));
    s.profiles.insert(1, El::new(Profile { tex: 0, pts: vec![Pnt { x: 0.0, h: 0.0, u: 0.0, v: 0.2 }, Pnt { x: 1.0, h: 0.0, u: 1.0, v: 0.2 }] }));
    let text = s.to_text();
    let back = Sli::parse(&text);
    same_values(&s, &back);
    assert_eq!(back.paths[2].x, 7.0);
    let new_path = text.find("[path]\r\n1\r\n7").unwrap();
    assert!(new_path > text.find("[path_2]").unwrap(), "the new lane comes after the others");
    assert!(new_path < text.find("[rail_enh]").unwrap());
    // a spline made anew is a whole file the game reads
    let n = Sli::starter();
    let t = n.to_text();
    assert!(t.ends_with("\r\n"));
    same_values(&n, &Sli::parse(&t));
}

#[test]
fn numbers_are_written_short_and_whole() {
    assert_eq!(num(0.1 + 0.2), "0.3");
    assert_eq!(num(-0.0), "0");
    assert_eq!(num(1e-7), "0.0000001");
    assert_eq!(num(3.5), "3.5");
    assert_eq!(num(-5.25), "-5.25");
    assert_eq!(num(0.16666667), "0.16666667");
    assert_eq!(edit::tidy(0.1 + 0.2), 0.3);
}

fn kerb() -> Sli {
    // a footway, a kerb face going down and the road: three strips meeting at two corners
    Sli::parse("[texture]\na.bmp\n[texture]\nb.bmp\n[profile]\n1\n[profilepnt]\n-3\n0.15\n0\n0.2\n[profilepnt]\n-1\n0.15\n1\n0.2\n[profile]\n1\n[profilepnt]\n-1\n0.15\n0\n0.2\n[profilepnt]\n-1\n0\n0.1\n0.2\n[profile]\n0\n[profilepnt]\n-1\n0\n0\n0.2\n[profilepnt]\n2.5\n0\n0.5\n0.2\n[profilepnt]\n6\n0\n1\n0.2\n[path]\n0\n1\n0\n3.5\n0\n[heightprofile]\n-1\n6\n0\n0\n")
}

fn sel(items: &[Item]) -> Selection {
    items.iter().copied().collect()
}

#[test]
fn a_corner_moves_with_the_corners_of_the_strips_joined_there() {
    let mut s = kerb();
    let hs = edit::handles(&s, &sel(&[Item::Vert(0, 1)]), true);
    assert!(hs.contains(&Handle::Pt(1, 0)), "the kerb face's top goes too: {hs:?}");
    assert!(!hs.contains(&Handle::Pt(1, 1)));
    edit::move_by(&mut s, &hs, -0.5, 0.0);
    assert_eq!((s.profiles[0].pts[1].x, s.profiles[1].pts[0].x), (-1.5, -1.5));
    // let go, the corner moves alone
    let hs = edit::handles(&s, &sel(&[Item::Vert(0, 1)]), false);
    assert_eq!(hs, vec![Handle::Pt(0, 1)]);
}

#[test]
fn raising_a_face_makes_slopes_of_its_neighbours_and_takes_its_lane_and_height_along() {
    let mut s = kerb();
    let face = sel(&[Item::Face(2, 1)]);
    let hs = edit::handles(&s, &face, true);
    assert!(hs.contains(&Handle::Pt(2, 1)) && hs.contains(&Handle::Pt(2, 2)));
    assert!(!hs.contains(&Handle::Pt(2, 0)));
    // the lane at x 1 stands on face (2, 0), not on the raised one
    assert!(!hs.contains(&Handle::Path(0)));
    edit::move_by(&mut s, &hs, 0.0, 0.5);
    assert_eq!(s.profiles[2].pts[0].h, 0.0);
    assert_eq!(s.profiles[2].pts[1].h, 0.5);
    // the height profile's right end sat on the corner at 6 m
    assert_eq!(s.heights[0].h1, 0.5);
    let mut s = kerb();
    let hs = edit::handles(&s, &sel(&[Item::Face(2, 0)]), true);
    assert!(hs.contains(&Handle::Path(0)), "the lane on the face goes with it");
    edit::move_by(&mut s, &hs, 0.0, 0.2);
    assert_eq!(s.paths[0].h, 0.2);
}

#[test]
fn turning_scaling_and_mirroring_keep_the_shape_true() {
    let mut s = kerb();
    let hs = edit::handles(&s, &sel(&[Item::Face(2, 0)]), false);
    let c = edit::centre(&s, &hs).unwrap();
    assert_eq!(c, (0.75, 0.0));
    edit::rotate(&mut s, &hs, c, std::f64::consts::FRAC_PI_2);
    let (a, b) = (s.profiles[2].pts[0], s.profiles[2].pts[1]);
    assert_eq!((a.x, a.h, b.x, b.h), (0.75, -1.75, 0.75, 1.75));
    let mut s = kerb();
    edit::scale(&mut s, &hs, c, 2.0, 1.0);
    assert_eq!((s.profiles[2].pts[0].x, s.profiles[2].pts[1].x), (-2.75, 4.25));
    // a whole strip mirrored still faces up: its points run left to right again
    let mut s = kerb();
    let hs = edit::handles(&s, &edit::select_strips(&s, &sel(&[Item::Face(2, 0), Item::Path(0)])), false);
    edit::mirror(&mut s, &hs, 0.0, true);
    let xs: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.x).collect();
    assert_eq!(xs, vec![-6.0, -2.5, 1.0]);
    assert_eq!(s.profiles[2].pts[0].u, 1.0, "the texture is mirrored with it");
    assert_eq!((s.paths[0].x, s.paths[0].dir), (-1.0, 1), "the lane on the other side goes the other way");
}

#[test]
fn duplicating_puts_a_copy_beside_and_deleting_cuts_strips() {
    let mut s = kerb();
    let picked = sel(&[Item::Face(0, 0), Item::Path(0)]);
    // (the footway from -3 to -1 and the lane at 1: 4 m across)
    assert_eq!(edit::width_of(&s, &picked), 4.0);
    let new = edit::duplicate(&mut s, &picked, 4.0, false);
    assert_eq!(new, sel(&[Item::Face(3, 0), Item::Path(1)]));
    assert_eq!(s.profiles[3].pts[0].x, 1.0);
    assert_eq!(s.profiles[3].tex, 1);
    assert_eq!(s.paths[1].x, 5.0);
    // mirrored to the other side
    let mut s = kerb();
    let new = edit::duplicate(&mut s, &sel(&[Item::Face(2, 1)]), 0.0, true);
    let p = match new.iter().next() {
        Some(Item::Face(p, _)) => *p,
        _ => panic!(),
    };
    assert_eq!(s.profiles[p].pts.iter().map(|q| q.x).collect::<Vec<_>>(), vec![-6.0, -2.5]);
    // deleting the road's middle face cuts its strip in two; a corner taken away joins the faces either side
    let mut s = kerb();
    edit::delete(&mut s, &sel(&[Item::Face(2, 0)]), true);
    assert_eq!(s.profiles.len(), 3);
    assert_eq!(s.profiles[2].pts.iter().map(|q| q.x).collect::<Vec<_>>(), vec![2.5, 6.0]);
    let mut s = kerb();
    edit::delete(&mut s, &sel(&[Item::Vert(2, 1)]), false);
    assert_eq!(s.profiles[2].pts.iter().map(|q| q.x).collect::<Vec<_>>(), vec![-1.0, 6.0]);
    // a joined corner taken away takes the points of every strip there; a strip of one point goes
    let mut s = kerb();
    edit::delete(&mut s, &sel(&[Item::Vert(0, 1)]), true);
    assert_eq!(s.profiles.len(), 1, "the footway and the kerb face had one point left each");
    assert_eq!(s.profiles[0].pts.len(), 3);
}

#[test]
fn splitting_and_extending_add_corners_in_the_right_places() {
    let mut s = kerb();
    let new = edit::split(&mut s, &sel(&[Item::Face(2, 0), Item::Face(2, 1)]));
    assert_eq!(new, sel(&[Item::Vert(2, 1), Item::Vert(2, 3)]));
    let xs: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.x).collect();
    assert_eq!(xs, vec![-1.0, 0.75, 2.5, 4.25, 6.0]);
    assert_eq!(s.profiles[2].pts[1].u, 0.25);
    let mut s = kerb();
    assert_eq!(edit::extend(&mut s, 2, 2, 1.0), Some(Item::Vert(2, 3)));
    assert_eq!((s.profiles[2].pts[3].x, s.profiles[2].pts[3].h), (7.0, 0.0));
    assert_eq!(edit::extend(&mut s, 2, 1, 1.0), None, "only from an end");
    let f = edit::new_face(&mut s, 0, 2.0);
    assert_eq!(f, Item::Face(3, 0));
    assert_eq!((s.profiles[3].pts[0].x, s.profiles[3].pts[1].x), (7.0, 9.0));
}

#[test]
fn a_texture_given_to_some_faces_cuts_their_strip_where_it_changes() {
    let mut s = kerb();
    let new = edit::assign_texture(&mut s, &sel(&[Item::Face(2, 1)]), 1);
    assert_eq!(s.profiles.len(), 4);
    assert_eq!((s.profiles[2].tex, s.profiles[3].tex), (0, 1));
    assert_eq!(s.profiles[2].pts.iter().map(|q| q.x).collect::<Vec<_>>(), vec![-1.0, 2.5]);
    assert_eq!(s.profiles[3].pts.iter().map(|q| q.x).collect::<Vec<_>>(), vec![2.5, 6.0]);
    assert_eq!(new, sel(&[Item::Face(3, 0)]));
    // the corner between them stays one: moved, both strips go
    let hs = edit::handles(&s, &sel(&[Item::Vert(2, 1)]), true);
    assert!(hs.contains(&Handle::Pt(3, 0)));
    // the whole strip given another texture stays one strip
    let mut s = kerb();
    edit::assign_texture(&mut s, &sel(&[Item::Face(2, 0), Item::Face(2, 1)]), 1);
    assert_eq!(s.profiles.len(), 3);
    assert_eq!(s.profiles[2].tex, 1);
}

#[test]
fn textures_removed_and_swapped_keep_every_strip_drawn_as_before() {
    let mut s = kerb();
    edit::swap_textures(&mut s, 0, 1);
    assert_eq!(s.textures[0].file, "b.bmp");
    assert_eq!((s.profiles[0].tex, s.profiles[2].tex), (0, 1));
    assert_eq!(edit::uses(&s, 1), 2);
    edit::remove_texture(&mut s, 0);
    assert_eq!(s.textures.len(), 1);
    assert!(s.profiles.iter().all(|p| p.tex == 0));
}

#[test]
fn the_texture_mapping_tools_set_u_by_length() {
    let mut s = kerb();
    let road = sel(&[Item::Face(2, 0), Item::Face(2, 1)]);
    assert_eq!(edit::uv_of(&s, &road), Some((0.0, 1.0, 0.2)));
    edit::uv_assign(&mut s, &road, 0.5, 2.0);
    let us: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.u).collect();
    assert_eq!(us, vec![0.5, 1.5, 2.5]);
    edit::uv_shift(&mut s, &road, -0.5);
    edit::uv_mirror(&mut s, &road);
    let us: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.u).collect();
    assert_eq!(us, vec![2.0, 1.0, 0.0]);
    edit::uv_fit(&mut s, &road);
    edit::uv_set_width(&mut s, &road, 0.5);
    let us: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.u).collect();
    assert_eq!(us, vec![0.0, 0.25, 0.5]);
    edit::uv_set_v(&mut s, &road, 0.1);
    assert!(s.profiles[2].pts.iter().all(|q| q.v == 0.1));
    assert!(s.profiles[0].pts.iter().all(|q| q.v == 0.2), "other faces keep theirs");
}

#[test]
fn height_profiles_follow_the_top_of_the_faces() {
    let s = kerb();
    let hs = edit::heights_from_faces(&s);
    // footway at 0.15 from -3 to -1, the road at 0 from -1 to 6 (the kerb face is a wall)
    assert_eq!(hs, vec![Height { x0: -3.0, x1: -1.0, h0: 0.15, h1: 0.15 }, Height { x0: -1.0, x1: 6.0, h0: 0.0, h1: 0.0 }]);
    assert_eq!(edit::ruler(&s), vec![-3.0, -1.0, 2.5, 6.0]);
}

#[test]
fn another_spline_merged_in_shares_textures_and_lies_beside() {
    let mut s = kerb();
    let other = Sli::parse("[texture]\nB.BMP\n[texture]\nc.bmp\n[profile]\n1\n[profilepnt]\n0\n0\n0\n0.2\n[profilepnt]\n2\n0\n1\n0.2\n[profile]\n0\n[profilepnt]\n2\n0\n0\n0.2\n[profilepnt]\n3\n0\n1\n0.2\n");
    let new = edit::merge(&mut s, &other);
    assert_eq!(s.textures.len(), 3);
    assert_eq!(s.profiles[3].tex, 2);
    assert_eq!(s.profiles[4].tex, 1, "B.BMP is the b.bmp it has");
    assert_eq!(s.profiles[3].pts[0].x, 6.0);
    assert_eq!(new.len(), 2);
    assert_eq!(edit::valid(&s, &sel(&[Item::Face(4, 0), Item::Face(4, 1), Item::Path(5)])), sel(&[Item::Face(4, 0)]));
}

#[test]
fn a_face_made_wider_pushes_the_road_beyond_it_along() {
    let mut s = kerb();
    // the road's first face, -1 to 2.5, made 4 m wide
    edit::set_width(&mut s, 2, 0, 4.0, true);
    let xs: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.x).collect();
    assert_eq!(xs, vec![-1.0, 3.0, 6.5]);
    assert_eq!(s.profiles[1].pts[0].x, -1.0, "the kerb on the left stays");
    assert_eq!(s.paths[0].x, 1.0, "the lane on the face stays where it was across");
    assert_eq!(s.heights[0].x1, 6.5);
    // without pushing, only its corner moves
    let mut s = kerb();
    edit::set_width(&mut s, 2, 0, 3.0, false);
    let xs: Vec<f64> = s.profiles[2].pts.iter().map(|q| q.x).collect();
    assert_eq!(xs, vec![-1.0, 2.0, 6.0]);
    assert_eq!(edit::surface_at(&s, -2.0), 0.15);
    assert_eq!(edit::surface_at(&s, 4.0), 0.0);
}

/// Every `.sli` under a folder (`OPENMAPPER_SLI_DIR`, e.g. an installation's `Splines`) is
/// written back byte for byte untouched, and read back the same after an edit of each kind.
#[test]
#[ignore]
fn every_spline_of_a_folder_survives_a_round_trip() {
    let Some(dir) = std::env::var_os("OPENMAPPER_SLI_DIR") else { return };
    let mut stack = vec![std::path::PathBuf::from(dir)];
    let mut n = 0;
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sli")) {
                let bytes = std::fs::read(&p).unwrap();
                let mut s = Sli::from_bytes(&bytes);
                assert_eq!(s.to_bytes(), bytes, "{}", p.display());
                same_values(&s, &Sli::from_bytes(&s.to_bytes()));
                if let Some(pr) = s.profiles.first_mut() && let Some(q) = pr.pts.first_mut() {
                    q.h = edit::tidy(q.h + 0.25);
                }
                if let Some(t) = s.textures.first_mut() {
                    t.alpha = Some(1);
                }
                if let Some(l) = s.paths.last_mut() {
                    l.width = edit::tidy(l.width + 0.5);
                }
                same_values(&s, &Sli::from_bytes(&s.to_bytes()));
                n += 1;
            }
        }
    }
    eprintln!("{n} splines");
}
