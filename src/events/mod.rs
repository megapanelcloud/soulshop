//! What the plugin listens to.

mod click;
mod close;
mod drag;
mod language;
mod trading;

use soulshale_plugin::abi::events::menu_flag;

pub use click::on_click;
pub use close::on_close;
pub use drag::on_drag;
pub use language::register as follow_languages;

/// Whether a menu event is about a chest menu of a plugin.
fn is_plugin_menu(flags: u32) -> bool {
    flags & menu_flag::PLUGIN != 0
}
