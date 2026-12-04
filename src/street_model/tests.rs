use super::*;

fn way(id: i64, tags: &[(&str, &str)], pts: &[(f64, f64)], nodes: &[i64]) -> RawWay {
    RawWay { id, tags: tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), nodes: nodes.to_vec(), pts: pts.iter().map(|p| DVec2::new(p.0, p.1)).collect() }
}

#[test]
fn a_noisy_straight_street_is_one_smooth_line() {
    // OSM nodes zig-zagging ±0.8 m around a straight line every 7 m
    let pts: Vec<DVec2> = (0..30).map(|i| DVec2::new(i as f64 * 7.0, if i % 2 == 0 { 0.8 } else { -0.8 })).collect();
    let s = fit(&pts, 1);
    assert!(max_break(&s) < 0.01 && max_gap(&s) < 0.01, "{s:?}");
    // no wobble: the curvature changes sign at most a couple of times
    let signs: Vec<f64> = s.iter().filter(|x| x.radius != 0.0).map(|x| x.radius.signum()).collect();
    let flips = signs.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(flips <= 2, "{flips} flips: {s:?}");
}

#[test]
fn a_corner_gets_at_least_the_class_radius_when_its_legs_allow() {
    let pts = [DVec2::new(0.0, 0.0), DVec2::new(0.0, 80.0), DVec2::new(80.0, 80.0)];
    let s = fit(&pts, 1);
    assert!(max_break(&s) < 0.01);
    let arc = s.iter().find(|x| x.radius != 0.0).expect("an arc");
    assert!(arc.radius.abs() >= 15.0 - 1e-6, "{arc:?}");
    // a short-legged yard corner is still rounded, never left sharp
    let pts = [DVec2::new(0.0, 0.0), DVec2::new(0.0, 7.0), DVec2::new(9.0, 7.0), DVec2::new(9.0, 30.0)];
    let s = fit(&pts, 2);
    assert!(max_break(&s) < 0.01, "{s:?}");
}

#[test]
fn two_one_way_ways_make_one_divided_street_and_sidewalks_are_absorbed() {
    let ways = vec![
        way(1, &[("highway", "secondary"), ("oneway", "yes"), ("name", "A")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "secondary"), ("oneway", "yes"), ("name", "A")], &[(200.0, 12.0), (0.0, 12.0)], &[3, 4]),
        way(3, &[("highway", "footway")], &[(0.0, 22.0), (200.0, 22.0)], &[5, 6]),
        way(4, &[("highway", "footway")], &[(100.0, -40.0), (100.0, 60.0)], &[7, 8]),
    ];
    let net = network(&ways);
    assert_eq!(net.streets.len(), 1, "{:?}", net.streets);
    let s = &net.streets[0];
    assert!(!s.oneway && (s.median - 12.0).abs() < 0.5, "{s:?}");
    assert!(s.axis.iter().all(|p| (p.y - 6.0).abs() < 0.5));
    assert_eq!(net.sidewalks.len(), 1);
    // the footway across the street: two paths ending at the corridor's edge, and a crossing
    assert_eq!(net.paths.len(), 2, "{:?}", net.paths);
    let c = net.corridor(0);
    assert!(net.paths.iter().flatten().all(|p| (p.y - 6.0).abs() >= c - 1.01), "{c} {:?}", net.paths);
    assert_eq!(net.crossings.len(), 1);
}

/// A divided main road, its eastbound carriageway joined by a slip road from the south at
/// x = 200 (and its westbound one not).
fn merge_ways() -> Vec<RawWay> {
    vec![
        way(1, &[("highway", "primary"), ("oneway", "yes")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "primary"), ("oneway", "yes")], &[(200.0, 0.0), (400.0, 0.0)], &[2, 3]),
        way(3, &[("highway", "primary"), ("oneway", "yes")], &[(400.0, 15.0), (0.0, 15.0)], &[4, 5]),
        way(4, &[("highway", "primary_link"), ("oneway", "yes")], &[(20.0, -90.0), (90.0, -50.0), (150.0, -15.0), (200.0, 0.0)], &[6, 7, 8, 2]),
    ]
}

#[test]
fn a_slip_road_joining_one_carriageway_makes_a_merge_and_no_divided_street() {
    let net = network(&merge_ways());
    // (the carriageway it joins is cut there, the other is not: no halves of one street)
    assert!(net.streets.iter().all(|s| s.median == 0.0 && s.oneway), "{:?}", net.streets.iter().map(|s| (s.median, s.oneway, s.ends)).collect::<Vec<_>>());
    let n = net.nodes.iter().position(|p| (*p - DVec2::new(200.0, 0.0)).length() < 0.1).unwrap();
    assert_eq!(net.degree(n), 3);
    assert_eq!(net.merges.len(), 1, "{:?}", net.merges);
    let m = net.merges[0];
    assert!(m.node == n && !m.diverge && m.right, "{m:?}");
    assert!(net.streets[m.ramp].link && !net.streets[m.main_in].link && !net.streets[m.main_out].link);
    assert_eq!(net.streets[m.main_in].ends[1], n);
    assert_eq!(net.streets[m.main_out].ends[0], n);
    // (every free end is a far end of the area, none inside another road)
    for (k, p) in net.nodes.iter().enumerate() {
        if net.degree(k) == 1 {
            assert!(p.x < 1.0 || p.x > 399.0 || p.y < -80.0, "free end at {p:?}");
        }
    }
}

