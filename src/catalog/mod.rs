//! The shop as it is drawn and traded: everything the files say, looked up and packed once per
//! reload. A plain item takes 56 bytes and its path; only items with extras have more.

mod build;
mod check;
mod icon;

use soulshale_plugin::abi::item_stack;
use soulshale_plugin::{ItemMeta, ItemStack, Key, Player, Result, item_type};

use crate::config::{self, Knob, Settings};
use crate::currency::{Currency, Kind};
use crate::logic::market::Rules;
use crate::logic::markup::{self, translation_key};
use crate::logic::price::{self, Rates, Unit};
use crate::shopfile::{Act, Names};
use crate::text::Template;

pub use build::build;
pub use check::check_numbers;
pub use icon::{Drawn, Icon, set_texts};

/// An item of a shop.
#[derive(Debug)]
pub struct Item {
    pub key: Key,
    /// Its number in `minecraft:item`, as slots carry it.
    pub id: u32,
    /// 0: not for sale, not bought.
    pub buy: f64,
    pub sell: f64,
    pub section: u16,
    pub slot: u8,
    pub max_stack: u8,
    pub hidden: bool,
    /// `page1.items.7`.
    pub path: Box<str>,
    pub extra: Option<Box<Extra>>,
}

/// What only some items have.
#[derive(Debug)]
pub struct Extra {
    /// The stack that is traded, when it has components.
    pub product: Option<ItemStack>,
    pub shown_name: Option<Template>,
    pub lore: Template,
    pub plain_name: Option<Box<str>>,
    pub permission: Option<Box<str>>,
    /// The amount the amount screen starts with.
    pub amount: u32,
    pub min_buy: u32,
    pub max_buy: u32,
    pub min_sell: u32,
    pub max_sell: u32,
    pub give: bool,
    pub close: bool,
    pub buy_commands: Box<[Box<str>]>,
    pub sell_commands: Box<[Box<str>]>,
    pub rules: Rules,
    /// Its number in the market's ledger, when it has rules.
    pub ledger: u32,
    pub act: Act,
}

impl Item {
    pub fn is_traded(&self) -> bool {
        self.buy > 0.0 || self.sell > 0.0
    }

    /// Whether a page or a search shows the item to a player.
    pub fn is_shown(&self, player: Player) -> bool {
        !self.hidden && self.may_trade(player)
    }

    /// Whether what a page shows of the item can change while it is open.
    pub fn is_live(&self) -> bool {
        self.extra.as_deref().is_some_and(|e| {
            !e.rules.is_empty()
                || e.lore.is_live()
                || e.shown_name.as_ref().is_some_and(Template::is_live)
        })
    }

    pub fn product(&self) -> Option<&ItemStack> {
        self.extra.as_deref()?.product.as_ref()
    }

    /// Its limits with its number in the ledger.
    pub fn rules(&self) -> Option<(u32, &Rules)> {
        let extra = self.extra.as_deref()?;
        (!extra.rules.is_empty()).then_some((extra.ledger, &extra.rules))
    }

    /// A stack of the traded item.
    pub fn stack(&self, count: u32) -> Result<ItemStack> {
        match self.product() {
            Some(product) => {
                let stack = product.try_clone()?;
                stack.set_count(count)?;
                Ok(stack)
            }
            None => ItemStack::new(self.key, count),
        }
    }

    /// Its name for messages: a translation key the client knows, or a name of its own.
    pub fn name(&self) -> String {
        if let Some(name) = self.extra.as_deref().and_then(|e| e.plain_name.as_deref()) {
            return name.to_owned();
        }
        self.stack(1)
            .and_then(|s| s.component("minecraft:item_name"))
            .ok()
            .as_deref()
            .and_then(translation_key)
            .unwrap_or_else(|| self.english_name())
    }

    /// Its name for searches and logs.
    pub fn english_name(&self) -> String {
        match self.extra.as_deref().and_then(|e| e.plain_name.as_deref()) {
            Some(name) => name.to_owned(),
            None => markup::pretty(&self.key.name().unwrap_or_default()),
        }
    }

    pub fn may_trade(&self, player: Player) -> bool {
        match self.extra.as_deref().and_then(|e| e.permission.as_deref()) {
            Some(node) => player.has_permission(node).unwrap_or(false),
            None => true,
        }
    }
}

