//! Makes the catalog from the files.

use soulshale_plugin::{Error, ItemMeta, ItemStack, Key, Result, item_type};

use super::{Catalog, Extra, Icon, Item, Page, Section};
use crate::config::{self, Button, Knob, Money, Problems};
use crate::currency::{Currency, Kind};
use crate::logic::arbitrage::{self, Offer};
use crate::logic::markup;
use crate::shopfile::{self, Act, Look, Names, RawItem};
use crate::storage::Sources;
use crate::text::Template;

/// Makes the catalog from the files. What is wrong is named in `problems` and left out.
pub fn build(sources: &Sources, problems: &mut Problems) -> Result<Catalog> {
    let names = Names::new(&soulshale_plugin::registry_entries("minecraft:item")?);
    let (settings, buttons) = config::read(&sources.config, problems);
    let mut b = Builder {
        names: &names,
        problems,
        items: Vec::new(),
        pages: Vec::new(),
        ledger: Vec::new(),
    };
    let Some(default) = b.currency(&settings.money, "config.toml: currency") else {
        return Err(Error::msg(
            "config.toml: currency is no item of this server",
        ));
    };
    let buttons = Knob::ALL
        .iter()
        .zip(buttons)
        .map(|((_, key), button)| b.button(key, button))
        .collect();
    let mut sections = Vec::new();
    for (name, section, shop) in &sources.shops {
        if let Some(raw) = shopfile::read(name, section, shop.as_deref(), &names, b.problems)
            && let Some(section) = b.section(raw, &default, sections.len())
        {
            sections.push(section);
        }
    }
    let mut wanted: Vec<(u32, u32)> = (0u32..)
        .zip(&b.items)
        .filter(|(_, i)| i.sell > 0.0)
        .map(|(n, i)| (i.id, n))
        .collect();
    let items = &b.items;
    // Of several offers for one item the best comes first.
    wanted.sort_by(|a, b| {
        let price = |n: u32| items.get(n as usize).map_or(0.0, |i| i.sell);
        a.0.cmp(&b.0)
            .then(price(b.1).total_cmp(&price(a.1)))
            .then(a.1.cmp(&b.1))
    });
    places(&mut sections, settings.menu_rows, b.problems);
    warn_of_loops(&sections, &b.items, b.problems);
    for item in &b.items {
        if let Some(Act::Section(to)) = item.extra.as_deref().map(|e| &e.act)
            && !sections.iter().any(|s| s.name.eq_ignore_ascii_case(to))
        {
            b.problems
                .push(format!("{}: there is no section {to}", item.path));
        }
    }
    let Builder {
        items,
        pages,
        ledger,
        ..
    } = b;
    Ok(Catalog {
        settings,
        money: default,
        buttons,
        names,
        sections: sections.into(),
        pages: pages.into(),
        items: items.into(),
        wanted: wanted.into(),
        ledger: ledger.into(),
        generation: 0,
    })
}

/// Names plain items that one offer sells for less than another one pays in the same currency:
/// `never-sell-above-buy` looks at each offer alone.
fn warn_of_loops(sections: &[Section], items: &[Item], problems: &mut Problems) {
    let offers = items
        .iter()
        .filter(|i| i.product().is_none())
        .filter_map(|i| {
            let currency = &sections.get(usize::from(i.section))?.currency;
            Some(Offer {
                item: i.id,
                currency,
                buy: i.buy,
                sell: i.sell,
                data: i,
            })
        });
    for (cheap, dear) in arbitrage::loops(offers) {
        let name = |i: &Item| {
            let section = sections.get(usize::from(i.section));
            format!("{}.{}", section.map_or("", |s| &s.name), i.path)
        };
        problems.push(format!(
            "{} sells for {} but {} pays {} for it: players can earn money in a loop",
            name(cheap),
            cheap.buy,
            name(dear),
            dear.sell
        ));
    }
}

/// Gives the sections of the main menu their slots; `HIDDEN` stays out of it.
fn places(sections: &mut [Section], rows: u8, problems: &mut Problems) {
    let size = rows * 9;
    let mut taken = 0u64;
    for s in sections.iter_mut() {
        if let Some(slot) = s.slot.filter(|&slot| slot != HIDDEN && slot != NEXT) {
            if slot >= size || taken & (1 << slot) != 0 {
                problems.push(format!(
                    "sections/{}.yml: slot {slot} is taken or outside of the main menu",
                    s.name
                ));
                s.slot = Some(NEXT);
            } else {
                taken |= 1 << slot;
            }
        }
    }
    for s in sections.iter_mut() {
        match s.slot {
            Some(HIDDEN) => s.slot = None,
            Some(NEXT) => {
                s.slot = (0..size).find(|slot| taken & (1 << slot) == 0);
                if let Some(slot) = s.slot {
                    taken |= 1 << slot;
                }
            }
            _ => {}
        }
    }
}

