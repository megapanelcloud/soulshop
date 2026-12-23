//! Buying and selling. Everything is taken before anything is given, in one callback, and a
//! step that fails puts back what the steps before it took.

use std::borrow::Cow;
use std::sync::Arc;

use soulshale_plugin::abi::inventories::SlotContent;
use soulshale_plugin::abi::{item_stack, players::sound_source};
use soulshale_plugin::{Container, Ctx, ItemStack, Player, Result, Uuid, World, run_console};

use crate::catalog::{self, Catalog, Item, Section};
use crate::config::{Msg, Sound};
use crate::core::{Core, Taken, now};
use crate::currency::Paid;
use crate::files;
use crate::inventory::{self, Contents, Mask, Place};
use crate::market::{Side, Ticket};
use crate::shopfile::time_left;
use crate::text::{Vals, Var};

/// Sends a message, if it is switched on.
pub fn say(catalog: &Catalog, player: Uuid, message: Msg, vals: &Vals<'_>) {
    if let Some(text) = catalog.settings.message(message) {
        // A player who left meanwhile needs no message.
        let _ = Player::new(player).send(text.render(vals));
    }
}

/// Tells a player why nothing happens, with the sound for it.
pub fn refuse(catalog: &Catalog, player: Uuid, message: Msg, vals: &Vals<'_>) {
    say(catalog, player, message, vals);
    play(catalog.settings.refuse_sound.as_ref(), player);
}

pub fn play(sound: Option<&Sound>, player: Uuid) {
    if let Some(s) = sound {
        let player = Player::new(player);
        // An unknown sound id is no reason to stop a trade.
        let _ = player
            .position()
            .and_then(|at| player.sound(&s.id, sound_source::MASTER, at.pos, s.volume, s.pitch));
    }
}

/// Why this player cannot trade where and as they are.
pub fn blocked(catalog: &Catalog, player: Uuid) -> Result<Option<Msg>> {
    let settings = &catalog.settings;
    if settings.blocked_gamemodes == 0 && settings.disabled_worlds.is_empty() {
        return Ok(None);
    }
    let info = Player::new(player).info()?;
    if settings.blocked_gamemodes & (1 << info.game_mode.min(31)) != 0 {
        return Ok(Some(Msg::WrongGamemode));
    }
    if settings.disabled_worlds.is_empty() {
        return Ok(None);
    }
    let off = settings
        .disabled_worlds
        .iter()
        .any(|name| World::find(name).is_ok_and(|world| world == World(info.world)));
    Ok(off.then_some(Msg::WrongWorld))
}

/// Whether the player may use a section.
pub fn may_open(player: Uuid, section: &Section) -> bool {
    Player::new(player)
        .has_permission(&section.node)
        .unwrap_or(false)
}

