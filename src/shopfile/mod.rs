//! `sections/<name>.yml` and `shops/<name>.yml`, laid out as EconomyShopGUI's files. Reading
//! them needs no server, only the names of the items.

mod face;
mod item;
mod look;
mod page;
mod reader;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::config::Money;
use crate::logic::market::Rules;
use crate::text::Template;

pub use face::{Face, said};
pub use page::read;

/// The most items one trade may ask for: a full inventory of stacks of 99.
pub const MAX_AMOUNT: u32 = 36 * 99;

/// The items of this server, by name.
#[derive(Debug, Default)]
pub struct Names(HashMap<Box<str>, u32>);

impl Names {
    /// `list` has the ids in the order of their numbers.
    pub fn new(list: &[String]) -> Names {
        Names(
            list.iter()
                .zip(0..)
                .map(|(name, id)| (name.as_str().into(), id))
                .collect(),
        )
    }

    /// The full id and number of `STONE`, `stone` or `minecraft:stone`.
    pub fn find(&self, material: &str) -> Option<(String, u32)> {
        let mut name = material
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_");
        if !name.contains(':') {
            name.insert_str(0, "minecraft:");
        }
        let id = *self.0.get(name.as_str())?;
        Some((name, id))
    }
}

/// How an item looks and what it is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// The item's full id and number.
    pub material: String,
    pub id: u32,
    /// Its components as `(name, SNBT)`, without those only the shop shows.
    pub meta: Vec<(String, String)>,
    /// A whole stack as SNBT instead of `material` and `meta`.
    pub stack: Option<String>,
    /// What the shop shows instead of the item's own name.
    pub shown_name: Option<Template>,
    /// Lines of the item itself, then lines only the shop shows.
    pub lore: Template,
    /// The name for messages, when it has one of its own.
    pub plain_name: Option<Box<str>>,
}

/// What a click on an item does when it is not for trading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Act {
    #[default]
    None,
    Close,
    Back,
    PageBack,
    PageNext,
    /// Opens another section.
    Section(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawItem {
    /// `page1.items.7`.
    pub path: String,
    pub slot: u8,
    pub look: Look,
    /// 0: not for sale, not bought.
    pub buy: f64,
    pub sell: f64,
    /// The amount the amount screen starts with.
    pub amount: u32,
    pub min_buy: u32,
    pub max_buy: u32,
    pub min_sell: u32,
    pub max_sell: u32,
    pub hidden: bool,
    pub give: bool,
    pub close: bool,
    pub permission: Option<String>,
    pub buy_commands: Vec<String>,
    pub sell_commands: Vec<String>,
    pub rules: Rules,
    pub act: Act,
}

#[derive(Debug)]
pub struct RawPage {
    pub title: Option<Template>,
    pub rows: u8,
    pub items: Vec<RawItem>,
}

#[derive(Debug)]
pub struct RawSection {
    pub name: String,
    /// Where it is in the main menu; `None`: the next free slot.
    pub slot: Option<u8>,
    pub title: String,
    pub icon: Look,
    pub hidden: bool,
    pub money: Option<Money>,
    pub fill: Option<Look>,
    pub pages: Vec<RawPage>,
}
