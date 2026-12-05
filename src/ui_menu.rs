//! Where the view's right-click menu is open. The menu itself is [`crate::ctx_menu`].

use glam::DVec3;

use crate::doc::Sel;

/// Where the menu is open: its corner on the screen, the ground point clicked and what was
/// under the cursor.
#[derive(Clone, Copy)]
pub struct ViewMenu {
    pub at: egui::Pos2,
    pub ground: Option<DVec3>,
    pub hit: Option<Sel>,
}

/// The menu, while it is open. It closes on a choice, a click elsewhere or Esc.
pub fn show(ctx: &egui::Context, menu: &mut Option<ViewMenu>, r: &mut crate::ctx_menu::Run, recent: &[String]) {
    crate::ctx_menu::show(ctx, menu, r, recent);
}
