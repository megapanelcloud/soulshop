//! The end of the sell screen: what is in it is sold, the rest goes back.

use std::sync::Arc;

use soulshale_plugin::abi::item_stack;
use soulshale_plugin::{Container, Ctx, ItemStack, Result, Uuid};

use super::sell::report;
use super::take::{Selling, Sold, Trouble};
use super::{Pick, blocked, is_dead, refuse, say};
use crate::catalog::Catalog;
use crate::config::Msg;
use crate::core::Core;
use crate::inventory::{self, Contents, Mask, Place};
use crate::logic::markup::uuid_text;
use crate::text::{Vals, Var};

/// The sell screen was closed: sells what is in it and gives back the rest.
pub fn sell_container(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    container: &Container,
) -> Result<()> {
    let from = Place::Container(container);
    if from.read(ctx)?.slots.iter().all(inventory::is_empty) {
        return Ok(());
    }
    // Nothing is sold for the dead: items and levels paid out would be gone at the respawn.
    if is_dead(ctx, player) {
        give_back(ctx, player, container, false);
        return Ok(());
    }
    let selling = Selling {
        core,
        ctx,
        player,
        catalog,
        from,
    };
    let sold = match blocked(catalog, player) {
        Ok(None) => selling.run(&Pick::All, u32::MAX),
        Ok(Some(message)) => Ok(Sold {
            why: Some(Trouble::Message(message)),
            ..Sold::default()
        }),
        Err(e) => Err(e),
    };
    // Whatever happened above: what is still in there belongs to the player.
    let kept = give_back(ctx, player, container, false);
    match &sold {
        Ok(sold) => {
            report(core, catalog, player, sold, Msg::NothingToSell);
            if kept > 0 && !sold.lines.is_empty() && !sold.unsafe_name {
                let mut vals = Vals::new(player);
                say(catalog, player, Msg::Kept, vals.number(Var::Kept, kept));
            }
        }
        Err(_) => refuse(catalog, player, Msg::Failed, &Vals::new(player)),
    }
    sold.map(drop)
}

/// Moves what fits into the player's inventory; the stacks that do not.
fn into_inventory(ctx: &Ctx<'_>, player: Uuid, container: &Container) -> Result<Vec<ItemStack>> {
    let rest = Place::Container(container).read(ctx)?;
    let mut own = Contents::of_player(ctx, player)?;
    let mut changed: Mask = 0;
    let mut over = Vec::new();
    let mut slot = 0;
    for (from, s) in (0..).zip(&rest.slots) {
        if inventory::is_empty(s) {
            continue;
        }
        // An empty slot takes the stack as it is; without one the server merges or drops it.
        while own.slots.get(slot).is_some_and(|s| !inventory::is_empty(s)) {
            slot += 1;
        }
        match own.slots.get_mut(slot) {
            Some(free) if s.stack == item_stack::EMPTY => {
                *free = *s;
                changed |= 1 << slot;
            }
            Some(_) => {
                if let Some(stack) = rest.stack(from as usize) {
                    inventory::set_stack(&mut own.slots, &mut changed, slot, stack);
                }
            }
            None => over.push(container.slot(from)?),
        }
    }
    own.write_player(ctx, player, changed)?;
    Ok(over)
}

/// Copies of everything in a container.
fn contents_of(container: &Container) -> Result<Vec<ItemStack>> {
    let mut out = Vec::new();
    for slot in 0..container.size() {
        let stack = container.slot(slot)?;
        if !stack.is_empty() {
            out.push(stack);
        }
    }
    Ok(out)
}

/// Moves everything out of a container that nobody sees any more into the inventory; how many
/// items. A dead player's items drop where they are, as Vanilla's do.
///
/// While the plugin stops no task of it runs any more, so what does not fit is given by the
/// server then, which drops it.
pub fn give_back(ctx: &Ctx<'_>, player: Uuid, container: &Container, stopping: bool) -> u32 {
    let mut kept = 0;
    let moved = (|| {
        let all = contents_of(container)?;
        for stack in &all {
            kept += stack.count()?;
        }
        let over = if is_dead(ctx, player) && !stopping {
            all
        } else {
            into_inventory(ctx, player, container)?
        };
        if stopping {
            for stack in &over {
                ctx.player(player).give(stack)?;
            }
        } else {
            inventory::drop_at(ctx, player, over)?;
        }
        for slot in 0..container.size() {
            container.clear(slot)?;
        }
        Ok::<_, soulshale_plugin::Error>(())
    })();
    if let Err(e) = moved {
        let lost: Vec<String> = contents_of(container)
            .unwrap_or_default()
            .iter()
            .map(|stack| stack.to_snbt().unwrap_or_default())
            .collect();
        soulshale_plugin::error!(
            "{} did not get back what was in the sell screen ({e}): {}",
            uuid_text(player.to_u128()),
            lost.join(" ")
        );
    }
    kept
}