fn counts(contents: &Contents, item: &Item) -> Vec<Option<u32>> {
    match item.product() {
        None => contents.plain_counts(item.id),
        Some(product) => contents.counts(|slot, s| {
            s.item == item.id
                && contents
                    .stack(slot)
                    .is_some_and(|stack| stack.same(product).unwrap_or(false))
        }),
    }
}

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
        most = most.min(inventory::room(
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
        let price = |n: u32| {
            let factor = item
                .rules()
                .and_then(|(i, r)| core.ledger(catalog, |m| m.factor(i, r, Side::Buy, n, now())))
                .unwrap_or(1.0);
            section.currency.cost(unit.buy * factor * f64::from(n))
        };
        // The price only grows with the amount: halve the range until it fits.
        let (mut low, mut high) = (0, most);
        while low < high {
            let middle = high - (high - low) / 2;
            if price(middle) <= balance {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        most = low;
    }
    Ok(most)
}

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

/// A trade for the listeners of `soulshop:transaction` and the log.
struct Deal<'a> {
    player: Uuid,
    side: Side,
    section: &'a Section,
    item: &'a Item,
    amount: u32,
    price: f64,
}

impl Deal<'_> {
    fn action(&self) -> &'static str {
        match self.side {
            Side::Buy => "buy",
            Side::Sell => "sell",
        }
    }

    /// Asks the other plugins; whether one of them forbids it.
    fn is_cancelled(&self, core: &Core, ctx: &Ctx<'_>) -> bool {
        let id = self.item.key.name().unwrap_or_default();
        let json = format!(
            "{{\"player\":\"{}\",\"action\":\"{}\",\"section\":\"{}\",\"path\":{},\
             \"item\":\"{id}\",\"amount\":{},\"price\":{}}}",
            uuid_text(self.player),
            self.action(),
            self.section.name,
            crate::text::quote(&self.item.path),
            self.amount,
            self.price,
        );
        match ctx.fire(core.event, json.as_bytes()) {
            Ok(cancelled) => cancelled,
            Err(e) => {
                soulshale_plugin::error!("soulshop:transaction cannot be fired: {e}");
                false
            }
        }
    }

    /// Runs its commands and writes it down.
    fn finish(&self, core: &Arc<Core>, catalog: &Catalog) {
        let extra = self.item.extra.as_deref();
        let commands = extra.map_or(&[][..], |e| match self.side {
            Side::Buy => &e.buy_commands,
            Side::Sell => &e.sell_commands,
        });
        if commands.is_empty() && !catalog.settings.transaction_log {
            return;
        }
        let name = Player::new(self.player).name().unwrap_or_default();
        for line in commands {
            let line = line
                .trim_start_matches('/')
                .replace("%player%", &name)
                .replace("%player_name%", &name)
                .replace("%amount%", &self.amount.to_string());
            if let Err(e) = run_console(&line) {
                soulshale_plugin::error!(
                    "{}.{}: cannot run \"{line}\": {e}",
                    self.section.name,
                    self.item.path
                );
            }
        }
        if catalog.settings.transaction_log {
            core.log(&format!(
                "{} {name} {} {} {}x {} {}.{} {}",
                files::date(now()),
                uuid_text(self.player),
                self.action(),
                self.amount,
                self.item.key.name().unwrap_or_default(),
                self.section.name,
                self.item.path,
                self.price,
            ));
        }
    }
}

pub fn uuid_text(uuid: Uuid) -> String {
    let n = uuid.to_u128();
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        n >> 96,
        n >> 80 & 0xffff,
        n >> 64 & 0xffff,
        n >> 48 & 0xffff,
        n & 0xffff_ffff_ffff
    )
}

/// Tells a player that nothing is left, and until when.
fn sold_out(core: &Core, catalog: &Catalog, player: Uuid, item: &Item) {
    let mut vals = Vals::new(player);
    let until = item.rules().and_then(|(number, rules)| {
        core.ledger(catalog, |m| {
            m.restocks_in(number, player.to_u128(), rules, now())
        })?
    });
    let message = match until {
        Some(seconds) => {
            vals.set(Var::Restock, time_left(seconds));
            Msg::SoldOutUntil
        }
        None => Msg::SoldOut,
    };
    refuse(catalog, player, message, &vals);
}

