//! A screen with its stacks, before it is shown.

use soulshale_plugin::abi;
use soulshale_plugin::{Result, Text, Uuid};

use super::{SEARCH_ROWS, TRADE_ROWS, View};
use crate::catalog::{Catalog, Drawn, Icon, NOTHING};
use crate::text::Vals;

/// A screen with its stacks.
pub struct Screen<'a> {
    pub rows: u8,
    pub title: Text,
    pub slots: [abi::ItemStack; 54],
    /// The stacks made for this screen live until it is written.
    pub made: Vec<Drawn<'a>>,
}

impl<'a> Screen<'a> {
    pub fn new(rows: u8, title: Text) -> Screen<'a> {
        Screen {
            rows: rows.clamp(1, 6),
            title,
            slots: [NOTHING; 54],
            made: Vec::new(),
        }
    }

    pub fn size(&self) -> u8 {
        self.rows * 9
    }

    pub fn put(&mut self, slot: u8, stack: Drawn<'a>) {
        if slot < self.size()
            && let Some(place) = self.slots.get_mut(usize::from(slot))
        {
            *place = stack.handle();
            self.made.push(stack);
        }
    }

    pub fn is_free(&self, slot: u8) -> bool {
        self.slots.get(usize::from(slot)) == Some(&NOTHING)
    }

    pub fn icon(&mut self, slot: u8, icon: Option<&'a Icon>, vals: &Vals<'_>) -> Result<()> {
        if let Some(icon) = icon {
            self.put(slot, icon.draw(vals)?);
        }
        Ok(())
    }

    /// Puts one icon into every free slot.
    pub fn fill(&mut self, slots: impl Iterator<Item = u8>, icon: Option<&'a Icon>) -> Result<()> {
        let Some(icon) = icon else {
            return Ok(());
        };
        let stack = icon.draw(&Vals::new(Uuid::from_u128(0)))?;
        for slot in slots {
            if self.is_free(slot)
                && let Some(place) = self.slots.get_mut(usize::from(slot))
            {
                *place = stack.handle();
            }
        }
        self.made.push(stack);
        Ok(())
    }

    pub fn contents(&self) -> &[abi::ItemStack] {
        self.slots
            .get(..usize::from(self.size()))
            .unwrap_or_default()
    }
}

/// The rows of a view, known before it is drawn.
pub fn rows(catalog: &Catalog, view: &View) -> u8 {
    match view {
        View::Main => catalog.settings.menu_rows,
        View::Page { section, page } => catalog
            .sections
            .get(usize::from(*section))
            .and_then(|s| catalog.page(s, *page))
            .map_or(6, |p| p.rows),
        View::Search { .. } => SEARCH_ROWS,
        View::Trade { .. } => TRADE_ROWS,
        View::SellGui(_) => catalog.settings.sell_gui_rows,
    }
}
