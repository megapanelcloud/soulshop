//! The screen on which an amount is chosen.

use soulshale_plugin::{Player, Result};

use super::bar::Bar;
use super::screen::Screen;
use super::{ADD, Artist, CONFIRM, ITEM, MAX, REMOVE, TRADE_ROWS};
use crate::catalog::{Drawn, Item, Section};
use crate::config::{Knob, Lore};
use crate::core::now;
use crate::inventory::Contents;
use crate::logic::amounts::steps;
use crate::logic::market::Side;
use crate::logic::outlook::{self, Outlook};
use crate::logic::slots;
use crate::text::{Vals, Var};
use crate::trade;

impl<'a> Artist<'a> {
    pub fn trade(&self, index: u32, side: Side, amount: u32) -> Result<Option<Screen<'a>>> {
        let catalog = self.catalog;
        let Some((item, section)) = catalog
            .item(index)
            .and_then(|item| Some((item, catalog.section_of(item)?)))
        else {
            return Ok(None);
        };
        let settings = &catalog.settings;
        let rates = catalog.rates(Player::new(self.player), &section.name);
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*section.faces.get(self.language).plain_title)
            .set(Var::Item, item.name());
        let (title, confirm) = match side {
            Side::Buy => (&self.words().buy_title, Knob::ConfirmBuy),
            Side::Sell => (&self.words().sell_title, Knob::ConfirmSell),
        };
        let mut screen = Screen::new(TRADE_ROWS, title.render(&vals));
        let shown = self.item(item, section, rates, amount, false)?;
        screen.put(ITEM, Drawn::Made(shown));
        for (slots, knob) in [(REMOVE, Knob::Remove), (ADD, Knob::Add)] {
            let mut steps = steps(item.max_stack);
            if knob == Knob::Add {
                steps.reverse();
            }
            for (slot, step) in slots.into_iter().zip(steps) {
                let Some(icon) = self.button(knob) else {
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
        let cost = |n: u32| {
            let factor = item
                .rules()
                .and_then(|(number, rules)| {
                    self.core
                        .ledger(catalog, |m| m.factor(number, rules, side, n, now()))
                })
                .unwrap_or(1.0);
            match side {
                Side::Buy => section.currency.cost(unit.buy * factor * f64::from(n)),
                Side::Sell => section.currency.yields(unit.sell * factor * f64::from(n)),
            }
        };
        let outlook = self.outlook((index, item, section), side, amount, &cost)?;
        vals.number(Var::Amount, amount)
            .set(
                Var::Total,
                section.currency.text(cost(amount), settings, self.words()),
            )
            .set(Var::Balance, self.balance(&section.currency));
        self.confirm(&mut screen, confirm, outlook, &mut vals)?;
        screen.icon(MAX, self.button(Knob::Max), &vals)?;
        self.buttons(&mut screen, Some(section), Bar::TRADE, &mut vals)?;
        screen.fill(0..screen.size(), self.button(Knob::Fill))?;
        Ok(Some(screen))
    }

    fn outlook(
        &self,
        (index, item, section): (u32, &Item, &Section),
        side: Side,
        amount: u32,
        cost: &dyn Fn(u32) -> f64,
    ) -> Result<Outlook> {
        let left = item.rules().and_then(|(number, rules)| {
            self.core.ledger(self.catalog, |m| {
                m.left(number, self.player.to_u128(), rules, side, now())
            })?
        });
        if side == Side::Sell {
            let most = trade::most_to_sell(self.core, self.ctx, self.player, self.catalog, index)?;
            return Ok(outlook::selling(amount, most, left));
        }
        let room = if item.extra.as_deref().is_none_or(|e| e.give) {
            let contents = Contents::of_player(self.ctx, self.player)?;
            slots::room(&trade::counts(&contents, item), u32::from(item.max_stack))
        } else {
            u32::MAX
        };
        let balance = section.currency.balance(self.ctx, self.player)?;
        Ok(outlook::buying(amount, room, left, |n| {
            balance.is_none_or(|b| cost(n) <= b)
        }))
    }

    /// The confirm button, with why the trade would not go as set below it.
    fn confirm(
        &self,
        screen: &mut Screen<'a>,
        knob: Knob,
        outlook: Outlook,
        vals: &mut Vals<'_>,
    ) -> Result<()> {
        let Some(icon) = self.button(knob) else {
            return Ok(());
        };
        let line = match outlook {
            Outlook::Ready => None,
            Outlook::Only(n) => {
                vals.number(Var::Limit, n);
                Some(Lore::OnlySome)
            }
            Outlook::SoldOut => Some(Lore::SoldOut),
            Outlook::NoRoom => Some(Lore::NoRoom),
            Outlook::NothingHeld => Some(Lore::NoneHeld),
            Outlook::TooPoor => Some(Lore::NoMoney),
        };
        let stack = match line.and_then(|line| self.words().lore(line)) {
            Some(more) => icon.draw_with(vals, more)?,
            None => icon.draw(vals)?,
        };
        screen.put(CONFIRM, stack);
        Ok(())
    }
}