/// Tells a player why a payment did not work.
fn unpaid(catalog: &Catalog, player: Uuid, paid: Paid, vals: &mut Vals<'_>) {
    let message = match paid {
        Paid::Done => return,
        Paid::TooPoor => Msg::NoMoney,
        Paid::NoEconomy => Msg::NoEconomy,
        Paid::Refused(why) => {
            vals.set(Var::Reason, why);
            Msg::Refused
        }
    };
    refuse(catalog, player, message, vals);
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
    let mut vals = Vals::new(player);
    let Some((item, section)) = catalog
        .item(index)
        .and_then(|item| Some((item, catalog.section_of(item)?)))
    else {
        return Ok(false);
    };
    if let Some(message) = blocked(catalog, player)? {
        refuse(catalog, player, message, &vals);
        return Ok(false);
    }
    if item.buy <= 0.0 {
        refuse(catalog, player, Msg::NotForSale, &vals);
        return Ok(false);
    }
    if !may_open(player, section) || !item.may_trade(Player::new(player)) {
        refuse(catalog, player, Msg::NoPermission, &vals);
        return Ok(false);
    }
    let extra = item.extra.as_deref();
    let (min, max) = extra.map_or((1, u32::MAX), |e| (e.min_buy, e.max_buy));
    let gives = extra.is_none_or(|e| e.give);
    let mut n = amount.clamp(min, max);
    let mut contents = Contents::of_player(ctx, player)?;
    let max_stack = u32::from(item.max_stack);
    if gives {
        n = n.min(inventory::room(&counts(&contents, item), max_stack));
        if n < min {
            refuse(catalog, player, Msg::NoRoom, &vals);
            return Ok(false);
        }
    }
    let unit = catalog.unit(item, catalog.rates(Player::new(player), &section.name));
    let mut deal = Deal {
        player,
        side: Side::Buy,
        section,
        item,
        amount: n,
        price: unit.buy * f64::from(n),
    };
    if deal.is_cancelled(core, ctx) {
        refuse(catalog, player, Msg::Cancelled, &vals);
        return Ok(false);
    }

    let mut factor = 1.0;
    let mut ticket = None;
    if let Some(rules) = item.rules() {
        match core.take(catalog, player, rules, Side::Buy, n) {
            Taken::Some(left, f, t) => {
                (n, factor, ticket) = (left, f, Some(t));
            }
            Taken::Nothing => n = 0,
            Taken::Reloaded => {
                refuse(catalog, player, Msg::Reloaded, &vals);
                return Ok(false);
            }
        }
    }
    let undo = |ticket: Option<Ticket>| {
        if let Some(ticket) = ticket {
            core.put_back(catalog, ticket);
        }
    };
    if n < min {
        undo(ticket);
        sold_out(core, catalog, player, item);
        return Ok(false);
    }
    let currency = &section.currency;
    let total = currency.cost(unit.buy * factor * f64::from(n));
    vals.set(Var::Total, currency.text(total, &catalog.settings));
    match currency.charge(ctx, player, total) {
        Ok(Paid::Done) => {}
        Ok(why) => {
            undo(ticket);
            let has = currency.balance(ctx, player)?.unwrap_or(0.0);
            vals.set(Var::Balance, currency.text(has, &catalog.settings));
            unpaid(catalog, player, why, &mut vals);
            return Ok(false);
        }
        Err(e) => {
            undo(ticket);
            refuse(catalog, player, Msg::Failed, &vals);
            return Err(e);
        }
    }
    if gives {
        let given = (|| {
            // Paying with items or levels may have changed the slots.
            contents = Contents::of_player(ctx, player)?;
            hand_over(ctx, player, &mut contents, item, n)
        })();
        if let Err(e) = given {
            undo(ticket);
            if !matches!(currency.pay(ctx, player, total), Ok(Paid::Done)) {
                soulshale_plugin::error!(
                    "{} paid {total} for {n}x {}.{}, got nothing and cannot be paid back",
                    uuid_text(player),
                    section.name,
                    item.path
                );
            }
            refuse(catalog, player, Msg::Failed, &vals);
            return Err(e);
        }
    }
    deal.amount = n;
    deal.price = total;
    deal.finish(core, catalog);
    vals.number(Var::Amount, n).set(Var::Item, item.name());
    say(catalog, player, Msg::Bought, &vals);
    play(catalog.settings.trade_sound.as_ref(), player);
    Ok(true)
}

/// Puts `n` items into the inventory.
fn hand_over(
    ctx: &Ctx<'_>,
    player: Uuid,
    contents: &mut Contents,
    item: &Item,
    n: u32,
) -> Result<()> {
    let max = u32::from(item.max_stack);
    let placed = inventory::place(&counts(contents, item), n, max);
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
    if placed.left > 0 {
        inventory::drop_at(ctx, player, vec![item.stack(placed.left)?])?;
    }
    Ok(())
}

/// What of an inventory is for sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    All,
    /// One offer of the shop.
    Item(u32),
    /// Any item with this number.
    Kind(u32),
    Slot(usize),
}

struct Held {
    slot: usize,
    count: u32,
    /// The part of the price it is worth, for damaged tools.
    worth: f64,
}

/// The slots that go to one offer.
struct Line {
    index: u32,
    slots: Vec<Held>,
}

