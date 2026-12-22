//! topbar flyouts: what each kind of flyout draws
//! (one submodule per flyout page; shares the parent's items through `super::*`).

use super::*;

mod bt;
mod cal;
mod menu;
mod quick;
mod start;
mod start_tiles;
mod wifi;

pub(in crate::fly::draw) use bt::paint_bt;
pub(in crate::fly::draw) use cal::paint_cal;
pub(in crate::fly::draw) use menu::paint_menu;
pub(in crate::fly::draw) use quick::paint_quick;
pub(in crate::fly::draw) use start::{paint_open_group, paint_start};
pub(in crate::fly::draw) use start_tiles::cached_icon;
pub(in crate::fly::draw) use wifi::paint_wifi;
