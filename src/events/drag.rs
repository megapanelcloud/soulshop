//! Dragging items over a shop.

use soulshale_plugin::LockedSlots;
use soulshale_plugin::event::DragEvent;

use super::is_plugin_menu;
use crate::core::Core;
use crate::menus::View;

pub fn on_drag(core: &Core, e: &mut DragEvent<'_>) {
    if !is_plugin_menu(e.flags()) {
        return;
    }
    if let Some(s) = core.session(e.player())
        && !matches!(s.view, View::SellGui(_))
    {
        LockedSlots::top(u32::from(s.rows) * 9).guard_drag(e);
    }
}