/// Finds an offer for every slot `pick` names. Only the plain item sells as the plain item:
/// one with a name, enchantments or contents is worth something to its owner.
fn lines(catalog: &Catalog, player: Uuid, contents: &Contents, pick: &Pick) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    // Whether the player may use a section, asked once each.
    let mut open: Vec<(u16, bool)> = Vec::new();
    let mut may = |item: &Item| {
        let section = match open.iter().find(|(s, _)| *s == item.section) {
            Some(&(_, may)) => may,
            None => {
                let may = catalog
                    .section_of(item)
                    .is_some_and(|s| may_open(player, s));
                open.push((item.section, may));
                may
            }
        };
        section && item.may_trade(Player::new(player))
    };
    for (slot, s) in contents.slots.iter().enumerate() {
        let picked = match *pick {
            Pick::Slot(only) => slot == only,
            Pick::Kind(id) => s.item == id,
            Pick::All | Pick::Item(_) => true,
        };
        if !picked || inventory::is_empty(s) {
            continue;
        }
        let stack = contents.stack(slot);
        let offers = |special: bool| {
            catalog.wanted(s.item).filter(move |(index, item)| {
                item.product().is_some() == special
                    && !matches!(*pick, Pick::Item(only) if only != *index)
            })
        };
        let found = match stack {
            None => offers(false).find(|(_, i)| may(i)).map(|(i, _)| (i, 1.0)),
            Some(stack) => {
                let same = |item: &Item| {
                    item.product()
                        .is_some_and(|p| stack.same(p).unwrap_or(false))
                };
                offers(true)
                    .find(|(_, i)| same(i) && may(i))
                    .map(|(i, _)| (i, 1.0))
                    .or_else(|| {
                        if !catalog.settings.sell_damaged {
                            return None;
                        }
                        let (index, item) = offers(false).find(|(_, i)| may(i))?;
                        Some((index, catalog::wear(stack, item)?))
                    })
            }
        };
        let Some((index, worth)) = found else {
            continue;
        };
        let held = Held {
            slot,
            count: inventory::count(s),
            worth,
        };
        match out.iter_mut().find(|l| l.index == index) {
            Some(line) => line.slots.push(held),
            None => out.push(Line {
                index,
                slots: vec![held],
            }),
        }
    }
    out
}

/// What was sold.
#[derive(Debug, Default)]
struct Sold {
    /// The offer and how many.
    lines: Vec<(u32, u32)>,
    /// What came in, as text per currency.
    total: String,
    /// Why nothing, or not everything, was sold.
    why: Option<Trouble>,
}

#[derive(Debug)]
enum Trouble {
    Message(Msg),
    Minimum(u32),
    /// The offer that is used up.
    SoldOut(u32),
    Unpaid(Paid),
}

/// One offer on its way to be sold.
struct Sale<'a> {
    index: u32,
    item: &'a Item,
    section: &'a Section,
    n: u32,
    price: f64,
    slots: Mask,
    ticket: Option<Ticket>,
}

