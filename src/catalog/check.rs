//! Makes sure that this server numbers items as the shop expects.

use soulshale_plugin::abi::inventories::SlotContent;
use soulshale_plugin::{Container, Ctx, Error, ItemStack, Result};

use super::Catalog;
use crate::inventory;

/// Makes sure that slots number items as the item registry lists them, which selling relies on:
/// with other numbers the shop would buy the wrong items.
pub fn check_numbers(ctx: &Ctx<'_>, catalog: &Catalog) -> Result<()> {
    let container = Container::new(1)?;
    let holder = inventory::container_holder(container.handle());
    let last = catalog.items.len().saturating_sub(1);
    for item in catalog.items.iter().step_by((last / 8).max(1)) {
        container.set(0, &ItemStack::new(item.key, 1)?)?;
        let read = inventory::Contents::read(ctx, &holder, 1)?;
        let number = read.slots.first().map(|s: &SlotContent| s.item);
        if number != Some(item.id) {
            return Err(Error::msg(format!(
                "this server numbers {} as {number:?}, not {}: the shop stays closed",
                item.key.name()?,
                item.id
            )));
        }
    }
    Ok(())
}
