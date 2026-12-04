use super::*;

/// The width a label takes in a panel 250 points wide.
fn width_in_panel(draw: impl Fn(&mut egui::Ui) -> egui::Response) -> f32 {
    let ctx = egui::Context::default();
    let mut w = 0.0;
    let _ = ctx.run_ui(Default::default(), |ui| {
        ui.scope(|ui| {
            ui.set_max_width(250.0);
            w = draw(ui).rect.width();
        });
    });
    w
}

#[test]
fn a_long_name_without_spaces_stays_in_its_panel() {
    let name = "&#1050;&#1091;&#1073;&#1080;&#1082;&#1050;&#1091;&#1073;&#1080;&#1082;&#1050;&#1091;&#1073;&#1080;&#1082;&#1050;&#1091;&#1073;&#1080;&#1082;";
    let wrapped = width_in_panel(|ui| long_label(ui, name, egui::TextStyle::Small, pal().text_strong));
    assert!(wrapped <= 251.0, "{wrapped}");
    // (a plain label overflows: that was the bug)
    let plain = width_in_panel(|ui| ui.label(name));
    assert!(plain > wrapped);
}

#[test]
fn a_long_name_is_cut_short_for_a_button() {
    assert_eq!(short("abc", 5), "abc");
    assert_eq!(short("abcdefgh", 5), "abcd…");
    assert_eq!(short("абвгдежз", 4).chars().count(), 4);
}

/// The clock is offered in Plain day too: ticking it there starts noon rather than
/// leaving a checkbox that lights nothing (it was offered under "At an hour" only).
#[test]
fn letting_time_run_in_plain_day_starts_an_hour() {
    let mut st = UiState::default();
    assert_eq!(st.daytime, None);
    let_time_run(&mut st, true);
    assert!(st.time_flows);
    assert_eq!(st.daytime, Some(12.0), "the sun has an hour to run from");
    // (stopping it keeps the hour where it stopped)
    let_time_run(&mut st, false);
    assert!(!st.time_flows);
    assert_eq!(st.daytime, Some(12.0));
    // (an hour already chosen is not moved)
    st.daytime = Some(18.5);
    let_time_run(&mut st, true);
    assert_eq!(st.daytime, Some(18.5));
    // (un-ticking never invents an hour)
    let mut plain = UiState::default();
    let_time_run(&mut plain, false);
    assert_eq!(plain.daytime, None);
    assert!(!plain.time_flows);
}

/// The clock starts as it always behaved: Plain day, stopped, and 1x - a speed that
/// changed nothing unless one chose it.
#[test]
fn the_clock_starts_stopped_at_the_normal_speed() {
    let st = UiState::default();
    assert_eq!(st.daytime, None);
    assert!(!st.time_flows);
    assert_eq!(st.time_speed, 1.0);
}