/// Sells what `pick` names out of a holder, up to `amount` per offer.
fn sell_from(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    from: Place<'_>,
    pick: &Pick,
    amount: u32,
) -> Result<Sold> {
    let mut contents = from.read(ctx)?;
    let before = contents.slots.clone();
    let mut sold = Sold::default();
    let mut sales: Vec<Sale<'_>> = Vec::new();
    let back = |sales: &[Sale<'_>], ticket: Option<Ticket>| {
        for ticket in sales.iter().filter_map(|s| s.ticket).chain(ticket) {
            core.put_back(catalog, ticket);
        }
    };
    // The rests of stacks with components; they live until they are written.
    let mut rests: Vec<ItemStack> = Vec::new();
    for line in lines(catalog, player, &contents, pick) {
        let Some((item, section)) = catalog
            .item(line.index)
            .and_then(|item| Some((item, catalog.section_of(item)?)))
        else {
            continue;
        };
        let (min, max) = item
            .extra
            .as_deref()
            .map_or((1, u32::MAX), |e| (e.min_sell, e.max_sell));
        let has: u32 = line.slots.iter().map(|s| s.count).sum();
        let mut n = has.min(amount.max(min)).min(max);
        if n < min {
            sold.why = Some(Trouble::Minimum(min));
            continue;
        }
        let unit = catalog.unit(item, catalog.rates(Player::new(player), &section.name));
        let deal = Deal {
            player,
            side: Side::Sell,
            section,
            item,
            amount: n,
            price: unit.sell * f64::from(n),
        };
        if deal.is_cancelled(core, ctx) {
            sold.why = Some(Trouble::Message(Msg::Cancelled));
            continue;
        }
        let mut factor = 1.0;
        let mut ticket = None;
        if let Some(rules) = item.rules() {
            match core.take(catalog, player, rules, Side::Sell, n) {
                Taken::Some(left, f, t) => (n, factor, ticket) = (left, f, Some(t)),
                Taken::Nothing => n = 0,
                Taken::Reloaded => {
                    sold.why = Some(Trouble::Message(Msg::Reloaded));
                    continue;
                }
            }
            if n < min {
                if let Some(ticket) = ticket {
                    core.put_back(catalog, ticket);
                }
                sold.why = Some(Trouble::SoldOut(line.index));
                continue;
            }
        }
        // Out of the slots, the hotbar last.
        let (mut left, mut worth, mut slots) = (n, 0.0, 0);
        for held in line.slots.iter().rev() {
            if left == 0 {
                break;
            }
            let taken = held.count.min(left);
            left -= taken;
            worth += f64::from(taken) * held.worth;
            let rest = held.count - taken;
            match contents.stack(held.slot) {
                Some(stack) if rest > 0 => {
                    let split = stack
                        .try_clone()
                        .and_then(|stack| stack.set_count(rest).map(|()| stack));
                    let stack = match split {
                        Ok(stack) => stack,
                        Err(e) => {
                            back(&sales, ticket);
                            return Err(e);
                        }
                    };
                    inventory::set_stack(&mut contents.slots, &mut slots, held.slot, &stack);
                    rests.push(stack);
                }
                _ => {
                    inventory::set_plain(&mut contents.slots, &mut slots, held.slot, item.id, rest)
                }
            }
        }
        sales.push(Sale {
            index: line.index,
            item,
            section,
            n,
            price: unit.sell * factor * worth,
            slots,
            ticket,
        });
    }

    let changed = sales.iter().fold(0, |all, s| all | s.slots);
    if let Err(e) = from.write(ctx, &contents.slots, changed, |id| catalog.key(id)) {
        back(&sales, None);
        return Err(e);
    }
    drop(rests);
    settle(core, ctx, player, catalog, from, &before, sales, &mut sold)?;
    Ok(sold)
}

/// Pays for the sales whose items are taken, one payment per currency. Items of a payment that
/// fails go back to their slots.
#[expect(clippy::too_many_arguments, reason = "the one step after `sell_from`")]
fn settle(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    catalog: &Catalog,
    from: Place<'_>,
    before: &[SlotContent],
    mut sales: Vec<Sale<'_>>,
    sold: &mut Sold,
) -> Result<()> {
    use crate::currency::Kind;
    let mut totals: Vec<String> = Vec::new();
    // Money first: only that can be refused, and items paid out may land in a sold item's slot.
    sales.sort_by_key(|s| match s.section.currency.kind {
        Kind::Economy(_) => 0,
        Kind::Levels => 1,
        Kind::Item(..) => 2,
    });
    while let Some(first) = sales.first() {
        let currency = &first.section.currency;
        let (now, later): (Vec<_>, Vec<_>) = sales
            .into_iter()
            .partition(|s| s.section.currency == *currency);
        sales = later;
        let total = currency.yields(now.iter().map(|s| s.price).sum());
        let paid = currency.pay(ctx, player, total);
        if !matches!(paid, Ok(Paid::Done)) {
            let slots = now.iter().fold(0, |all, s| all | s.slots);
            for ticket in now.iter().filter_map(|s| s.ticket) {
                core.put_back(catalog, ticket);
            }
            if let Err(e) = from.write(ctx, before, slots, |id| catalog.key(id)) {
                for s in &now {
                    soulshale_plugin::error!(
                        "{} lost {}x {}.{}: neither paid nor given back: {e}",
                        uuid_text(player),
                        s.n,
                        s.section.name,
                        s.item.path
                    );
                }
            }
            sold.why = Some(match paid {
                Ok(why) => Trouble::Unpaid(why),
                Err(e) => {
                    soulshale_plugin::error!("{} cannot be paid: {e}", uuid_text(player));
                    Trouble::Message(Msg::Failed)
                }
            });
            continue;
        }
        totals.push(currency.text(total, &catalog.settings));
        for s in &now {
            let deal = Deal {
                player,
                side: Side::Sell,
                section: s.section,
                item: s.item,
                amount: s.n,
                price: s.price,
            };
            deal.finish(core, catalog);
            sold.lines.push((s.index, s.n));
        }
    }
    sold.total = totals.join(", ");
    Ok(())
}

