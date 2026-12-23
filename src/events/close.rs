//! A menu closes: the end of its session, and the sale of the sell screen.

use std::sync::Arc;

use soulshale_plugin::event::MenuEvent;
use soulshale_plugin::{Ctx, Result};

use super::is_plugin_menu;
use crate::core::Core;
use crate::menus::View;
use crate::trade;

pub fn on_close(core: &Arc<Core>, ctx: &Ctx<'_>, e: &MenuEvent<'_>) -> Result<()> {
    if !is_plugin_menu(e.flags()) {
        return Ok(());
    }
    let player = e.player();
    let Some(session) = core.end_session(player, e.container()) else {
        return Ok(());
    };
    core.update_gate();
    match &session.view {
        View::SellGui(container) => {
            trade::sell_container(core, ctx, player, &core.catalog(), container)
        }
        _ => Ok(()),
    }
}