#[test]
fn a_slip_road_is_not_squared_to_the_road_it_joins() {
    let net = network(&merge_ways());
    let m = net.merges[0];
    // (it still comes in at its own shallow angle)
    let d = net.way_at(m.ramp, true, 15.0);
    assert!(d.dot(DVec2::X) > 45f64.to_radians().cos(), "{d:?}");
}

#[test]
fn a_divided_street_with_a_side_road_on_one_side_only_is_two_one_way_roads() {
    let mut ways = merge_ways();
    ways[3] = way(4, &[("highway", "residential")], &[(200.0, -60.0), (200.0, 0.0)], &[6, 2]);
    let net = network(&ways);
    let n = net.nodes.iter().position(|p| (*p - DVec2::new(200.0, 0.0)).length() < 0.1).unwrap();
    assert_eq!(net.degree(n), 3);
    assert!(net.merges.is_empty());
    // but one meeting both carriageways at their ends is one divided street
    let ways = vec![
        way(1, &[("highway", "primary"), ("oneway", "yes")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(3, &[("highway", "primary"), ("oneway", "yes")], &[(200.0, 15.0), (0.0, 15.0)], &[4, 5]),
        way(5, &[("highway", "residential")], &[(200.0, -60.0), (200.0, 0.0), (200.0, 15.0), (200.0, 80.0)], &[6, 2, 4, 7]),
    ];
    let net = network(&ways);
    let div: Vec<&Street> = net.streets.iter().filter(|s| s.median > 0.0).collect();
    assert_eq!(div.len(), 1, "{:?}", net.streets.iter().map(|s| (s.median, s.ends)).collect::<Vec<_>>());
    // (its end is the crossing street's node, and the street's stretch over the median is gone)
    let e = div[0].ends.iter().map(|e| net.nodes[*e]).find(|p| p.x > 100.0).unwrap();
    assert!((e - DVec2::new(200.0, 7.5)).length() < 0.5, "{e:?}");
    let x = net.nodes.iter().position(|p| (*p - e).length() < 0.01).unwrap();
    assert_eq!(net.degree(x), 3, "{:?}", net.streets.iter().map(|s| (s.class, s.ends)).collect::<Vec<_>>());
}

#[test]
fn a_street_split_into_ways_is_one_street_and_a_t_junction_has_degree_three() {
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (50.0, 0.0), (100.0, 0.0)], &[1, 2, 3]),
        way(2, &[("highway", "residential")], &[(100.0, 0.0), (150.0, 0.0)], &[3, 4]),
        way(3, &[("highway", "service")], &[(50.0, 0.0), (50.0, 40.0)], &[2, 5]),
    ];
    let net = network(&ways);
    assert_eq!(net.streets.iter().filter(|s| s.class == 1).count(), 2, "split at the T node only");
    let t = net.nodes.iter().position(|p| (*p - DVec2::new(50.0, 0.0)).length() < 0.1).unwrap();
    assert_eq!(net.degree(t), 3);
}

#[test]
fn a_footbridge_and_its_stairs_are_not_laid_on_the_ground() {
    let ways = vec![
        way(1, &[("highway", "footway"), ("bridge", "yes"), ("layer", "1")], &[(0.0, 0.0), (120.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "steps"), ("layer", "1")], &[(0.0, 20.0), (0.0, 0.0)], &[3, 1]),
        way(3, &[("highway", "footway")], &[(0.0, 60.0), (0.0, 20.0)], &[4, 3]),
    ];
    let net = network(&ways);
    assert!(net.paths.iter().all(|p| p.iter().all(|q| q.y > 10.0)), "{:?}", net.paths);
}

#[test]
fn carriageways_crossing_without_a_node_get_one_and_bridges_do_not() {
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "service")], &[(100.0, -60.0), (100.0, 60.0)], &[3, 4]),
    ];
    let net = network(&ways);
    let x = net.nodes.iter().position(|p| (*p - DVec2::new(100.0, 0.0)).length() < 0.5).expect("a node at the crossing");
    assert_eq!(net.degree(x), 4);
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "service"), ("bridge", "yes"), ("layer", "1")], &[(100.0, -60.0), (100.0, 60.0)], &[3, 4]),
    ];
    let net = network(&ways);
    assert!(net.nodes.iter().all(|p| (*p - DVec2::new(100.0, 0.0)).length() > 0.5), "a bridge passes over");
    // (and is a road all the same, laid on its own level)
    assert!(net.streets.iter().any(|s| s.class == 2 && s.axis.iter().all(|q| (q.x - 100.0).abs() < 0.5)), "{:?}", net.streets);
    // a drive in a tunnel under a building is no road of the map
    let ways = vec![way(2, &[("highway", "service"), ("tunnel", "building_passage")], &[(100.0, -60.0), (100.0, 60.0)], &[3, 4])];
    assert!(network(&ways).streets.is_empty());
    // a drive drawn as a figure of eight: one node where it crosses itself
    let ways = vec![way(1, &[("highway", "service")], &[(0.0, 0.0), (40.0, 40.0), (40.0, 0.0), (0.0, 40.0), (0.0, 80.0)], &[1, 2, 3, 4, 5])];
    let net = network(&ways);
    let x = net.nodes.iter().position(|p| (*p - DVec2::new(20.0, 20.0)).length() < 0.5).expect("a node where it crosses itself");
    assert_eq!(net.degree(x), 4, "{:?}", net.streets.iter().map(|s| s.ends).collect::<Vec<_>>());
}

