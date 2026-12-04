use super::*;

#[test]
fn a_slip_road_is_brought_alongside_ending_where_and_how_it_is_asked_to() {
    // a slip road coming in from the south-west towards (200, 0), to end at (176, -9.5)
    // running east beside the main road
    let axis: Vec<DVec2> = (0..=20).map(|i| { let t = i as f64 / 20.0; DVec2::new(20.0 + 180.0 * t, -90.0 * (1.0 - t) * (1.0 - t)) }).collect();
    let end = DVec2::new(176.0, -9.5);
    let segs = slip_axis(&axis, 0, [None, Some((end, 90.0, 60.0))]).expect("laid");
    let last = segs.last().unwrap();
    assert!((last.end() - end).length() < 0.01, "{:?}", last.end());
    assert!((roads::norm_deg(last.end_heading() - 90.0 + 180.0) - 180.0).abs() < 0.5, "{}", last.end_heading());
    // tangent-continuous all along, its start where the road starts
    assert!(crate::street_model::max_break(&segs) < 0.1 && crate::street_model::max_gap(&segs) < 0.05);
    assert!((segs[0].start - axis[0]).length() < 0.01);
}
