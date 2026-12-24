//! Buying: the amount is reserved, then paid for, then handed over.

use std::sync::Arc;

use soulshale_plugin::{Ctx, ItemStack, Player, Result, Uuid};

use super::deal::Deal;
use super::lines::counts;
use super::{blocked, is_dead, may_open, play, refuse, say};
use crate::catalog::{Catalog, Item, Section};
use crate::config::Msg;
use crate::core::{Core, Taken, now};
use crate::currency::Paid;
use crate::inventory::{self, Contents, Mask};
use crate::logic::amounts::affordable;
use crate::logic::duration::time_left_in;
use crate::logic::market::{Side, Ticket};
use crate::logic::markup::uuid_text;
use crate::logic::price::Unit;
use crate::logic::slots;
use crate::text::{Vals, Var};

/// How many of an item a player could buy at once: what fits, what is left and what they can
/// pay.
pub fn most_to_buy(
    core: &Core,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    item: &Item,
) -> Result<u32> {
    let extra = item.extra.as_deref();
    let mut most = extra.map_or(u32::MAX, |e| e.max_buy);
    if extra.is_none_or(|e| e.give) {
        let contents = Contents::of_player(ctx, player)?;
        most = most.min(slots::room(
            &counts(&contents, item),
            u32::from(item.max_stack),
        ));
    }
    if let Some((number, rules)) = item.rules()
        && let Some(Some(left)) = core.ledger(catalog, |m| {
            m.left(number, player.to_u128(), rules, Side::Buy, now())
        })
    {
        most = most.min(left);
    }
    let Some(section) = catalog.section_of(item) else {
        return Ok(0);
    };
    let unit = catalog.unit(item, catalog.rates(Player::new(player), &section.name));
    if unit.buy > 0.0
        && let Some(balance) = section.currency.balance(ctx, player)?
    {
        most = affordable(most, balance, |n| {
            let factor = item
                .rules()
                .and_then(|(i, r)| core.ledger(catalog, |m| m.factor(i, r, Side::Buy, n, now())))
                .unwrap_or(1.0);
            section.currency.cost(unit.buy * factor * f64::from(n))
        });
    }
    Ok(most)
}

/// Tells a player that nothing is left, and until when.
pub fn sold_out(core: &Core, catalog: &Catalog, player: Uuid, item: &Item) {
    let mut vals = Vals::new(player);
    let until = item.rules().and_then(|(number, rules)| {
        core.ledger(catalog, |m| {
            m.restocks_in(number, player.to_u128(), rules, now())
        })?
    });
    let message = match until {
        Some(seconds) => {
            vals.set(
                Var::Restock,
                time_left_in(seconds, &catalog.words(player).units),
            );
            Msg::SoldOutUntil
        }
        None => Msg::SoldOut,
    };
    refuse(catalog, player, message, &vals);
}

/// Tells a player why a payment did not work.
pub fn unpaid<'a>(catalog: &'a Catalog, player: Uuid, paid: Paid, vals: &mut Vals<'a>) {
    let message = match paid {
        Paid::Done => return,
        Paid::TooPoor => Msg::NoMoney,
        Paid::NoEconomy => Msg::NoEconomy,
        Paid::Refused(why) => {
            vals.set(Var::Reason, catalog.words(player).reason(why));
            Msg::Refused
        }
    };
    refuse(catalog, player, message, vals);
}

/// What a player is about to buy, with the stock and limits of it already taken.
struct Order<'a> {
    item: &'a Item,
    section: &'a Section,
    unit: Unit,
    n: u32,
    factor: f64,
    ticket: Option<Ticket>,
}

impl Order<'_> {
    fn undo(&self, core: &Core, catalog: &Catalog) {
        if let Some(ticket) = self.ticket {
            core.put_back(catalog, ticket);
        }
    }
}

/// Why the player cannot buy this item at all.
fn refusal(catalog: &Catalog, player: Uuid, item: &Item, section: &Section) -> Result<Option<Msg>> {
    if let Some(message) = blocked(catalog, player)? {
        return Ok(Some(message));
    }
    Ok(if item.buy <= 0.0 {
        Some(Msg::NotForSale)
    } else if !may_open(player, section) || !item.may_trade(Player::new(player)) {
        Some(Msg::NoPermission)
    } else {
        None
    })
}

/// Cuts the amount to what fits and is left, asks the other plugins and takes it from the
/// ledger. `None`: the player was told why not.
fn reserve<'a>(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    (item, section): (&'a Item, &'a Section),
    amount: u32,
) -> Result<Option<Order<'a>>> {
    let vals = Vals::new(player);
    let extra = item.extra.as_deref();
    let (min, max) = extra.map_or((1, u32::MAX), |e| (e.min_buy, e.max_buy));
    let mut n = amount.clamp(min, max);
    if extra.is_none_or(|e| e.give) {
        let contents = Contents::of_player(ctx, player)?;
        n = n.min(slots::room(
            &counts(&contents, item),
            u32::from(item.max_stack),
        ));
        if n < min {
            refuse(catalog, player, Msg::NoRoom, &vals);
            return Ok(None);
        }
    }
    let unit = catalog.unit(item, catalog.rates(Player::new(player), &section.name));
    let deal = Deal {
        player,
        side: Side::Buy,
        section,
        item,
        amount: n,
        price: unit.buy * f64::from(n),
    };
    if deal.has_unsafe_name() {
        refuse(catalog, player, Msg::UnsafeName, &vals);
        return Ok(None);
    }
    if deal.is_cancelled(core, ctx) {
        refuse(catalog, player, Msg::Cancelled, &vals);
        return Ok(None);
    }
    let mut order = Order {
        item,
        section,
        unit,
        n,
        factor: 1.0,
        ticket: None,
    };
    if let Some(rules) = item.rules() {
        match core.take(catalog, player, rules, Side::Buy, n) {
            Taken::Some(left, factor, ticket) => {
                (order.n, order.factor, order.ticket) = (left, factor, Some(ticket));
            }
            Taken::Nothing => order.n = 0,
            Taken::Reloaded => {
                refuse(catalog, player, Msg::Reloaded, &vals);
                return Ok(None);
            }
        }
    }
    if order.n < min {
        order.undo(core, catalog);
        sold_out(core, catalog, player, item);
        return Ok(None);
    }
    Ok(Some(order))
}

