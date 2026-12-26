//! The offers of a shop as `logic::loops` compares them, one for each item of the catalog.

use std::collections::HashMap;

use soulshale_plugin::{ItemStack, Result};

use crate::catalog::{self, Catalog, Item, Section};
use crate::currency::Kind;
use crate::logic::loops::{self, Offer, Terms};
use crate::logic::price::Rates;

/// What can be traded for what: numbers for currencies and items.
#[derive(Default)]
struct Goods<'c> {
    next: u32,
    /// Plain items by their number on the server.
    plain: HashMap<u32, u32>,
    /// Items with components of their own.
    special: Vec<(u32, &'c ItemStack, u32)>,
    money: Option<u32>,
    levels: Option<u32>,
}

impl<'c> Goods<'c> {
    fn plain(&mut self, id: u32) -> u32 {
        let next = &mut self.next;
        *self.plain.entry(id).or_insert_with(|| {
            *next += 1;
            *next
        })
    }

    /// All currencies of the economy plugin count as one: what one is worth in another is not
    /// known here.
    fn currency(&mut self, kind: &Kind) -> u32 {
        let slot = match kind {
            Kind::Item(_, id, _) => return self.plain(*id),
            Kind::Economy(_) => &mut self.money,
            Kind::Levels => &mut self.levels,
        };
        *slot.get_or_insert_with(|| {
            self.next += 1;
            self.next
        })
    }

    fn item(&mut self, catalog: &Catalog, item: &'c Item) -> Result<u32> {
        let Some(product) = item.product() else {
            return Ok(self.plain(item.id));
        };
        // What can be sold as the plain item is the plain item.
        let damaged = catalog.settings.sell_damaged && catalog::wear(product, item).is_some();
        if damaged || product.same(&ItemStack::new(item.key, 1)?)? {
            return Ok(self.plain(item.id));
        }
        for &(id, stack, good) in &self.special {
            if id == item.id && stack.same(product)? {
                return Ok(good);
            }
        }
        self.next += 1;
        self.special.push((item.id, product, self.next));
        Ok(self.next)
    }
}

/// The best discount and sell multiplier anybody has in a section.
fn best_rates(catalog: &Catalog, section: &Section) -> Rates {
    let best = |groups: &[crate::config::Group], from: f64| {
        groups
            .iter()
            .filter_map(|g| g.value(&section.name))
            .fold(from, f64::max)
    };
    let settings = &catalog.settings;
    Rates::new(
        best(&settings.discounts, 0.0),
        best(&settings.multipliers, 1.0),
    )
}

/// The offer of each item of the catalog, at the best prices a player can get.
pub fn of(catalog: &Catalog) -> Result<Vec<Offer>> {
    let mut goods = Goods::default();
    let mut offers = Vec::with_capacity(catalog.items.len());
    for item in &catalog.items {
        let Some(section) = catalog.section_of(item) else {
            // Keeps the numbers of the catalog; trades nothing.
            offers.push(Offer {
                item: 0,
                currency: 0,
                buy: 0.0,
                sell: 0.0,
            });
            continue;
        };
        // A hidden item cannot be bought, and one that is not given brings no item.
        let bought = !item.hidden && item.extra.as_deref().is_none_or(|e| e.give);
        let dynamic = item.rules().and_then(|(_, rules)| rules.dynamic);
        let (buy, sell) = loops::worst(Terms {
            buy: item.buy,
            sell: item.sell,
            rates: best_rates(catalog, section),
            capped: catalog.settings.never_sell_above_buy,
            rise: dynamic.map_or(0.0, |d| d.up),
            fall: dynamic.map_or(0.0, |d| d.down),
        });
        offers.push(Offer {
            item: goods.item(catalog, item)?,
            currency: goods.currency(&section.currency.kind),
            buy: if bought { buy } else { 0.0 },
            sell,
        });
    }
    Ok(offers)
}
