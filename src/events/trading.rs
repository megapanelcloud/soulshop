//! A click on an item, and the amount screen.

use std::sync::Arc;

use soulshale_plugin::{Player, Result, raw};

use super::click::{Clicked, Press};
use crate::catalog::{Drawn, Item};
use crate::config::{Click, Knob, Msg};
use crate::inventory;
use crate::logic::amounts::{results, steps};
use crate::logic::market::Side;
use crate::menus::{ADD, Artist, Bar, CONFIRM, MAX, REMOVE, TRADE_ROWS, View};
use crate::shopfile::MAX_AMOUNT;
use crate::text::{Vals, Var};
use crate::trade::{self, Pick};

impl Clicked<'_> {
    /// A click on an item for trading.
    pub fn item(&self, index: u32, item: &Item, view: View) -> Result<()> {
        if !item.is_traded() {
            return Ok(());
        }
        let clicks = &self.catalog.settings.clicks;
        let click = match self.press {
            Press::Left => clicks.left,
            Press::Right => clicks.right,
            Press::ShiftLeft => clicks.shift_left,
            Press::ShiftRight => clicks.shift_right,
            Press::Drop => clicks.drop,
        };
        let stack = u32::from(item.max_stack);
        match click {
            Click::None => Ok(()),
            Click::Buy | Click::Sell => self.open_trade(index, item, click, view),
            Click::BuyOne => self.buy(index, 1, view),
            Click::BuyStack => self.buy(index, stack, view),
            Click::SellOne => self.sell(index, 1, view),
            Click::SellStack => self.sell(index, stack, view),
            Click::SellAll => self.sell(index, u32::MAX, view),
        }
    }

    pub fn open_trade(&self, index: u32, item: &Item, click: Click, back: View) -> Result<()> {
        let extra = item.extra.as_deref();
        let (side, price, refusal, min, max) = if click == Click::Buy {
            let (min, max) = extra.map_or((1, MAX_AMOUNT), |e| (e.min_buy, e.max_buy));
            (Side::Buy, item.buy, Msg::NotForSale, min, max)
        } else {
            let (min, max) = extra.map_or((1, MAX_AMOUNT), |e| (e.min_sell, e.max_sell));
            (Side::Sell, item.sell, Msg::NotWanted, min, max)
        };
        if price <= 0.0 {
            let vals = Vals::new(self.player);
            trade::refuse(self.catalog, self.player, refusal, &vals);
            return Ok(());
        }
        self.go(View::Trade {
            item: index,
            side,
            amount: extra.map_or(1, |e| e.amount.min(max)).max(min),
            back: Arc::new(back),
        })
    }

    pub fn buy(&self, index: u32, amount: u32, view: View) -> Result<()> {
        let done = trade::buy(
            self.core,
            self.ctx,
            self.player,
            self.catalog,
            index,
            amount,
        )?;
        self.after(index, done, view)
    }

    pub fn sell(&self, index: u32, amount: u32, view: View) -> Result<()> {
        let done = trade::sell(
            self.core,
            self.ctx,
            self.player,
            self.catalog,
            Pick::Item(index),
            amount,
        )?;
        self.after(index, done, view)
    }

    /// Shows the new balance and what is left, or closes.
    pub fn after(&self, index: u32, done: bool, view: View) -> Result<()> {
        let closes = self
            .catalog
            .item(index)
            .and_then(|i| i.extra.as_deref())
            .is_some_and(|e| e.close);
        if done && (closes || self.catalog.settings.close_after_trade) {
            return self.close();
        }
        match view {
            // Its amount and total show what is left now.
            View::Trade { .. } => self.show(view),
            _ => self.refresh(index, done, view),
        }
    }

    /// Draws what a trade changes on a page: the item's limits and the balance.
    pub fn refresh(&self, index: u32, done: bool, view: View) -> Result<()> {
        let catalog = self.catalog;
        let player = Player::new(self.player);
        let Some((item, section)) = catalog
            .item(index)
            .and_then(|item| Some((item, catalog.section_of(item)?)))
        else {
            return Ok(());
        };
        let (title, slot, balance) = match &view {
            View::Page { page, .. } => {
                let Some(page) = catalog.page(section, *page) else {
                    return Ok(());
                };
                let balance = catalog
                    .button_slot(Knob::Balance)
                    .map(|slot| page.rows * 9 - 9 + slot)
                    .filter(|&slot| {
                        let mut items = catalog.page_items(page);
                        !items.any(|(_, i)| i.slot == slot && i.is_shown(player))
                    });
                let face = section.faces.get(catalog.language(self.player));
                let title = page.title.as_ref().unwrap_or(&face.title);
                (title, Some(item.slot), balance)
            }
            View::Search { found, page, .. } => {
                let slot = results(found, *page).iter().position(|&i| i == index);
                let slot = slot.and_then(|s| u8::try_from(s).ok());
                (&catalog.words(self.player).search_title, slot, None)
            }
            _ => return self.show(view),
        };
        if title.is_live() {
            return self.show(view);
        }
        let artist = Artist::new(self.core, self.ctx, self.player, catalog);
        let put = |slot: u8, stack: &Drawn<'_>| {
            let holder = inventory::menu_holder(self.player);
            raw::inventories::set_slots(self.ctx, &holder, slot.into(), &[stack.handle()])
        };
        if let Some(slot) = slot.filter(|_| item.is_live()) {
            let rates = catalog.rates(player, &section.name);
            put(
                slot,
                &Drawn::Made(artist.item(item, section, rates, 1, true)?),
            )?;
        }
        if let Some(slot) = balance.filter(|_| done)
            && let Some(icon) = artist.button(Knob::Balance)
        {
            let mut vals = Vals::new(self.player);
            vals.set(Var::Balance, artist.balance(&section.currency));
            put(slot, &icon.draw(&vals)?)?;
        }
        Ok(())
    }

    pub fn trade(
        &self,
        slot: u8,
        index: u32,
        side: Side,
        amount: u32,
        back: &Arc<View>,
    ) -> Result<()> {
        let Some(item) = self.catalog.item(index) else {
            return Ok(());
        };
        let view = |amount| View::Trade {
            item: index,
            side,
            amount,
            back: Arc::clone(back),
        };
        let extra = item.extra.as_deref();
        let (min, max) = match side {
            Side::Buy => extra.map_or((1, crate::shopfile::MAX_AMOUNT), |e| (e.min_buy, e.max_buy)),
            Side::Sell => extra.map_or((1, crate::shopfile::MAX_AMOUNT), |e| {
                (e.min_sell, e.max_sell)
            }),
        };
        let steps = steps(item.max_stack);
        let step = |slots: [u8; 3], reverse: bool| {
            let at = slots.iter().position(|&s| s == slot)?;
            steps.get(if reverse { 2 - at } else { at }).copied()
        };
        match self.button(slot, TRADE_ROWS, Bar::TRADE) {
            Some(Knob::Back) => return self.go(View::clone(back)),
            Some(Knob::Close) => return self.leave(),
            _ => {}
        }
        let wanted = match slot {
            CONFIRM if side == Side::Buy => return self.buy(index, amount, view(amount)),
            CONFIRM => return self.sell(index, amount, view(amount)),
            MAX if side == Side::Buy => {
                trade::most_to_buy(self.core, self.ctx, self.player, self.catalog, item)?
            }
            MAX => trade::most_to_sell(self.core, self.ctx, self.player, self.catalog, index)?,
            _ => match (step(REMOVE, false), step(ADD, true)) {
                (Some(step), _) => amount.saturating_sub(step),
                // From one to a whole stack, not to one more than it.
                (_, Some(step)) if amount == 1 && step > 1 => step,
                (_, Some(step)) => amount.saturating_add(step),
                _ => return Ok(()),
            },
        };
        let wanted = wanted.clamp(min, max);
        if wanted == amount {
            return Ok(());
        }
        self.go(view(wanted))
    }
}