#[derive(Debug)]
pub struct Page {
    pub title: Option<Template>,
    pub rows: u8,
    /// Its items in [`Catalog::items`].
    pub first: u32,
    pub len: u32,
}

#[derive(Debug)]
pub struct Section {
    pub name: Box<str>,
    /// The permission to open it.
    pub node: Box<str>,
    /// Its name for placeholders and messages, without colours.
    pub plain_title: Box<str>,
    pub title: Template,
    pub icon: Icon,
    /// Its place in the main menu; `None`: hidden.
    pub slot: Option<u8>,
    pub currency: Currency,
    pub fill: Option<Icon>,
    /// Its pages in [`Catalog::pages`] and items in [`Catalog::items`].
    pub first_page: u16,
    pub pages: u16,
    pub first: u32,
    pub len: u32,
}

/// The whole shop. Immutable; a reload makes a new one.
#[derive(Debug)]
pub struct Catalog {
    pub settings: Settings,
    /// What shops trade in unless they say otherwise.
    pub money: Currency,
    buttons: Vec<Option<(u8, Icon)>>,
    /// The server's items by name.
    pub names: Names,
    pub sections: Box<[Section]>,
    pub pages: Box<[Page]>,
    pub items: Box<[Item]>,
    /// Item number and index of what the shop buys, sorted.
    wanted: Box<[(u32, u32)]>,
    /// The items with rules, in the order of the ledger.
    ledger: Box<[u32]>,
    /// Which catalog the ledger is numbered for.
    pub generation: u64,
}

fn span<T>(all: &[T], first: u32, len: u32) -> &[T] {
    let first = first as usize;
    all.get(first..first.saturating_add(len as usize))
        .unwrap_or_default()
}

impl Catalog {
    /// A shop without anything, until the files are read.
    pub fn empty() -> Catalog {
        let (settings, _) = config::read("", &mut Vec::new());
        Catalog {
            settings,
            money: Currency {
                kind: Kind::Economy("".into()),
                name: "".into(),
            },
            buttons: Vec::new(),
            names: Names::default(),
            sections: Box::default(),
            pages: Box::default(),
            items: Box::default(),
            wanted: Box::default(),
            ledger: Box::default(),
            generation: 0,
        }
    }

    /// Whether a section trades in the economy plugin's money.
    pub fn needs_economy(&self) -> bool {
        self.sections
            .iter()
            .any(|s| matches!(s.currency.kind, Kind::Economy(_)))
    }

    pub fn button(&self, knob: Knob) -> Option<&Icon> {
        self.buttons.get(knob as usize)?.as_ref().map(|(_, i)| i)
    }

    /// Where a button of a page sits in the last row.
    pub fn button_slot(&self, knob: Knob) -> Option<u8> {
        self.buttons.get(knob as usize)?.as_ref().map(|(s, _)| *s)
    }

    pub fn section(&self, name: &str) -> Option<(u16, &Section)> {
        (0..)
            .zip(&*self.sections)
            .find(|(_, s)| s.name.eq_ignore_ascii_case(name))
    }

    pub fn section_of(&self, item: &Item) -> Option<&Section> {
        self.sections.get(usize::from(item.section))
    }

    /// The items of a section with their indices.
    pub fn section_items(&self, section: &Section) -> impl Iterator<Item = (u32, &Item)> {
        (section.first..).zip(span(&self.items, section.first, section.len))
    }

    /// Page `page` of a section, counted from 0.
    pub fn page(&self, section: &Section, page: u16) -> Option<&Page> {
        let page = (page < section.pages).then(|| section.first_page.checked_add(page))??;
        self.pages.get(usize::from(page))
    }

    pub fn page_items(&self, page: &Page) -> impl Iterator<Item = (u32, &Item)> {
        (page.first..).zip(span(&self.items, page.first, page.len))
    }

    /// The key of an item the shop knows by its number.
    pub fn key(&self, id: u32) -> Option<Key> {
        self.items.iter().find(|i| i.id == id).map(|i| i.key)
    }

    pub fn item(&self, index: u32) -> Option<&Item> {
        self.items.get(index as usize)
    }

