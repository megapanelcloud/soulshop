//! Draws one screen for one player: the main menu, a page and search results.

use soulshale_plugin::{Ctx, Player, Result, Uuid};

use super::screen::Screen;
use super::{SEARCH_ROWS, View};
use crate::catalog::{Catalog, Drawn, Page, Section};
use crate::config::Knob;
use crate::core::Core;
use crate::logic::amounts::{RESULTS, results};
use crate::text::{Vals, Var};
use crate::trade;

/// Draws one screen for one player.
pub struct Artist<'a> {
    pub core: &'a Core,
    pub ctx: &'a Ctx<'a>,
    pub player: Uuid,
    pub catalog: &'a Catalog,
}

impl<'a> Artist<'a> {
    pub fn balance(&self, section: &Section) -> String {
        match section.currency.balance(self.ctx, self.player) {
            Ok(Some(balance)) => section.currency.text(balance, &self.catalog.settings),
            _ => "-".to_owned(),
        }
    }

    pub fn draw(&self, view: &'a View) -> Result<Option<Screen<'a>>> {
        Ok(match view {
            View::Main => Some(self.main()?),
            View::Page { section, page } => {
                let found = self
                    .catalog
                    .sections
                    .get(usize::from(*section))
                    .and_then(|s| Some((s, self.catalog.page(s, *page)?)));
                match found {
                    Some((s, p)) => Some(self.page(s, p, *page)?),
                    None => None,
                }
            }
            View::Search { query, found, page } => Some(self.search(query, found, *page)?),
            View::Trade {
                item, side, amount, ..
            } => match self.catalog.item(*item) {
                Some(item) => self.trade(item, *side, *amount)?,
                None => None,
            },
            View::SellGui(_) => None,
        })
    }

    pub fn main(&self) -> Result<Screen<'a>> {
        let settings = &self.catalog.settings;
        let vals = Vals::new(self.player);
        let mut screen = Screen::new(settings.menu_rows, settings.menu_title.render(&vals));
        for section in &self.catalog.sections {
            if let Some(slot) = section.slot
                && !(settings.hide_forbidden && !trade::may_open(self.player, section))
            {
                screen.icon(slot, Some(&section.icon), &vals)?;
            }
        }
        screen.fill(0..screen.size(), self.catalog.button(Knob::Fill))?;
        Ok(screen)
    }

    pub fn page(&self, section: &'a Section, page: &'a Page, number: u16) -> Result<Screen<'a>> {
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*section.plain_title)
            .number(Var::Page, u32::from(number) + 1)
            .number(Var::Pages, u32::from(section.pages));
        let title = page.title.as_ref().unwrap_or(&section.title).render(&vals);
        let mut screen = Screen::new(page.rows, title);
        let player = Player::new(self.player);
        let rates = self.catalog.rates(player, &section.name);
        for (_, item) in self.catalog.page_items(page) {
            if item.is_shown(player) {
                screen.put(item.slot, Drawn::Made(self.item(item, section, rates, 1)?));
            }
        }
        self.buttons(&mut screen, Some(section), number, section.pages, &mut vals)?;
        if let Some(fill) = &section.fill {
            screen.fill(0..screen.size(), Some(fill))?;
        }
        Ok(screen)
    }

    pub fn search(&self, query: &'a str, found: &[u32], number: u16) -> Result<Screen<'a>> {
        let pages = u16::try_from(found.len().div_ceil(RESULTS)).unwrap_or(u16::MAX);
        let mut vals = Vals::new(self.player);
        vals.set(Var::Query, query)
            .number(Var::Page, u32::from(number) + 1)
            .number(Var::Pages, u32::from(pages));
        let title = self.catalog.settings.search_title.render(&vals);
        let mut screen = Screen::new(SEARCH_ROWS, title);
        for (slot, index) in (0..).zip(results(found, number)) {
            if let Some(item) = self.catalog.item(*index)
                && let Some(section) = self.catalog.section_of(item)
            {
                let rates = self.catalog.rates(Player::new(self.player), &section.name);
                screen.put(slot, Drawn::Made(self.item(item, section, rates, 1)?));
            }
        }
        self.buttons(&mut screen, None, number, pages, &mut vals)?;
        Ok(screen)
    }

    /// The last row of a page: its buttons where no item is.
    pub fn buttons(
        &self,
        screen: &mut Screen<'a>,
        section: Option<&Section>,
        page: u16,
        pages: u16,
        vals: &mut Vals<'_>,
    ) -> Result<()> {
        let first = screen.size() - 9;
        for knob in [Knob::Previous, Knob::Back, Knob::Balance, Knob::Next] {
            let shown = match knob {
                Knob::Previous => page > 0,
                Knob::Next => page + 1 < pages,
                Knob::Balance => section.is_some(),
                _ => true,
            };
            let Some(slot) = self.catalog.button_slot(knob).filter(|_| shown) else {
                continue;
            };
            if !screen.is_free(first + slot) {
                continue;
            }
            if let Some(section) = section.filter(|_| knob == Knob::Balance) {
                vals.set(Var::Balance, self.balance(section));
            }
            screen.icon(first + slot, self.catalog.button(knob), vals)?;
        }
        screen.fill(first..screen.size(), self.catalog.button(Knob::Fill))
    }
}
