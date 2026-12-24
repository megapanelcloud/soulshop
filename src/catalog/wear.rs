//! Damaged tools and armour.

use soulshale_plugin::abi::item_stack;
use soulshale_plugin::{ItemMeta, ItemStack, item_type};

use super::Item;

/// Whether a stack is the plain item but for its damage; then how much of it is left.
pub fn wear(stack: &ItemStack, item: &Item) -> Option<f64> {
    let max = item_type(item.key).ok()?.max_damage;
    if max == 0 {
        return None;
    }
    let damage: u32 = stack.component("minecraft:damage").ok()?.parse().ok()?;
    let rest = stack.try_clone().ok()?;
    rest.apply(&ItemMeta::new().remove("minecraft:damage"))
        .ok()?;
    let plain = ItemStack::new(item.key, 1).ok()?;
    plain
        .apply(&ItemMeta::new().remove("minecraft:damage"))
        .ok()?;
    rest.same(&plain)
        .ok()?
        .then(|| 1.0 - f64::from(damage.min(max)) / f64::from(max))
}

/// The handle of an empty slot.
pub const NOTHING: soulshale_plugin::abi::ItemStack = item_stack::EMPTY;