#[test]
fn two_roads_leaving_a_node_at_a_sharp_angle_fork_after_a_common_trunk() {
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "service")], &[(100.0, 0.0), (95.0, 60.0)], &[3, 4]),
        way(3, &[("highway", "service")], &[(100.0, 0.0), (110.0, 60.0)], &[3, 5]),
    ];
    let ways = { let mut w = ways; w[1].nodes[0] = 6; w[2].nodes[0] = 6; w[0].nodes = vec![1, 6, 2]; w[0].pts.insert(1, DVec2::new(100.0, 0.0)); w };
    let net = network(&ways);
    // the two service roads no longer start at the street's node: a trunk takes them there
    let n0 = net.nodes.iter().position(|p| (*p - DVec2::new(100.0, 0.0)).length() < 0.5).unwrap();
    assert_eq!(net.degree(n0), 3, "{:?}", net.streets.iter().map(|s| (s.class, s.ends)).collect::<Vec<_>>());
    let fork = net.nodes.iter().enumerate().find(|(k, p)| *k != n0 && p.y > 5.0 && p.y < 50.0 && net.degree(*k) == 3);
    assert!(fork.is_some(), "a Y further up");
}

#[test]
fn a_side_road_leaving_at_a_sharp_angle_is_brought_square() {
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (100.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "residential")], &[(100.0, 0.0), (200.0, 0.0)], &[2, 3]),
        way(3, &[("highway", "service")], &[(100.0, 0.0), (140.0, 12.0), (180.0, 40.0)], &[2, 4, 5]),
    ];
    let net = network(&ways);
    let side = net.streets.iter().find(|s| s.class == 2).unwrap();
    let (a, b) = (side.axis[0], side.axis[1]);
    let ang = (b - a).normalize().dot(DVec2::X).abs();
    assert!(ang < 0.5, "meets the street at {:.0} deg: {:?}", ang.acos().to_degrees(), side.axis);
    assert!((a - DVec2::new(100.0, 0.0)).length() > 3.0);
}

#[test]
fn a_drive_ending_short_of_a_street_is_joined_to_it_as_a_t() {
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "service")], &[(100.0, 60.0), (100.0, 5.0)], &[3, 4]),
    ];
    let net = network(&ways);
    let t = net.nodes.iter().position(|p| (*p - DVec2::new(100.0, 0.0)).length() < 0.5).expect("a node on the street under the drive");
    assert_eq!(net.degree(t), 3, "{:?}", net.streets.iter().map(|s| s.ends).collect::<Vec<_>>());
    // a parallel drive beside it is left alone
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "service")], &[(20.0, 8.0), (120.0, 8.0)], &[3, 4]),
    ];
    let net = network(&ways);
    assert!(net.nodes.iter().all(|n| net.degree(net.nodes.iter().position(|q| q == n).unwrap()) <= 2));
}

#[test]
fn settled_paths_bend_through_two_way_nodes_and_stop_at_the_corridor() {
    // a yard path drawn as two ways meeting at a corner, its far end running into a street
    let ways = vec![
        way(1, &[("highway", "residential")], &[(0.0, 0.0), (200.0, 0.0)], &[1, 2]),
        way(2, &[("highway", "footway")], &[(60.0, 80.0), (60.0, 40.0)], &[3, 4]),
        way(3, &[("highway", "footway")], &[(60.0, 40.0), (100.0, 40.0), (100.0, 3.0)], &[4, 5, 6]),
    ];
    let mut net = network(&ways);
    net.settle_paths();
    assert_eq!(net.path_edges.len(), 1, "one path through the two-way node: {:?}", net.path_edges);
    let c = net.corridor(0);
    let (pts, _) = &net.path_edges[0];
    for p in pts {
        assert!(p.y.abs() >= c - 0.1, "inside the corridor ({c}): {p:?}");
    }
    // it reaches the corridor's edge (the sidewalk), not stopping short
    let lowest = pts.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    assert!(lowest - c < 0.2, "{lowest} vs {c}");
    // fitted, it runs smoothly through the corner
    let segs = fit_g1(pts, 3);
    assert!(max_break(&segs) < 0.02 && max_gap(&segs) < 0.01, "{segs:?}");
}
