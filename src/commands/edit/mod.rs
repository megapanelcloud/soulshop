//! `/editshop`: changes to the shop files, followed by a reload.

mod items;
mod sections;

pub use items::{item_changes, item_parts, plain_block};

use soulshale_plugin::{Error, Invocation, Result};

use super::{Node, arg, literal};
use crate::SoulShop;

pub fn edit(name: &str) -> Node {
    literal(name)
        .requires("soulshop.admin.edit")
        .then(items::add_node())
        .then(items::add_hand_node())
        .then(items::set_price_node())
        .then(items::set_field_node())
        .then(items::delete_node())
        .then(sections::add_node())
        .then(sections::disable_node())
        .then(sections::import_node())
}

/// The section of a command as its files are called.
pub fn section_name(this: &SoulShop, inv: &Invocation<'_>) -> Result<String> {
    let name = arg(inv, "section")?;
    match this.core.catalog().section(name) {
        Some((_, section)) => Ok(section.name.to_string()),
        None => Err(Error::msg(format!("There is no section {name}."))),
    }
}
