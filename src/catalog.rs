//! The shop as it is drawn and traded: everything the files say, looked up and packed once per
//! reload. A plain item takes 56 bytes and its path; only items with extras have more.

use soulshale_plugin::abi::item_stack;
use soulshale_plugin::{ItemMeta, ItemStack, Key, Player, Result, item_type};

use crate::config::{self, Button, Knob, Money, Problems, Settings};
use crate::currency::{Currency, Kind};
use crate::files::Sources;
use crate::market::Rules;
use crate::price::{self, Rates, Unit};
use crate::shopfile::{self, Act, Look, Names, RawItem};
use crate::text::{self, Template, Values};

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
            None => text::pretty(&self.key.name().unwrap_or_default()),
        }
    }

    pub fn may_trade(&self, player: Player) -> bool {
        match self.extra.as_deref().and_then(|e| e.permission.as_deref()) {
            Some(node) => player.has_permission(node).unwrap_or(false),
            None => true,
        }
    }
}

/// The key of `{translate:"block.minecraft.stone"}`.
fn translation_key(snbt: &str) -> Option<String> {
    let (_, rest) = snbt.split_once("translate")?;
    let rest = rest.trim_start_matches(['"', '\'', ':', ' ']);
    let key: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    (!key.is_empty()).then_some(key)
}

/// An item that is only shown. Without placeholders its stack is finished.
#[derive(Debug)]
pub struct Icon {
    stack: ItemStack,
    /// Name and lore, when they have placeholders.
    texts: Option<Box<(Template, Template)>>,
}

/// A stack to show, borrowed from the catalog or made for this screen.
#[derive(Debug)]
pub enum Drawn<'a> {
    Fixed(&'a ItemStack),
    Made(ItemStack),
}

impl Drawn<'_> {
    pub fn handle(&self) -> soulshale_plugin::abi::ItemStack {
        match self {
            Drawn::Fixed(stack) => stack.handle(),
            Drawn::Made(stack) => stack.handle(),
        }
    }
}

impl Icon {
    fn new(stack: ItemStack, name: Template, lore: Template) -> Result<Icon> {
        let fixed = |t: &Template| t.is_empty() || t.fixed().is_some();
        if fixed(&name) && fixed(&lore) {
            set_texts(&stack, name.fixed(), lore.fixed())?;
            return Ok(Icon { stack, texts: None });
        }
        Ok(Icon {
            stack,
            texts: Some(Box::new((name, lore))),
        })
    }

    pub fn draw(&self, values: &dyn Values) -> Result<Drawn<'_>> {
        let Some((name, lore)) = self.texts.as_deref() else {
            return Ok(Drawn::Fixed(&self.stack));
        };
        let write = |t: &Template| {
            let mut out = String::new();
            t.write(&mut out, values);
            out
        };
        let (name, lore) = (write(name), write(lore));
        let stack = self.stack.try_clone()?;
        set_texts(&stack, some(&name), some(&lore))?;
        Ok(Drawn::Made(stack))
    }
}

fn some(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// Sets a name and lore lines given as JSON.
pub fn set_texts(stack: &ItemStack, name: Option<&str>, lore: Option<&str>) -> Result<()> {
    if let Some(name) = name {
        stack.set_component("minecraft:custom_name", name)?;
    }
    if let Some(lore) = lore {
        stack.set_component("minecraft:lore", &format!("[{lore}]"))?;
    }
    Ok(())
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
    buttons: Vec<Option<(u8, Icon)>>,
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
            buttons: Vec::new(),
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
    let default = b
        .currency(&settings.money, "config.toml: currency")
        .unwrap_or(Currency {
            kind: Kind::Economy("".into()),
            name: "".into(),
        });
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
    for item in &b.items {
        if let Some(Act::Section(to)) = item.extra.as_deref().map(|e| &e.act)
            && !sections.iter().any(|s| s.name.eq_ignore_ascii_case(to))
        {
            b.problems
                .push(format!("{}: there is no section {to}", item.path));
        }
    }
    Ok(Catalog {
        settings,
        buttons,
        sections: sections.into(),
        pages: b.pages.into(),
        items: b.items.into(),
        wanted: wanted.into(),
        ledger: b.ledger.into(),
        generation: 0,
    })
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
                    name: text::pretty(&name).into(),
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
        let currency = raw
            .money
            .and_then(|money| self.currency(&money, &at))
            .unwrap_or_else(|| default.clone());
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
            plain_title: text::strip(&raw.title).into(),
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
            extra.ledger = u32::try_from(self.ledger.len()).unwrap_or(u32::MAX);
            self.ledger
                .push(u32::try_from(self.items.len()).unwrap_or(u32::MAX));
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
