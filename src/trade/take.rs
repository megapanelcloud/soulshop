//! The first half of a sale: the other plugins are asked, then the items are taken.

use std::sync::Arc;

use soulshale_plugin::{Ctx, ItemStack, Player, Result, Uuid};

use super::Pick;
use super::deal::Deal;
use super::lines::{Line, lines};
use super::settle::settle;
use crate::catalog::{Catalog, Item, Section};
use crate::config::Msg;
use crate::core::{Core, Taken};
use crate::currency::Paid;
use crate::inventory::{self, Contents, Mask, Place};
use crate::logic::market::{Side, Ticket};
use crate::logic::price::Unit;

/// What was sold.
#[derive(Debug, Default)]
pub struct Sold {
    /// The offer and how many.
    pub lines: Vec<(u32, u32)>,
    /// What came in, as text per currency.
    pub total: String,
    /// Why nothing, or not everything, was sold.
    pub why: Option<Trouble>,
    /// An offer stayed because its commands cannot take the player's name.
    pub unsafe_name: bool,
}

#[derive(Debug)]
pub enum Trouble {
    Message(Msg),
    Minimum(u32),
    /// The offer that is used up.
    SoldOut(u32),
    Unpaid(Paid),
}

/// One offer on its way to be sold.
pub struct Sale<'a> {
    pub index: u32,
    pub item: &'a Item,
    pub section: &'a Section,
    pub n: u32,
    pub price: f64,
    pub slots: Mask,
    pub ticket: Option<Ticket>,
}

/// An offer the other plugins have nothing against.
struct Agreed<'a> {
    index: u32,
    item: &'a Item,
    section: &'a Section,
    unit: Unit,
    n: u32,
}

/// A sale in one callback of a player.
pub struct Selling<'a> {
    pub core: &'a Arc<Core>,
    pub ctx: &'a Ctx<'a>,
    pub player: Uuid,
    pub catalog: &'a Catalog,
    pub from: Place<'a>,
}

impl<'a> Selling<'a> {
    /// Fires `soulshop:transaction` for every offer `pick` names.
    fn ask(&self, pick: &Pick, amount: u32, sold: &mut Sold) -> Result<Vec<Agreed<'a>>> {
        let catalog = self.catalog;
        let contents = self.from.read(self.ctx)?;
        let mut agreed = Vec::new();
        for line in lines(catalog, self.player, &contents, pick) {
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
            let n = has.min(amount.max(min)).min(max);
            if n < min {
                sold.why = Some(Trouble::Minimum(min));
                continue;
            }
            let unit = catalog.unit(item, catalog.rates(Player::new(self.player), &section.name));
            let deal = Deal {
                player: self.player,
                side: Side::Sell,
                section,
                item,
                amount: n,
                price: unit.sell * f64::from(n),
            };
            if deal.has_unsafe_name() {
                sold.unsafe_name = true;
                continue;
            }
            if deal.is_cancelled(self.core, self.ctx) {
                sold.why = Some(Trouble::Message(Msg::Cancelled));
                continue;
            }
            agreed.push(Agreed {
                index: line.index,
                item,
                section,
                unit,
                n,
            });
        }
        Ok(agreed)
    }

    /// Takes one offer from the ledger and out of the slots it holds. `None`: there is nothing
    /// to take, and `sold` says why.
    fn take(
        &self,
        offer: &Agreed<'a>,
        line: &Line,
        contents: &mut Contents,
        rests: &mut Vec<ItemStack>,
        sold: &mut Sold,
    ) -> Result<Option<Sale<'a>>> {
        let min = offer.item.extra.as_deref().map_or(1, |e| e.min_sell);
        let has: u32 = line.slots.iter().map(|s| s.count).sum();
        let mut n = offer.n.min(has);
        if n < min {
            sold.why = Some(Trouble::Minimum(min));
            return Ok(None);
        }
        let mut factor = 1.0;
        let mut ticket = None;
        if let Some(rules) = offer.item.rules() {
            match self
                .core
                .take(self.catalog, self.player, rules, Side::Sell, n)
            {
                Taken::Some(left, f, t) => (n, factor, ticket) = (left, f, Some(t)),
                Taken::Nothing => n = 0,
                Taken::Reloaded => {
                    sold.why = Some(Trouble::Message(Msg::Reloaded));
                    return Ok(None);
                }
            }
            if n < min {
                self.put_back(ticket);
                sold.why = Some(Trouble::SoldOut(line.index));
                return Ok(None);
            }
        }
        match remove(offer.item, line, n, contents, rests) {
            Ok((slots, worth)) => Ok(Some(Sale {
                index: offer.index,
                item: offer.item,
                section: offer.section,
                n,
                price: offer.unit.sell * factor * worth,
                slots,
                ticket,
            })),
            Err(e) => {
                self.put_back(ticket);
                Err(e)
            }
        }
    }

    pub fn put_back(&self, ticket: Option<Ticket>) {
        if let Some(ticket) = ticket {
            self.core.put_back(self.catalog, ticket);
        }
    }

    /// Sells what `pick` names, up to `amount` per offer.
    pub fn run(&self, pick: &Pick, amount: u32) -> Result<Sold> {
        let mut sold = Sold::default();
        let agreed = self.ask(pick, amount, &mut sold)?;
        // A listener may have changed the slots: what is sold is what is there now.
        let mut contents = self.from.read(self.ctx)?;
        let before = contents.slots.clone();
        let mut sales: Vec<Sale<'a>> = Vec::new();
        // The rests of stacks with components; they live until they are written.
        let mut rests: Vec<ItemStack> = Vec::new();
        for line in lines(self.catalog, self.player, &contents, pick) {
            let Some(offer) = agreed.iter().find(|a| a.index == line.index) else {
                continue;
            };
            match self.take(offer, &line, &mut contents, &mut rests, &mut sold) {
                Ok(sale) => sales.extend(sale),
                Err(e) => {
                    sales.iter().for_each(|s| self.put_back(s.ticket));
                    return Err(e);
                }
            }
        }
        let changed = sales.iter().fold(0, |all, s| all | s.slots);
        let catalog = self.catalog;
        if let Err(e) = self
            .from
            .write(self.ctx, &contents.slots, changed, |id| catalog.key(id))
        {
            sales.iter().for_each(|s| self.put_back(s.ticket));
            return Err(e);
        }
        drop(rests);
        settle(self, &before, sales, &mut sold)?;
        Ok(sold)
    }
}

/// Takes `n` items out of the slots of a line, the hotbar last; the changed slots and how many
/// full prices they are worth.
fn remove(
    item: &Item,
    line: &Line,
    n: u32,
    contents: &mut Contents,
    rests: &mut Vec<ItemStack>,
) -> Result<(Mask, f64)> {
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
                let stack = stack.try_clone()?;
                stack.set_count(rest)?;
                inventory::set_stack(&mut contents.slots, &mut slots, held.slot, &stack);
                rests.push(stack);
            }
            _ => inventory::set_plain(&mut contents.slots, &mut slots, held.slot, item.id, rest),
        }
    }
    Ok((slots, worth))
}
