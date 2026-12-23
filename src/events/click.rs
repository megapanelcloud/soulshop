//! Which click on which slot of a shop does what.

use std::sync::Arc;

use soulshale_plugin::abi::events::click;
use soulshale_plugin::event::{ClickEvent, Event as _};
use soulshale_plugin::{Ctx, LockedSlots, Player, Result, Uuid};

use super::is_plugin_menu;
use crate::catalog::{Catalog, Section};
use crate::config::{Knob, Msg};
use crate::core::Core;
use crate::logic::amounts::{RESULTS, results};
use crate::menus::{From, SEARCH_ROWS, View, show};
use crate::shopfile::Act;
use crate::text::Vals;
use crate::trade;

/// The five clicks a shop knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Left,
    Right,
    ShiftLeft,
    ShiftRight,
    Drop,
}

pub fn press(kind: u32, button: i32) -> Option<Press> {
    Some(match (kind, button) {
        (click::PICKUP, 0) => Press::Left,
        (click::PICKUP, 1) => Press::Right,
        (click::QUICK_MOVE, 0) => Press::ShiftLeft,
        (click::QUICK_MOVE, 1) => Press::ShiftRight,
        (click::THROW, _) => Press::Drop,
        _ => return None,
    })
}

pub fn on_click(core: &Arc<Core>, ctx: &Ctx<'_>, e: &mut ClickEvent<'_>) -> Result<()> {
    if !is_plugin_menu(e.flags()) {
        return Ok(());
    }
    let player = e.player();
    let Some(session) = core.session(player) else {
        return Ok(());
    };
    if matches!(session.view, View::SellGui(_)) {
        return Ok(());
    }
    let refused = e.is_cancelled();
    let size = u32::from(session.rows) * 9;
    LockedSlots::top(size).guard_click(e);
    let slot = u8::try_from(e.slot()).ok().filter(|&s| u32::from(s) < size);
    let (Some(slot), Some(press), false) = (slot, press(e.click(), e.button()), refused) else {
        return Ok(());
    };
    let catalog = core.catalog();
    if !Arc::ptr_eq(&catalog, &session.catalog) {
        // Its slots may mean something else by now.
        trade::say(&catalog, player, Msg::Reloaded, &Vals::new(player));
        return ctx.player(player).menu().close();
    }
    let clicked = Clicked {
        core,
        ctx,
        player,
        catalog: &catalog,
        press,
    };
    trade::play(catalog.settings.click_sound.as_ref(), player);
    match &session.view {
        View::Main => clicked.main(slot),
        View::Page { section, page } => clicked.page(slot, *section, *page),
        View::Search { query, found, page } => clicked.search(slot, query, found, *page),
        View::Trade {
            item,
            side,
            amount,
            back,
        } => clicked.trade(slot, *item, *side, *amount, back),
        View::SellGui(_) => Ok(()),
    }
}

/// A click on a slot of a shop.
pub struct Clicked<'a> {
    pub core: &'a Arc<Core>,
    pub ctx: &'a Ctx<'a>,
    pub player: Uuid,
    pub catalog: &'a Arc<Catalog>,
    pub press: Press,
}

impl Clicked<'_> {
    pub fn show(&self, view: View) -> Result<()> {
        show(
            self.core,
            self.ctx,
            self.player,
            view,
            From::Click,
            self.catalog,
        )
    }

    pub fn close(&self) -> Result<()> {
        self.ctx.player(self.player).menu().close()
    }

    /// The button of a page's last row in this slot.
    pub fn button(&self, slot: u8, rows: u8) -> Option<Knob> {
        let place = slot.checked_sub(rows * 9 - 9)?;
        [Knob::Previous, Knob::Back, Knob::Next]
            .into_iter()
            .find(|&knob| self.catalog.button_slot(knob) == Some(place))
    }

    pub fn open_section(&self, index: u16, section: &Section) -> Result<()> {
        if !trade::may_open(self.player, section) {
            trade::refuse(
                self.catalog,
                self.player,
                Msg::NoPermission,
                &Vals::new(self.player),
            );
            return Ok(());
        }
        self.show(View::Page {
            section: index,
            page: 0,
        })
    }

    pub fn main(&self, slot: u8) -> Result<()> {
        let found = (0..)
            .zip(&*self.catalog.sections)
            .find(|(_, s)| s.slot == Some(slot));
        match found {
            Some((index, section)) => {
                let hidden =
                    self.catalog.settings.hide_forbidden && !trade::may_open(self.player, section);
                if hidden {
                    return Ok(());
                }
                self.open_section(index, section)
            }
            None => Ok(()),
        }
    }

    pub fn page(&self, slot: u8, index: u16, number: u16) -> Result<()> {
        let Some((section, page)) = self
            .catalog
            .sections
            .get(usize::from(index))
            .and_then(|s| Some((s, self.catalog.page(s, number)?)))
        else {
            return Ok(());
        };
        let view = |page| View::Page {
            section: index,
            page,
        };
        let hit = self
            .catalog
            .page_items(page)
            .find(|(_, i)| i.slot == slot && i.is_shown(Player::new(self.player)));
        if let Some((item_index, item)) = hit {
            return match item.extra.as_deref().map(|e| &e.act) {
                Some(Act::Close) => self.close(),
                Some(Act::Back) => self.show(View::Main),
                Some(Act::PageBack) if number > 0 => self.show(view(number - 1)),
                Some(Act::PageNext) if number + 1 < section.pages => self.show(view(number + 1)),
                Some(Act::PageBack | Act::PageNext) => Ok(()),
                Some(Act::Section(name)) => match self.catalog.section(name) {
                    Some((to, section)) => self.open_section(to, section),
                    None => Ok(()),
                },
                Some(Act::None) | None => self.item(item_index, item, view(number)),
            };
        }
        match self.button(slot, page.rows) {
            Some(Knob::Previous) if number > 0 => self.show(view(number - 1)),
            Some(Knob::Next) if number + 1 < section.pages => self.show(view(number + 1)),
            Some(Knob::Back) => self.show(View::Main),
            _ => Ok(()),
        }
    }

    pub fn search(
        &self,
        slot: u8,
        query: &Arc<str>,
        found: &Arc<[u32]>,
        number: u16,
    ) -> Result<()> {
        let view = |page| View::Search {
            query: Arc::clone(query),
            found: Arc::clone(found),
            page,
        };
        if let Some(&index) = results(found, number).get(usize::from(slot)) {
            return match self.catalog.item(index) {
                Some(item) => self.item(index, item, view(number)),
                None => Ok(()),
            };
        }
        let more = found.len() > (usize::from(number) + 1) * RESULTS;
        match self.button(slot, SEARCH_ROWS) {
            Some(Knob::Previous) if number > 0 => self.show(view(number - 1)),
            Some(Knob::Next) if more => self.show(view(number + 1)),
            Some(Knob::Back) => self.show(View::Main),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_clicks_do_something() {
        assert_eq!(press(click::PICKUP, 0), Some(Press::Left));
        assert_eq!(press(click::QUICK_MOVE, 1), Some(Press::ShiftRight));
        for kind in [
            click::SWAP,
            click::CLONE,
            click::QUICK_CRAFT,
            click::PICKUP_ALL,
        ] {
            assert_eq!(press(kind, 0), None);
        }
    }
}