/// Takes the money and hands the items over. Whether it did.
fn fill(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    order: &Order<'_>,
) -> Result<bool> {
    let mut vals = Vals::new(player);
    let &Order {
        item,
        section,
        unit,
        mut n,
        factor,
        ..
    } = order;
    let currency = &section.currency;
    let mut total = currency.cost(unit.buy * factor * f64::from(n));
    vals.set(
        Var::Total,
        currency.text(total, &catalog.settings, catalog.words(player)),
    );
    match currency.charge(ctx, player, total) {
        Ok(Paid::Done) => {}
        Ok(why) => {
            order.undo(core, catalog);
            let has = currency.balance(ctx, player)?.unwrap_or(0.0);
            vals.set(
                Var::Balance,
                currency.text(has, &catalog.settings, catalog.words(player)),
            );
            unpaid(catalog, player, why, &mut vals);
            return Ok(false);
        }
        Err(e) => {
            order.undo(core, catalog);
            refuse(catalog, player, Msg::Failed, &vals);
            return Err(e);
        }
    }
    if item.extra.as_deref().is_none_or(|e| e.give) {
        let refund = |amount: f64| {
            if !matches!(currency.pay(ctx, player, amount), Ok(Paid::Done)) {
                soulshale_plugin::error!(
                    "{} paid for {n}x {}.{}, did not get all of it and cannot be paid {amount} back",
                    uuid_text(player.to_u128()),
                    section.name,
                    item.path
                );
            }
        };
        match hand_over(ctx, player, item, n) {
            Ok(0) => {}
            // A part is in the inventory: only the rest is paid back.
            Ok(missing) => {
                let back = currency.yields(total * f64::from(missing) / f64::from(n));
                refund(back);
                total -= back;
                n -= missing;
                vals.set(
                    Var::Total,
                    currency.text(total, &catalog.settings, catalog.words(player)),
                );
            }
            Err(e) => {
                order.undo(core, catalog);
                refund(total);
                refuse(catalog, player, Msg::Failed, &vals);
                return Err(e);
            }
        }
    }
    Deal {
        player,
        side: Side::Buy,
        section,
        item,
        amount: n,
        price: total,
    }
    .finish(core, catalog);
    vals.number(Var::Amount, n).set(Var::Item, item.name());
    say(catalog, player, Msg::Bought, &vals);
    play(catalog.settings.trade_sound.as_ref(), player);
    Ok(true)
}

/// A player buys up to `amount` of an item: as much as fits and is left. Whether they did.
pub fn buy(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    index: u32,
    amount: u32,
) -> Result<bool> {
    let Some((item, section)) = catalog
        .item(index)
        .and_then(|item| Some((item, catalog.section_of(item)?)))
    else {
        return Ok(false);
    };
    if is_dead(ctx, player) {
        return Ok(false);
    }
    if let Some(message) = refusal(catalog, player, item, section)? {
        refuse(catalog, player, message, &Vals::new(player));
        return Ok(false);
    }
    match reserve(core, ctx, player, catalog, (item, section), amount)? {
        Some(order) => fill(core, ctx, player, catalog, &order),
        None => Ok(false),
    }
}

/// Puts `n` items into the inventory and drops what does not fit; how many could not be
/// handed over. An error means that nothing was.
fn hand_over(ctx: &Ctx<'_>, player: Uuid, item: &Item, n: u32) -> Result<u32> {
    // Read only now: paying with items or levels may have changed the slots.
    let mut contents = Contents::of_player(ctx, player)?;
    let max = u32::from(item.max_stack);
    let placed = slots::place(&counts(&contents, item), n, max);
    // Every stack is made before a slot changes.
    let mut rest = Vec::new();
    let mut left = placed.left;
    while left > 0 {
        let count = left.min(max.max(1));
        rest.push(item.stack(count)?);
        left -= count;
    }
    let mut changed: Mask = 0;
    // Stacks with components, one per count; they live until they are written.
    let mut made: Vec<(u32, ItemStack)> = Vec::new();
    for (slot, count) in placed.into {
        if item.product().is_none() {
            inventory::set_plain(&mut contents.slots, &mut changed, slot, item.id, count);
            continue;
        }
        if !made.iter().any(|(c, _)| *c == count) {
            made.push((count, item.stack(count)?));
        }
        if let Some((_, stack)) = made.iter().find(|(c, _)| *c == count) {
            inventory::set_stack(&mut contents.slots, &mut changed, slot, stack);
        }
    }
    contents.write_player(ctx, player, changed)?;
    if let Err(e) = inventory::drop_at(ctx, player, rest) {
        soulshale_plugin::error!("{} items cannot be dropped: {e}", placed.left);
        return Ok(placed.left);
    }
    Ok(0)
}