    /// An item by `page1.items.7`, or by its last part alone.
    pub fn item_at(&self, section: &Section, path: &str) -> Option<(u32, &Item)> {
        self.section_items(section)
            .find(|(_, i)| &*i.path == path)
            .or_else(|| {
                self.section_items(section)
                    .find(|(_, i)| i.path.rsplit('.').next() == Some(path))
            })
    }

    /// What the shop buys that is made of the item with this number.
    pub fn wanted(&self, id: u32) -> impl Iterator<Item = (u32, &Item)> {
        let from = self.wanted.partition_point(|(i, _)| *i < id);
        self.wanted
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(move |(i, _)| *i == id)
            .filter_map(|&(_, index)| Some((index, self.item(index)?)))
    }

    /// The ledger's keys of the items with rules, in its order.
    pub fn ledger_keys(&self) -> impl Iterator<Item = String> {
        self.ledger.iter().map(|&i| {
            self.item(i)
                .map(|item| {
                    let section = self.section_of(item).map_or("", |s| &s.name);
                    format!("{section}.{}", item.path)
                })
                .unwrap_or_default()
        })
    }

    pub fn ledger_restock(&self, number: u32) -> u32 {
        self.ledger
            .get(number as usize)
            .and_then(|&i| self.item(i)?.rules())
            .map_or(0, |(_, rules)| rules.restock)
    }

    /// The player's best discount and sell multiplier in a section.
    pub fn rates(&self, player: Player, section: &str) -> Rates {
        let best = |groups: &[config::Group], from: f64| {
            groups
                .iter()
                .filter_map(|g| Some((g.value(section)?, &g.node)))
                .fold(from, |best, (value, node)| {
                    if value > best && player.has_permission(node).unwrap_or(false) {
                        value
                    } else {
                        best
                    }
                })
        };
        let settings = &self.settings;
        if settings.discounts.is_empty() && settings.multipliers.is_empty() {
            return Rates::NONE;
        }
        // A multiplier below 1 lowers a group's prices, so it counts when no better one does.
        let multiplier = best(&settings.multipliers, f64::MIN);
        Rates::new(
            best(&settings.discounts, 0.0),
            if multiplier == f64::MIN {
                1.0
            } else {
                multiplier
            },
        )
    }

    /// The prices of one item for a player with `rates`.
    pub fn unit(&self, item: &Item, rates: Rates) -> Unit {
        price::unit(
            item.buy,
            item.sell,
            rates,
            self.settings.never_sell_above_buy,
        )
    }

    /// The permission nodes players have unless told otherwise, then those they do not have.
    pub fn nodes(&self) -> (Vec<&str>, Vec<&str>) {
        let open = self.sections.iter().map(|s| &*s.node).collect();
        let settings = &self.settings;
        let groups = settings.discounts.iter().chain(&settings.multipliers);
        let items = self
            .items
            .iter()
            .filter_map(|i| i.extra.as_deref()?.permission.as_deref());
        (open, groups.map(|g| &*g.node).chain(items).collect())
    }
}

/// Whether a stack is the plain item but for its damage; then how much of it is left.
pub fn wear(stack: &ItemStack, item: &Item) -> Option<f64> {
    let max = item_type(item.key).ok()?.max_damage;
    if max == 0 {
        return None;
    }
    let damage: u32 = stack.component("minecraft:damage").ok()?.parse().ok()?;
    let rest = stack.try_clone().ok()?;
    rest.apply(&ItemMeta::new().remove("minecraft:damage"))
        .ok()?;
    let plain = ItemStack::new(item.key, 1).ok()?;
    plain
        .apply(&ItemMeta::new().remove("minecraft:damage"))
        .ok()?;
    rest.same(&plain)
        .ok()?
        .then(|| 1.0 - f64::from(damage.min(max)) / f64::from(max))
}

/// The handle of an empty slot.
pub const NOTHING: soulshale_plugin::abi::ItemStack = item_stack::EMPTY;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_small() {
        assert!(size_of::<Item>() <= 64, "{}", size_of::<Item>());
    }

    #[test]
    fn translation_keys_are_found() {
        for snbt in [
            r#"{translate:"block.minecraft.stone"}"#,
            r#"{"translate": "block.minecraft.stone"}"#,
        ] {
            assert_eq!(
                translation_key(snbt).as_deref(),
                Some("block.minecraft.stone")
            );
        }
        assert_eq!(translation_key("\"Stone\""), None);
    }
}
