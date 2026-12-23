//! The screen on which an amount is chosen.

use soulshale_plugin::{Player, Result};

use super::screen::Screen;
use super::{ADD, Artist, BACK, CONFIRM, ITEM, MAX, REMOVE, TRADE_ROWS};
use crate::catalog::{Drawn, Item};
use crate::config::Knob;
use crate::core::now;
use crate::logic::amounts::steps;
use crate::logic::market::Side;
use crate::text::{Vals, Var};

impl<'a> Artist<'a> {
    pub fn trade(&self, item: &'a Item, side: Side, amount: u32) -> Result<Option<Screen<'a>>> {
        let catalog = self.catalog;
        let Some(section) = catalog.section_of(item) else {
            return Ok(None);
        };
        let settings = &catalog.settings;
        let rates = catalog.rates(Player::new(self.player), &section.name);
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*section.plain_title)
            .set(Var::Item, item.name());
        let (title, confirm) = match side {
            Side::Buy => (&settings.buy_title, Knob::ConfirmBuy),
            Side::Sell => (&settings.sell_title, Knob::ConfirmSell),
        };
        let mut screen = Screen::new(TRADE_ROWS, title.render(&vals));
        screen.put(ITEM, Drawn::Made(self.item(item, section, rates, amount)?));
        for (slots, knob) in [(REMOVE, Knob::Remove), (ADD, Knob::Add)] {
            let mut steps = steps(item.max_stack);
            if knob == Knob::Add {
                steps.reverse();
            }
            for (slot, step) in slots.into_iter().zip(steps) {
                let Some(icon) = catalog.button(knob) else {
                    continue;
                };
                vals.number(Var::Amount, step);
                let stack = match icon.draw(&vals)? {
                    Drawn::Fixed(stack) => stack.try_clone()?,
                    Drawn::Made(stack) => stack,
                };
                stack.set_count(step)?;
                screen.put(slot, Drawn::Made(stack));
            }
        }
        let unit = catalog.unit(item, rates);
        let factor = item
            .rules()
            .and_then(|(number, rules)| {
                self.core
                    .ledger(catalog, |m| m.factor(number, rules, side, amount, now()))
            })
            .unwrap_or(1.0);
        let total = match side {
            Side::Buy => section.currency.cost(unit.buy * factor * f64::from(amount)),
            Side::Sell => section
                .currency
                .yields(unit.sell * factor * f64::from(amount)),
        };
        vals.number(Var::Amount, amount)
            .set(Var::Total, section.currency.text(total, settings))
            .set(Var::Balance, self.balance(section));
        screen.icon(CONFIRM, catalog.button(confirm), &vals)?;
        screen.icon(MAX, catalog.button(Knob::Max), &vals)?;
        screen.icon(BACK, catalog.button(Knob::Back), &vals)?;
        screen.fill(0..screen.size(), catalog.button(Knob::Fill))?;
        Ok(Some(screen))
    }
}
