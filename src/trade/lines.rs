//! Which slots of an inventory the shop buys, and as which offer.

use soulshale_plugin::{Player, Uuid};

use super::{Pick, may_open};
use crate::catalog::{self, Catalog, Item};
use crate::inventory::{self, Contents};

/// The counts of the slots that hold `item`, 0 for empty slots.
pub fn counts(contents: &Contents, item: &Item) -> Vec<Option<u32>> {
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

pub struct Held {
    pub slot: usize,
    pub count: u32,
    /// The part of the price it is worth, for damaged tools.
    pub worth: f64,
}

/// The slots that go to one offer.
pub struct Line {
    pub index: u32,
    pub slots: Vec<Held>,
}

/// Finds an offer for every slot `pick` names. Only the plain item sells as the plain item:
/// one with a name, enchantments or contents is worth something to its owner.
pub fn lines(catalog: &Catalog, player: Uuid, contents: &Contents, pick: &Pick) -> Vec<Line> {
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
