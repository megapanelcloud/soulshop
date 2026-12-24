//! Selling out of the inventory.

use std::borrow::Cow;
use std::sync::Arc;

use soulshale_plugin::{Ctx, Player, Result, Text, Uuid};

use super::buy::{sold_out, unpaid};
use super::lines::lines;
use super::take::{Selling, Sold, Trouble};
use super::{Pick, blocked, is_dead, may_open, play, refuse, say};
use crate::catalog::Catalog;
use crate::config::Msg;
use crate::core::{Core, now};
use crate::inventory::{Contents, Place};
use crate::logic::market::Side;
use crate::text::{Vals, Var};

/// How many of an item a player could sell at once.
pub fn most_to_sell(
    core: &Core,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    index: u32,
) -> Result<u32> {
    let contents = Contents::of_player(ctx, player)?;
    let has: u32 = lines(catalog, player, &contents, &Pick::Item(index))
        .iter()
        .flat_map(|line| &line.slots)
        .map(|s| s.count)
        .sum();
    let Some(item) = catalog.item(index) else {
        return Ok(0);
    };
    let most = has.min(item.extra.as_deref().map_or(u32::MAX, |e| e.max_sell));
    let left = item.rules().and_then(|(number, rules)| {
        core.ledger(catalog, |m| {
            m.left(number, player.to_u128(), rules, Side::Sell, now())
        })?
    });
    Ok(left.map_or(most, |left| most.min(left)))
}

/// Tells a player what was sold, or why nothing was. Whether something was.
pub fn report(core: &Core, catalog: &Catalog, player: Uuid, sold: &Sold, nothing: Msg) -> bool {
    let mut vals = Vals::new(player);
    let items: u32 = sold.lines.iter().map(|(_, n)| n).sum();
    vals.set(Var::Total, sold.total.as_str())
        .number(Var::Amount, items)
        .number(Var::Items, items);
    if sold.unsafe_name {
        refuse(catalog, player, Msg::UnsafeName, &vals);
        if sold.lines.is_empty() {
            return false;
        }
    }
    let first = sold.lines.first().and_then(|(i, _)| catalog.item(*i));
    if let Some(item) = first {
        vals.set(Var::Item, item.name());
        let message = if sold.lines.len() == 1 {
            Msg::Sold
        } else {
            Msg::SoldMany
        };
        say(catalog, player, message, &vals);
        if sold.lines.len() > 1 {
            say_details(catalog, player, sold);
        }
        play(catalog.settings.trade_sound.as_ref(), player);
        return true;
    }
    match &sold.why {
        None => refuse(catalog, player, nothing, &vals),
        Some(Trouble::Message(message)) => refuse(catalog, player, *message, &vals),
        Some(Trouble::Minimum(min)) => {
            vals.number(Var::Limit, *min);
            refuse(catalog, player, Msg::Minimum, &vals);
        }
        Some(Trouble::SoldOut(index)) => {
            if let Some(item) = catalog.item(*index) {
                sold_out(core, catalog, player, item);
            }
        }
        Some(Trouble::Unpaid(why)) => unpaid(catalog, player, *why, &mut vals),
    }
    false
}

/// The most items the second line of a sale names.
const DETAILS: usize = 4;

/// Names what was sold, in one line below the sum.
fn say_details(catalog: &Catalog, player: Uuid, sold: &Sold) {
    let settings = &catalog.settings;
    let Some(entry) = settings.message(Msg::SoldDetail) else {
        return;
    };
    let mut line = String::from("[\"  \"");
    let mut first = true;
    for &(index, n) in sold.lines.iter().take(DETAILS) {
        let Some(item) = catalog.item(index) else {
            continue;
        };
        line.push_str(if first {
            ","
        } else {
            ",{\"text\":\", \",\"color\":\"dark_gray\"},"
        });
        first = false;
        let mut vals = Vals::new(player);
        vals.set(Var::Item, item.name()).number(Var::Amount, n);
        entry.write(&mut line, &vals);
    }
    let rest = sold.lines.len().saturating_sub(DETAILS);
    if let Some(more) = settings.message(Msg::SoldMore)
        && rest > 0
    {
        line.push_str(",\" \",");
        let mut vals = Vals::new(player);
        more.write(
            &mut line,
            vals.number(Var::Items, u32::try_from(rest).unwrap_or(u32::MAX)),
        );
    }
    line.push(']');
    // A player who left meanwhile needs no message.
    let _ = Player::new(player).send(Text::json(line));
}

/// Why one offer cannot be sold by this player at all.
fn refusal(catalog: &Catalog, player: Uuid, index: u32) -> Option<Msg> {
    let item = catalog.item(index)?;
    if item.sell <= 0.0 {
        return Some(Msg::NotWanted);
    }
    let open = catalog
        .section_of(item)
        .is_some_and(|s| may_open(player, s));
    (!open || !item.may_trade(Player::new(player))).then_some(Msg::NoPermission)
}

/// A player sells out of their inventory, up to `amount` per offer. Whether they did.
pub fn sell(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    pick: Pick,
    amount: u32,
) -> Result<bool> {
    let mut vals = Vals::new(player);
    if is_dead(ctx, player) {
        return Ok(false);
    }
    if let Some(message) = blocked(catalog, player)? {
        refuse(catalog, player, message, &vals);
        return Ok(false);
    }
    let mut nothing = Msg::NothingToSell;
    if let Pick::Item(index) = pick {
        if let Some(message) = refusal(catalog, player, index) {
            refuse(catalog, player, message, &vals);
            return Ok(false);
        }
        nothing = Msg::NoneOfItem;
    }
    let selling = Selling {
        core,
        ctx,
        player,
        catalog,
        from: Place::Player(player),
    };
    match selling.run(&pick, amount) {
        Ok(sold) => {
            if sold.lines.is_empty()
                && nothing == Msg::NoneOfItem
                && sold.why.is_none()
                && !sold.unsafe_name
                && let Pick::Item(index) = pick
                && let Some(item) = catalog.item(index)
            {
                let name = Cow::<str>::Owned(item.name());
                refuse(catalog, player, nothing, vals.set(Var::Item, name));
                return Ok(false);
            }
            Ok(report(core, catalog, player, &sold, nothing))
        }
        Err(e) => {
            refuse(catalog, player, Msg::Failed, &vals);
            Err(e)
        }
    }
}
