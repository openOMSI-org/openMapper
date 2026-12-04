use super::*;

#[test]
fn a_street_is_measured_on_a_picture_and_moved_onto_its_carriageway() {
    // a picture: grass, and asphalt 12 m wide whose middle is 3 m north of the OSM axis y = 0
    let colour = |p: DVec2| -> Option<[u8; 3]> { Some(if (p.y - 3.0).abs() <= 6.0 { [110, 110, 112] } else { [70, 120, 60] }) };
    let axis = vec![DVec2::new(0.0, 0.0), DVec2::new(200.0, 0.0)];
    let m = measure(&axis, 1, &colour).unwrap();
    assert!((m.width - 12.5).abs() < 1.0 && (m.offset + 3.0).abs() < 0.5, "{m:?}");
    let mut net = Network { nodes: vec![axis[0], axis[1]], streets: vec![Street { ways: vec![], name: String::new(), class: 1, oneway: false, median: 0.0, width: 7.0, sidewalk: [None, None], axis, ends: [0, 1], link: false }], ..Default::default() };
    apply_imagery(&mut net, &colour);
    assert!((net.streets[0].width - 12.5).abs() < 1.0);
    assert!(net.streets[0].axis.iter().all(|p| (p.y - 3.0).abs() < 0.5), "{:?}", net.streets[0].axis);
    let types = vec![
        TypeChoice { file: "8".into(), width: 8.0, oneway: false, sidewalks: true, classes: vec![1] },
        TypeChoice { file: "12".into(), width: 12.0, oneway: false, sidewalks: true, classes: vec![1] },
        TypeChoice { file: "14".into(), width: 14.0, oneway: false, sidewalks: true, classes: vec![0, 1] },
    ];
    assert_eq!(choose(&net.streets[0], &types).unwrap().file, "12");
}
