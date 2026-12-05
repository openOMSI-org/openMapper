//! The menu a right click in the view opens (the Select tool, and Game logic on one of its
//! things), made for what the click was on: an object, a road, several things, the ground and
//! its tile, or the empty space beside the map. Each entry has its icon, its key and a hint;
//! one greyed out says why.

mod draw;
mod items;
mod run;
#[cfg(test)]
mod tests;

pub use draw::show;
pub use run::Run;