const HIDDEN: u8 = u8::MAX;
const NEXT: u8 = u8::MAX - 1;

struct Builder<'a> {
    names: &'a Names,
    problems: &'a mut Problems,
    items: Vec<Item>,
    pages: Vec<Page>,
    ledger: Vec<u32>,
}

impl Builder<'_> {
    fn currency(&mut self, money: &Money, at: &str) -> Option<Currency> {
        Some(match money {
            Money::Economy(name) => Currency {
                kind: Kind::Economy(name.as_str().into()),
                name: name.as_str().into(),
            },
            Money::Levels => Currency {
                kind: Kind::Levels,
                name: "".into(),
            },
            Money::Item(item) => {
                let found = self.names.find(item).filter(|(_, id)| *id != 0);
                let Some((name, id)) = found else {
                    self.problems.push(format!("{at}: there is no item {item}"));
                    return None;
                };
                let key = Key::of(&name).ok()?;
                let max = item_type(key).map_or(64, |t| t.max_stack_size);
                Currency {
                    kind: Kind::Item(key, id, max),
                    name: markup::pretty(&name).into(),
                }
            }
        })
    }

    fn button(&mut self, key: &str, button: Button) -> Option<(u8, Icon)> {
        let Some((name, id)) = self.names.find(&button.material) else {
            self.problems.push(format!(
                "config.toml: buttons.{key}: there is no item {}",
                button.material
            ));
            return None;
        };
        // "air" switches a button off.
        if id == 0 {
            return None;
        }
        let made = Key::of(&name)
            .and_then(|key| ItemStack::new(key, 1))
            .and_then(|stack| {
                if button.name.is_empty() && button.lore.is_empty() {
                    stack.apply(&ItemMeta::new().hide_tooltip())?;
                }
                Icon::new(stack, button.name, button.lore)
            });
        match made {
            Ok(icon) => Some((button.slot, icon)),
            Err(e) => {
                self.problems
                    .push(format!("config.toml: buttons.{key}: {e}"));
                None
            }
        }
    }

    /// The item's key and number, and its stack when it has components.
    fn product(&self, look: &Look) -> Result<(Key, u32, Option<ItemStack>)> {
        if let Some(snbt) = &look.stack {
            let stack = ItemStack::from_snbt(snbt)?;
            stack.set_count(1)?;
            let key = stack.kind()?;
            let id = self.names.find(&key.name()?).map_or(0, |(_, id)| id);
            return Ok((key, id, Some(stack)));
        }
        let key = Key::of(&look.material)?;
        if look.meta.is_empty() {
            return Ok((key, look.id, None));
        }
        let stack = ItemStack::new(key, 1)?;
        for (name, snbt) in &look.meta {
            stack.set_component(name, snbt).map_err(|e| {
                soulshale_plugin::Error::msg(format!("{name} {snbt} is not valid: {e}"))
            })?;
        }
        Ok((key, look.id, Some(stack)))
    }

    fn icon(&mut self, look: Look, at: &str) -> Option<Icon> {
        let made = self.product(&look).and_then(|(key, _, product)| {
            let stack = match product {
                Some(stack) => stack,
                None => ItemStack::new(key, 1)?,
            };
            Icon::new(stack, look.shown_name.unwrap_or_default(), look.lore)
        });
        match made {
            Ok(icon) => Some(icon),
            Err(e) => {
                self.problems.push(format!("{at}: {e}"));
                None
            }
        }
    }

    fn section(
        &mut self,
        raw: shopfile::RawSection,
        default: &Currency,
        index: usize,
    ) -> Option<Section> {
        let at = format!("sections/{}.yml", raw.name);
        let index = u16::try_from(index).ok()?;
        let first_page = u16::try_from(self.pages.len()).ok()?;
        let pages = u16::try_from(raw.pages.len()).ok()?;
        first_page.checked_add(pages)?;
        // Its prices are meant for that currency: in another one they would be wrong.
        let currency = match raw.money {
            Some(money) => self.currency(&money, &at)?,
            None => default.clone(),
        };
        let icon = self.icon(raw.icon, &at)?;
        let fill = raw.fill.and_then(|look| self.icon(look, &at));
        let first = u32::try_from(self.items.len()).ok()?;
        for page in raw.pages {
            let first = u32::try_from(self.items.len()).ok()?;
            for item in page.items {
                let at = format!("shops/{}.yml: {}", raw.name, item.path);
                match self.item(item, index) {
                    Ok(item) => self.items.push(item),
                    Err(e) => self.problems.push(format!("{at}: {e}")),
                }
            }
            self.pages.push(Page {
                title: page.title,
                rows: page.rows,
                first,
                len: u32::try_from(self.items.len()).ok()? - first,
            });
        }
        Some(Section {
            node: format!("soulshop.shop.{}", raw.name.to_ascii_lowercase()).into(),
            plain_title: markup::without_pages(&markup::strip(&raw.title)).into(),
            title: Template::text(&raw.title),
            icon,
            slot: Some(if raw.hidden {
                HIDDEN
            } else {
                raw.slot.unwrap_or(NEXT)
            }),
            currency,
            fill,
            first_page,
            pages,
            first,
            len: u32::try_from(self.items.len()).ok()? - first,
            name: raw.name.into(),
        })
    }

    /// The number of an item with rules in the ledger. An item on several slots has one, so
    /// that its stock and limits are not multiplied.
    fn ledger_number(&mut self, section: u16, path: &str) -> u32 {
        let same = self.ledger.last().is_some_and(|&last| {
            self.items
                .get(last as usize)
                .is_some_and(|i| i.section == section && &*i.path == path)
        });
        if !same {
            self.ledger
                .push(u32::try_from(self.items.len()).unwrap_or(u32::MAX));
        }
        u32::try_from(self.ledger.len() - 1).unwrap_or(u32::MAX)
    }

    fn item(&mut self, raw: RawItem, section: u16) -> Result<Item> {
        let (key, id, product) = self.product(&raw.look)?;
        let max_stack = product
            .as_ref()
            .and_then(|p| p.component("minecraft:max_stack_size").ok()?.parse().ok())
            .map_or_else(|| item_type(key).map(|t| t.max_stack_size), Ok)?;
        let mut lore = raw.look.lore;
        if lore.is_empty()
            && let Some(own) = product
                .as_ref()
                .and_then(|p| p.component("minecraft:lore").ok())
        {
            // The lines of a stack given as SNBT, without the brackets of their list.
            let own = own
                .trim()
                .strip_prefix('[')
                .and_then(|l| l.strip_suffix(']'));
            lore = Template::raw(own.unwrap_or_default());
        }
        let mut extra = Extra {
            product,
            shown_name: raw.look.shown_name,
            lore,
            plain_name: raw.look.plain_name,
            permission: raw.permission.map(Into::into),
            amount: raw.amount,
            min_buy: raw.min_buy,
            max_buy: raw.max_buy,
            min_sell: raw.min_sell,
            max_sell: raw.max_sell,
            give: raw.give,
            close: raw.close,
            buy_commands: raw.buy_commands.into_iter().map(Into::into).collect(),
            sell_commands: raw.sell_commands.into_iter().map(Into::into).collect(),
            rules: raw.rules,
            ledger: u32::MAX,
            act: raw.act,
        };
        if !extra.rules.is_empty() {
            extra.ledger = self.ledger_number(section, &raw.path);
        }
        let extra = (!extra.is_plain()).then(|| Box::new(extra));
        Ok(Item {
            key,
            id,
            buy: raw.buy,
            sell: raw.sell,
            section,
            slot: raw.slot,
            max_stack: u8::try_from(max_stack).unwrap_or(99).max(1),
            hidden: raw.hidden,
            path: raw.path.into(),
            extra,
        })
    }
}

impl Extra {
    /// Whether an item without extras is the same.
    fn is_plain(&self) -> bool {
        self.product.is_none()
            && self.shown_name.is_none()
            && self.lore.is_empty()
            && self.plain_name.is_none()
            && self.permission.is_none()
            && (self.amount, self.min_buy, self.min_sell) == (1, 1, 1)
            && self.max_buy == shopfile::MAX_AMOUNT
            && self.max_sell == shopfile::MAX_AMOUNT
            && self.give
            && !self.close
            && self.buy_commands.is_empty()
            && self.sell_commands.is_empty()
            && self.rules.is_empty()
            && self.act == Act::None
    }
}