/// Tells a player what was sold, or why nothing was. Whether something was.
fn report(core: &Core, catalog: &Catalog, player: Uuid, sold: &Sold, nothing: Msg) -> bool {
    let mut vals = Vals::new(player);
    let items: u32 = sold.lines.iter().map(|(_, n)| n).sum();
    vals.set(Var::Total, sold.total.as_str())
        .number(Var::Amount, items)
        .number(Var::Items, items);
    let first = sold.lines.first().and_then(|(i, _)| catalog.item(*i));
    if let Some(item) = first {
        vals.set(Var::Item, item.name());
        let message = if sold.lines.len() == 1 {
            Msg::Sold
        } else {
            Msg::SoldMany
        };
        say(catalog, player, message, &vals);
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
    if let Some(message) = blocked(catalog, player)? {
        refuse(catalog, player, message, &vals);
        return Ok(false);
    }
    let mut nothing = Msg::NothingToSell;
    if let Pick::Item(index) = pick {
        let Some(item) = catalog.item(index) else {
            return Ok(false);
        };
        if item.sell <= 0.0 {
            refuse(catalog, player, Msg::NotWanted, &vals);
            return Ok(false);
        }
        let open = catalog
            .section_of(item)
            .is_some_and(|s| may_open(player, s));
        if !open || !item.may_trade(Player::new(player)) {
            refuse(catalog, player, Msg::NoPermission, &vals);
            return Ok(false);
        }
        nothing = Msg::NoneOfItem;
    }
    match sell_from(
        core,
        ctx,
        player,
        catalog,
        Place::Player(player),
        &pick,
        amount,
    ) {
        Ok(sold) => {
            if sold.lines.is_empty()
                && nothing == Msg::NoneOfItem
                && sold.why.is_none()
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
    let sold = match blocked(catalog, player) {
        Ok(None) => sell_from(core, ctx, player, catalog, from, &Pick::All, u32::MAX),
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
            if kept > 0 && !sold.lines.is_empty() {
                let mut vals = Vals::new(player);
                say(catalog, player, Msg::Kept, vals.number(Var::Kept, kept));
            }
        }
        Err(_) => refuse(catalog, player, Msg::Failed, &Vals::new(player)),
    }
    sold.map(drop)
}

/// Moves everything out of a container that nobody sees any more into the inventory; how many
/// items.
///
/// While the plugin stops no task of it runs any more, so what does not fit is given by the
/// server then, which drops it.
pub fn give_back(ctx: &Ctx<'_>, player: Uuid, container: &Container, stopping: bool) -> u32 {
    let mut kept = 0;
    let moved = (|| {
        let rest = Place::Container(container).read(ctx)?;
        let mut own = Contents::of_player(ctx, player)?;
        let mut changed: Mask = 0;
        let mut drops = Vec::new();
        let mut slot = 0;
        for (from, s) in (0..).zip(&rest.slots) {
            if inventory::is_empty(s) {
                continue;
            }
            kept += inventory::count(s);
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
                None => drops.push(container.slot(from)?),
            }
        }
        own.write_player(ctx, player, changed)?;
        for slot in 0..container.size() {
            container.clear(slot)?;
        }
        if !stopping {
            return inventory::drop_at(ctx, player, drops);
        }
        for stack in &drops {
            ctx.player(player).give(stack)?;
        }
        Ok(())
    })();
    if let Err(e) = moved {
        let mut lost = Vec::new();
        for slot in 0..container.size() {
            if let Ok(stack) = container.slot(slot)
                && !stack.is_empty()
            {
                lost.push(stack.to_snbt().unwrap_or_default());
            }
        }
        soulshale_plugin::error!(
            "{} did not get back what was in the sell screen ({e}): {}",
            uuid_text(player),
            lost.join(" ")
        );
    }
    kept
}
