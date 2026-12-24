//! An item with its prices and limits below it.

use soulshale_plugin::{ItemStack, Result};

use super::Artist;
use crate::catalog::{self, Item, Section};
use crate::config::{Click, Lore};
use crate::core::now;
use crate::logic::duration::time_left_in;
use crate::logic::market::Side;
use crate::logic::price::{Rates, number};
use crate::text::{Vals, Var};

/// What the ledger says about an item to one player.
struct Ledger {
    /// What the prices are multiplied with.
    buy: f64,
    sell: f64,
    stock: Option<u32>,
    buy_left: Option<u32>,
    sell_left: Option<u32>,
    restock: Option<u64>,
}

impl Ledger {
    /// An item without limits.
    const OPEN: Ledger = Ledger {
        buy: 1.0,
        sell: 1.0,
        stock: None,
        buy_left: None,
        sell_left: None,
        restock: None,
    };
}

impl Artist<'_> {
    fn ledger(&self, item: &Item) -> Ledger {
        let Some((i, rules)) = item.rules() else {
            return Ledger::OPEN;
        };
        let (who, at) = (self.player.to_u128(), now());
        let read = self.core.ledger(self.catalog, |m| Ledger {
            buy: m.factor(i, rules, Side::Buy, 1, at),
            sell: m.factor(i, rules, Side::Sell, 1, at),
            stock: m.stock(i, rules, Side::Buy, at),
            buy_left: rules
                .buy_limit
                .and_then(|_| m.left(i, who, rules, Side::Buy, at)),
            sell_left: rules
                .sell_limit
                .or(rules.sell_stock)
                .and_then(|_| m.left(i, who, rules, Side::Sell, at)),
            restock: m.restocks_in(i, who, rules, at),
        });
        read.unwrap_or(Ledger::OPEN)
    }

    /// Fills in the values of an item and names the groups of lines that apply to it.
    fn facts<'v>(
        &self,
        item: &Item,
        section: &Section,
        rates: Rates,
        hints: bool,
        vals: &mut Vals<'v>,
    ) -> Vec<Lore> {
        let settings = &self.catalog.settings;
        let mut groups = Vec::with_capacity(8);
        let unit = self.catalog.unit(item, rates);
        let ledger = self.ledger(item);
        if item.buy > 0.0 {
            let price = section.currency.cost(unit.buy * ledger.buy);
            vals.set(
                Var::Buy,
                section.currency.text(price, settings, self.words()),
            );
            groups.push(Lore::Buy);
            if rates.buy < 1.0 {
                vals.set(Var::Discount, number(rates.discount()));
                groups.push(Lore::Discount);
            }
        }
        if item.sell > 0.0 {
            // One item may be worth less than a cent, so this is not rounded down to nothing.
            let price = unit.sell * ledger.sell;
            vals.set(
                Var::Sell,
                section.currency.text(price, settings, self.words()),
            );
            groups.push(Lore::Sell);
        }
        for (var, value, group) in [
            (Var::Stock, ledger.stock, Lore::Stock),
            (Var::BuyLeft, ledger.buy_left, Lore::BuyLeft),
            (Var::SellLeft, ledger.sell_left, Lore::SellLeft),
        ] {
            if let Some(value) = value {
                vals.number(var, value);
                groups.push(group);
            }
        }
        if let Some(seconds) = ledger.restock {
            vals.set(Var::Restock, time_left_in(seconds, &self.words().units));
            groups.push(Lore::Restock);
        }
        if item.buy > 0.0 && (ledger.stock == Some(0) || ledger.buy_left == Some(0)) {
            groups.push(Lore::SoldOut);
        }
        // The amount screen has buttons of its own.
        if !hints {
            return groups;
        }
        if item.buy > 0.0 && settings.clicks.left != Click::None {
            groups.push(Lore::ClickBuy);
        }
        if item.sell > 0.0 && settings.clicks.right != Click::None {
            groups.push(Lore::ClickSell);
        }
        groups
    }

    pub fn item(
        &self,
        item: &Item,
        section: &Section,
        rates: Rates,
        count: u32,
        hints: bool,
    ) -> Result<ItemStack> {
        let extra = item.extra.as_deref();
        let stack = item.stack(count.clamp(1, u32::from(item.max_stack)))?;
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*section.faces.get(self.language).plain_title);
        let groups = self.facts(item, section, rates, hints, &mut vals);
        let mut lore = String::with_capacity(256);
        let own = extra.map(|e| &e.lore).filter(|l| !l.is_empty());
        let words = self.words();
        let shop = groups.iter().filter_map(|g| words.lore(*g));
        for template in own.into_iter().chain(shop) {
            if !lore.is_empty() {
                lore.push(',');
            }
            template.write(&mut lore, &vals);
        }
        let name = extra.and_then(|e| e.shown_name.as_ref()).map(|name| {
            let mut out = String::new();
            name.write(&mut out, &vals);
            out
        });
        catalog::set_texts(
            &stack,
            name.as_deref(),
            (!lore.is_empty()).then_some(lore.as_str()),
        )?;
        Ok(stack)
    }
}
