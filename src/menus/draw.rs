//! Draws one screen for one player: the main menu, a page and search results.

use soulshale_plugin::{Ctx, Player, Result, Uuid};

use super::bar::{Bar, ORDER};
use super::screen::Screen;
use super::{SEARCH_ROWS, View};
use crate::catalog::{Catalog, Drawn, Icon, Page, Section};
use crate::config::{Knob, Words};
use crate::core::Core;
use crate::currency::Currency;
use crate::logic::amounts::{RESULTS, results};
use crate::text::{Vals, Var};
use crate::trade;

/// Draws one screen for one player.
pub struct Artist<'a> {
    pub core: &'a Core,
    pub ctx: &'a Ctx<'a>,
    pub player: Uuid,
    pub catalog: &'a Catalog,
    /// The language the player reads.
    pub language: usize,
}

impl<'a> Artist<'a> {
    pub fn new(core: &'a Core, ctx: &'a Ctx<'a>, player: Uuid, catalog: &'a Catalog) -> Self {
        Artist {
            core,
            ctx,
            player,
            catalog,
            language: catalog.language(player),
        }
    }

    pub fn words(&self) -> &'a Words {
        self.catalog.settings.words.get(self.language)
    }

    pub fn button(&self, knob: Knob) -> Option<&'a Icon> {
        self.catalog.button(knob, self.language)
    }

    pub fn balance(&self, currency: &Currency) -> String {
        match currency.balance(self.ctx, self.player) {
            Ok(Some(balance)) => currency.text(balance, &self.catalog.settings, self.words()),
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
            } => self.trade(*item, *side, *amount)?,
            View::SellGui(_) => None,
        })
    }

    pub fn main(&self) -> Result<Screen<'a>> {
        let settings = &self.catalog.settings;
        let mut vals = Vals::new(self.player);
        let mut screen = Screen::new(settings.menu_rows, self.words().menu_title.render(&vals));
        let mut shown = false;
        for section in &self.catalog.sections {
            let Some(slot) = section.slot else {
                continue;
            };
            let face = section.faces.get(self.language);
            if trade::may_open(self.player, section) {
                screen.icon(slot, Some(&face.icon), &vals)?;
            } else if settings.hide_forbidden {
                continue;
            } else {
                vals.set(Var::Section, &*face.plain_title);
                screen.icon(slot, self.button(Knob::Locked), &vals)?;
            }
            shown = true;
        }
        if !shown {
            self.empty(&mut screen, &vals)?;
        }
        let last = screen.size() - 9;
        for (knob, row) in [(Knob::Close, last), (Knob::Info, 0)] {
            let Some(slot) = self.catalog.button_slot(knob).map(|column| row + column) else {
                continue;
            };
            if screen.is_free(slot) {
                if knob == Knob::Info {
                    vals.set(Var::Balance, self.balance(&self.catalog.money));
                }
                screen.icon(slot, self.button(knob), &vals)?;
            }
        }
        screen.fill(0..screen.size(), self.button(Knob::Fill))?;
        Ok(screen)
    }

    /// Says in the middle of a screen that there is nothing on it.
    fn empty(&self, screen: &mut Screen<'a>, vals: &Vals<'_>) -> Result<()> {
        let middle = (screen.rows - 1) / 2 * 9 + 4;
        screen.icon(middle, self.button(Knob::Empty), vals)
    }

    pub fn page(&self, section: &'a Section, page: &'a Page, number: u16) -> Result<Screen<'a>> {
        let face = section.faces.get(self.language);
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*face.plain_title)
            .number(Var::Page, u32::from(number) + 1)
            .number(Var::Pages, u32::from(section.pages));
        let title = page.title.as_ref().unwrap_or(&face.title).render(&vals);
        let mut screen = Screen::new(page.rows, title);
        let player = Player::new(self.player);
        let rates = self.catalog.rates(player, &section.name);
        let mut shown = false;
        for (_, item) in self.catalog.page_items(page) {
            if item.is_shown(player) {
                let stack = self.item(item, section, rates, 1, true)?;
                screen.put(item.slot, Drawn::Made(stack));
                shown = true;
            }
        }
        if !shown {
            self.empty(&mut screen, &vals)?;
        }
        let bar = Bar::paged(number, section.pages, true);
        self.buttons(&mut screen, Some(section), bar, &mut vals)?;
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
        let title = self.words().search_title.render(&vals);
        let mut screen = Screen::new(SEARCH_ROWS, title);
        for (slot, index) in (0..).zip(results(found, number)) {
            if let Some(item) = self.catalog.item(*index)
                && let Some(section) = self.catalog.section_of(item)
            {
                let rates = self.catalog.rates(Player::new(self.player), &section.name);
                let stack = self.item(item, section, rates, 1, true)?;
                screen.put(slot, Drawn::Made(stack));
            }
        }
        self.buttons(
            &mut screen,
            None,
            Bar::paged(number, pages, false),
            &mut vals,
        )?;
        Ok(screen)
    }

    /// The last row: its buttons where nothing else is.
    pub fn buttons(
        &self,
        screen: &mut Screen<'a>,
        section: Option<&Section>,
        bar: Bar,
        vals: &mut Vals<'_>,
    ) -> Result<()> {
        let first = screen.size() - 9;
        for knob in ORDER {
            let Some(column) = self.catalog.button_slot(knob).filter(|_| bar.has(knob)) else {
                continue;
            };
            if !screen.is_free(first + column) {
                continue;
            }
            if let Some(section) = section.filter(|_| knob == Knob::Balance) {
                vals.set(Var::Balance, self.balance(&section.currency));
            }
            screen.icon(first + column, self.button(knob), vals)?;
        }
        screen.fill(first..screen.size(), self.button(Knob::Fill))
    }
}
