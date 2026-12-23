//! The screens. A screen is drawn when it is shown and forgotten: only what a player looks at
//! costs anything, and screens of the same size change in place instead of opening again.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use soulshale_plugin::abi::events::{click, menu_flag};
use soulshale_plugin::abi::inventories::{MenuSpec, SlotItem};
use soulshale_plugin::abi::{self, Bool};
use soulshale_plugin::event::{ClickEvent, DragEvent, Event as _, MenuEvent};
use soulshale_plugin::{
    BlockPos, Container, Ctx, ItemStack, LockedSlots, Menu, Player, Result, Text, Uuid, raw,
};

use crate::catalog::{self, Catalog, Drawn, Icon, Item, NOTHING, Page, Section};
use crate::config::{Click, Knob, Lore, Msg};
use crate::core::{Core, now, on_player};
use crate::inventory;
use crate::market::Side;
use crate::price::Rates;
use crate::shopfile::{Act, time_left};
use crate::text::{Vals, Var};
use crate::trade::{self, Pick};

/// Slots of the amount screen.
const ITEM: u8 = 13;
const REMOVE: [u8; 3] = [19, 20, 21];
const MAX: u8 = 22;
const ADD: [u8; 3] = [23, 24, 25];
const BACK: u8 = 36;
const CONFIRM: u8 = 40;
const TRADE_ROWS: u8 = 5;
/// Items on a page of search results.
const RESULTS: usize = 45;
const SEARCH_ROWS: u8 = 6;

/// What a player looks at.
#[derive(Clone, Debug)]
pub enum View {
    Main,
    Page {
        section: u16,
        page: u16,
    },
    Search {
        query: Arc<str>,
        found: Arc<[u32]>,
        page: u16,
    },
    Trade {
        item: u32,
        side: Side,
        amount: u32,
        back: Arc<View>,
    },
    SellGui(Arc<Container>),
}

/// An open shop.
#[derive(Clone, Debug)]
pub struct Session {
    /// The menu's container id; [`PENDING`] while it opens.
    pub container: u32,
    rows: u8,
    /// A hash of the title, to open the screen anew only when it changes.
    title: u64,
    view: View,
    catalog: Arc<Catalog>,
}

/// No menu has this container id.
const PENDING: u32 = u32::MAX;

/// Where a screen is shown from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// A command or a task: menus open at once.
    Outside,
    /// A click: this menu can change, but another one opens only after the event.
    Click,
    /// What a click left for after the event; nothing when the player closed the menu.
    AfterClick,
}

/// A screen with its stacks.
struct Screen<'a> {
    rows: u8,
    title: Text,
    slots: [abi::ItemStack; 54],
    /// The stacks made for this screen live until it is written.
    made: Vec<Drawn<'a>>,
}

impl<'a> Screen<'a> {
    fn new(rows: u8, title: Text) -> Screen<'a> {
        Screen {
            rows: rows.clamp(1, 6),
            title,
            slots: [NOTHING; 54],
            made: Vec::new(),
        }
    }

    fn size(&self) -> u8 {
        self.rows * 9
    }

    fn put(&mut self, slot: u8, stack: Drawn<'a>) {
        if slot < self.size()
            && let Some(place) = self.slots.get_mut(usize::from(slot))
        {
            *place = stack.handle();
            self.made.push(stack);
        }
    }

    fn is_free(&self, slot: u8) -> bool {
        self.slots.get(usize::from(slot)) == Some(&NOTHING)
    }

    fn icon(&mut self, slot: u8, icon: Option<&'a Icon>, vals: &Vals<'_>) -> Result<()> {
        if let Some(icon) = icon {
            self.put(slot, icon.draw(vals)?);
        }
        Ok(())
    }

    /// Puts one icon into every free slot.
    fn fill(&mut self, slots: impl Iterator<Item = u8>, icon: Option<&'a Icon>) -> Result<()> {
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

    fn contents(&self) -> &[abi::ItemStack] {
        self.slots
            .get(..usize::from(self.size()))
            .unwrap_or_default()
    }
}

/// The rows of a view, known before it is drawn.
fn rows(catalog: &Catalog, view: &View) -> u8 {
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

/// Draws one screen for one player.
struct Artist<'a> {
    core: &'a Core,
    ctx: &'a Ctx<'a>,
    player: Uuid,
    catalog: &'a Catalog,
}

impl<'a> Artist<'a> {
    fn balance(&self, section: &Section) -> String {
        match section.currency.balance(self.ctx, self.player) {
            Ok(Some(balance)) => section.currency.text(balance, &self.catalog.settings),
            _ => "-".to_owned(),
        }
    }

    fn draw(&self, view: &'a View) -> Result<Option<Screen<'a>>> {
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

    fn main(&self) -> Result<Screen<'a>> {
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

    fn page(&self, section: &'a Section, page: &'a Page, number: u16) -> Result<Screen<'a>> {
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

    fn search(&self, query: &'a str, found: &[u32], number: u16) -> Result<Screen<'a>> {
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
    fn buttons(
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

    /// An item with its prices and limits below it.
    fn item(&self, item: &Item, section: &Section, rates: Rates, count: u32) -> Result<ItemStack> {
        let catalog = self.catalog;
        let settings = &catalog.settings;
        let extra = item.extra.as_deref();
        let stack = item.stack(count.clamp(1, u32::from(item.max_stack)))?;
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*section.plain_title);
        let mut lore = String::with_capacity(256);
        let mut groups: Vec<Lore> = Vec::with_capacity(8);

        let unit = catalog.unit(item, rates);
        let mut factors = (1.0, 1.0);
        let mut limits = (None, None, None, None);
        if let Some((number, rules)) = item.rules() {
            let who = self.player.to_u128();
            let at = now();
            let read = self.core.ledger(catalog, |m| {
                (
                    (
                        m.factor(number, rules, Side::Buy, 1, at),
                        m.factor(number, rules, Side::Sell, 1, at),
                    ),
                    (
                        m.stock(number, rules, Side::Buy, at),
                        rules
                            .buy_limit
                            .and_then(|_| m.left(number, who, rules, Side::Buy, at)),
                        rules
                            .sell_limit
                            .or(rules.sell_stock)
                            .and_then(|_| m.left(number, who, rules, Side::Sell, at)),
                        m.restocks_in(number, who, rules, at),
                    ),
                )
            });
            (factors, limits) = read.unwrap_or((factors, limits));
        }
        if item.buy > 0.0 {
            let price = section.currency.cost(unit.buy * factors.0);
            vals.set(Var::Buy, section.currency.text(price, settings));
            groups.push(Lore::Buy);
            if rates.buy < 1.0 {
                vals.set(Var::Discount, crate::price::number(rates.discount()));
                groups.push(Lore::Discount);
            }
        }
        if item.sell > 0.0 {
            // One item may be worth less than a cent, so this is not rounded down to nothing.
            let price = unit.sell * factors.1;
            vals.set(Var::Sell, section.currency.text(price, settings));
            groups.push(Lore::Sell);
        }
        let (stock, buy_left, sell_left, restock) = limits;
        for (var, value, group) in [
            (Var::Stock, stock, Lore::Stock),
            (Var::BuyLeft, buy_left, Lore::BuyLeft),
            (Var::SellLeft, sell_left, Lore::SellLeft),
        ] {
            if let Some(value) = value {
                vals.number(var, value);
                groups.push(group);
            }
        }
        if let Some(seconds) = restock {
            vals.set(Var::Restock, time_left(seconds));
            groups.push(Lore::Restock);
        }
        if item.buy > 0.0 && settings.clicks.left != Click::None {
            groups.push(Lore::ClickBuy);
        }
        if item.sell > 0.0 && settings.clicks.right != Click::None {
            groups.push(Lore::ClickSell);
        }

        let own = extra.map(|e| &e.lore).filter(|l| !l.is_empty());
        let shop = groups.iter().filter_map(|g| settings.lore(*g));
        for template in own.into_iter().chain(shop) {
            if !lore.is_empty() {
                lore.push(',');
            }
            template.write(&mut lore, &vals);
        }
        let name = extra.and_then(|e| e.shown_name.as_ref()).map(|name| {
            let mut out = String::new();
            name.write(&mut out, &vals);
            out
        });
        catalog::set_texts(
            &stack,
            name.as_deref(),
            (!lore.is_empty()).then_some(lore.as_str()),
        )?;
        Ok(stack)
    }

    fn trade(&self, item: &'a Item, side: Side, amount: u32) -> Result<Option<Screen<'a>>> {
        let catalog = self.catalog;
        let Some(section) = catalog.section_of(item) else {
            return Ok(None);
        };
        let settings = &catalog.settings;
        let rates = catalog.rates(Player::new(self.player), &section.name);
        let mut vals = Vals::new(self.player);
        vals.set(Var::Section, &*section.plain_title)
            .set(Var::Item, item.name());
        let (title, confirm) = match side {
            Side::Buy => (&settings.buy_title, Knob::ConfirmBuy),
            Side::Sell => (&settings.sell_title, Knob::ConfirmSell),
        };
        let mut screen = Screen::new(TRADE_ROWS, title.render(&vals));
        screen.put(ITEM, Drawn::Made(self.item(item, section, rates, amount)?));
        for (slots, knob) in [(REMOVE, Knob::Remove), (ADD, Knob::Add)] {
            let mut steps = steps(item.max_stack);
            if knob == Knob::Add {
                steps.reverse();
            }
            for (slot, step) in slots.into_iter().zip(steps) {
                let Some(icon) = catalog.button(knob) else {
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
        let factor = item
            .rules()
            .and_then(|(number, rules)| {
                self.core
                    .ledger(catalog, |m| m.factor(number, rules, side, amount, now()))
            })
            .unwrap_or(1.0);
        let total = match side {
            Side::Buy => section.currency.cost(unit.buy * factor * f64::from(amount)),
            Side::Sell => section
                .currency
                .yields(unit.sell * factor * f64::from(amount)),
        };
        vals.number(Var::Amount, amount)
            .set(Var::Total, section.currency.text(total, settings))
            .set(Var::Balance, self.balance(section));
        screen.icon(CONFIRM, catalog.button(confirm), &vals)?;
        screen.icon(MAX, catalog.button(Knob::Max), &vals)?;
        screen.icon(BACK, catalog.button(Knob::Back), &vals)?;
        screen.fill(0..screen.size(), catalog.button(Knob::Fill))?;
        Ok(Some(screen))
    }
}

/// The steps of the amount buttons, the largest first: a stack, a quarter of it, one.
fn steps(max_stack: u8) -> [u32; 3] {
    let max = u32::from(max_stack);
    if max < 4 {
        [10, 5, 1]
    } else {
        [max, max / 4, 1]
    }
}

/// The items on a page of results.
fn results(found: &[u32], page: u16) -> &[u32] {
    let first = usize::from(page) * RESULTS;
    let rest = found.get(first..).unwrap_or_default();
    rest.get(..RESULTS).unwrap_or(rest)
}

fn hash(text: &Text) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.as_str().hash(&mut hasher);
    hasher.finish()
}

/// Shows a view: in the open menu when it has the size, in a new one otherwise.
pub fn show(
    core: &Arc<Core>,
    ctx: &Ctx<'_>,
    player: Uuid,
    view: View,
    from: From,
    catalog: &Arc<Catalog>,
) -> Result<()> {
    let open = core.session(player).filter(|s| s.container != PENDING);
    if from == From::AfterClick && open.is_none() {
        return Ok(());
    }
    let same = open
        .as_ref()
        .filter(|s| s.rows == rows(catalog, &view) && !matches!(s.view, View::SellGui(_)));
    if same.is_none() && from == From::Click {
        let (core, catalog) = (Arc::clone(core), Arc::clone(catalog));
        return on_player(player, move |ctx| {
            show(&core, ctx, player, view, From::AfterClick, &catalog)
        });
    }
    let artist = Artist {
        core,
        ctx,
        player,
        catalog,
    };
    let Some(screen) = artist.draw(&view)? else {
        return Ok(());
    };
    let title = hash(&screen.title);
    if let Some(old) = same {
        raw::inventories::set_slots(ctx, &inventory::menu_holder(player), 0, screen.contents())?;
        if old.title != title {
            raw::inventories::set_menu_title(ctx, player, &screen.title)?;
        }
        let catalog = Arc::clone(catalog);
        core.with_session(player, |s| {
            s.title = title;
            s.view = view;
            s.catalog = catalog;
        });
        return Ok(());
    }
    let items: Vec<SlotItem> = (0..)
        .zip(screen.contents())
        .filter(|(_, stack)| **stack != NOTHING)
        .map(|(slot, &stack)| SlotItem { slot, stack })
        .collect();
    let kind = format!("minecraft:generic_9x{}", screen.rows);
    let spec = MenuSpec {
        size: abi::size_of::<MenuSpec>(),
        menu_type: abi::Str::new(&kind),
        title: screen.title.raw(),
        items: abi::Items::new(&items),
        container: 0,
        bound: Bool::from(false),
        block: BlockPos { x: 0, y: 0, z: 0 },
        offers: abi::Str::EMPTY,
    };
    let session = Session {
        container: PENDING,
        rows: screen.rows,
        title,
        view,
        catalog: Arc::clone(catalog),
    };
    open_menu(core, ctx, player, session, || {
        raw::inventories::open_menu(ctx, player, &spec)
    })
}

/// Opens a menu for a session. The session is there and the handlers are armed before the menu
/// is, so no click of it is missed.
fn open_menu(
    core: &Core,
    ctx: &Ctx<'_>,
    player: Uuid,
    session: Session,
    open: impl FnOnce() -> Result<u32>,
) -> Result<()> {
    // What is in an open sell screen is sold first: its session is about to go.
    if matches!(core.session(player), Some(s) if matches!(s.view, View::SellGui(_))) {
        ctx.player(player).menu().close()?;
    }
    core.set_session(player, session);
    core.update_gate();
    match open() {
        Ok(container) => {
            core.with_session(player, |s| s.container = container);
            Ok(())
        }
        Err(e) => {
            core.end_session(player, PENDING);
            core.update_gate();
            Err(e)
        }
    }
}

/// Opens the main menu, a section or search results from a command.
pub fn open(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid, view: View) -> Result<()> {
    let catalog = core.catalog();
    if let Some(message) = trade::blocked(&catalog, player)? {
        trade::refuse(&catalog, player, message, &Vals::new(player));
        return Ok(());
    }
    show(core, ctx, player, view, From::Outside, &catalog)
}

/// Opens the sell screen.
pub fn open_sell_gui(core: &Arc<Core>, ctx: &Ctx<'_>, player: Uuid) -> Result<()> {
    let catalog = core.catalog();
    let vals = Vals::new(player);
    if let Some(message) = trade::blocked(&catalog, player)? {
        trade::refuse(&catalog, player, message, &vals);
        return Ok(());
    }
    let rows = catalog.settings.sell_gui_rows;
    let title = catalog.settings.sell_gui_title.render(&vals);
    let container = Arc::new(Container::new(u32::from(rows) * 9)?);
    let menu = Menu::over(&format!("minecraft:generic_9x{rows}"), title, &container);
    let session = Session {
        container: PENDING,
        rows,
        title: 0,
        view: View::SellGui(container),
        catalog,
    };
    open_menu(core, ctx, player, session, || {
        ctx.player(player).open(&menu)
    })
}

/// Closes every shop as the plugin stops: nobody would guard its slots any more. What is in a
/// sell screen goes back; the economy plugin may have stopped already.
pub fn close_all(core: &Core, ctx: &Ctx<'_>) {
    for player in core.viewers() {
        let Some(session) = core.session(player) else {
            continue;
        };
        core.end_session(player, session.container);
        if let View::SellGui(container) = &session.view {
            trade::give_back(ctx, player, container, true);
        }
        if let Err(e) = ctx.player(player).menu().close() {
            soulshale_plugin::warn!("an open shop cannot be closed: {e}");
        }
    }
}

/// Closes a shop that shows an old catalog.
pub fn close_outdated(core: &Core, ctx: &Ctx<'_>, player: Uuid) -> Result<()> {
    let catalog = core.catalog();
    match core.session(player) {
        Some(s) if !matches!(s.view, View::SellGui(_)) && !Arc::ptr_eq(&s.catalog, &catalog) => {
            trade::say(&catalog, player, Msg::Reloaded, &Vals::new(player));
            ctx.player(player).menu().close()
        }
        _ => Ok(()),
    }
}

/// The items whose name has every word of `query`, that the player may see.
pub fn search(catalog: &Catalog, player: Uuid, query: &str) -> Arc<[u32]> {
    let words: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut out = Vec::new();
    for section in &catalog.sections {
        if section.slot.is_none() || !trade::may_open(player, section) {
            continue;
        }
        for (index, item) in catalog.section_items(section) {
            if !item.is_traded() || !item.is_shown(Player::new(player)) {
                continue;
            }
            let name = item.english_name().to_lowercase();
            if words.iter().all(|w| name.contains(w.as_str())) {
                out.push(index);
            }
        }
    }
    out.into()
}

/// Whether a menu event is about a chest menu of a plugin.
fn is_plugin_menu(flags: u32) -> bool {
    flags & menu_flag::PLUGIN != 0
}

pub fn on_drag(core: &Core, e: &mut DragEvent<'_>) {
    if !is_plugin_menu(e.flags()) {
        return;
    }
    if let Some(s) = core.session(e.player())
        && !matches!(s.view, View::SellGui(_))
    {
        LockedSlots::top(u32::from(s.rows) * 9).guard_drag(e);
    }
}

pub fn on_close(core: &Arc<Core>, ctx: &Ctx<'_>, e: &MenuEvent<'_>) -> Result<()> {
    if !is_plugin_menu(e.flags()) {
        return Ok(());
    }
    let player = e.player();
    let Some(session) = core.end_session(player, e.container()) else {
        return Ok(());
    };
    core.update_gate();
    match &session.view {
        View::SellGui(container) => {
            trade::sell_container(core, ctx, player, &core.catalog(), container)
        }
        _ => Ok(()),
    }
}

/// The five clicks a shop knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Left,
    Right,
    ShiftLeft,
    ShiftRight,
    Drop,
}

fn press(kind: u32, button: i32) -> Option<Press> {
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
struct Clicked<'a> {
    core: &'a Arc<Core>,
    ctx: &'a Ctx<'a>,
    player: Uuid,
    catalog: &'a Arc<Catalog>,
    press: Press,
}

impl Clicked<'_> {
    fn show(&self, view: View) -> Result<()> {
        show(
            self.core,
            self.ctx,
            self.player,
            view,
            From::Click,
            self.catalog,
        )
    }

    fn close(&self) -> Result<()> {
        self.ctx.player(self.player).menu().close()
    }

    /// The button of a page's last row in this slot.
    fn button(&self, slot: u8, rows: u8) -> Option<Knob> {
        let place = slot.checked_sub(rows * 9 - 9)?;
        [Knob::Previous, Knob::Back, Knob::Next]
            .into_iter()
            .find(|&knob| self.catalog.button_slot(knob) == Some(place))
    }

    fn open_section(&self, index: u16, section: &Section) -> Result<()> {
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

    fn main(&self, slot: u8) -> Result<()> {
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

    fn page(&self, slot: u8, index: u16, number: u16) -> Result<()> {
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

    fn search(&self, slot: u8, query: &Arc<str>, found: &Arc<[u32]>, number: u16) -> Result<()> {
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

    /// A click on an item for trading.
    fn item(&self, index: u32, item: &Item, view: View) -> Result<()> {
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

    fn open_trade(&self, index: u32, item: &Item, click: Click, back: View) -> Result<()> {
        let extra = item.extra.as_deref();
        let (side, price, refusal, min) = if click == Click::Buy {
            let min = extra.map_or(1, |e| e.min_buy);
            (Side::Buy, item.buy, Msg::NotForSale, min)
        } else {
            let min = extra.map_or(1, |e| e.min_sell);
            (Side::Sell, item.sell, Msg::NotWanted, min)
        };
        if price <= 0.0 {
            let vals = Vals::new(self.player);
            trade::refuse(self.catalog, self.player, refusal, &vals);
            return Ok(());
        }
        self.show(View::Trade {
            item: index,
            side,
            amount: extra.map_or(1, |e| e.amount).max(min),
            back: Arc::new(back),
        })
    }

    fn buy(&self, index: u32, amount: u32, view: View) -> Result<()> {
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

    fn sell(&self, index: u32, amount: u32, view: View) -> Result<()> {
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
    fn after(&self, index: u32, done: bool, view: View) -> Result<()> {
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
    fn refresh(&self, index: u32, done: bool, view: View) -> Result<()> {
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
                let title = page.title.as_ref().unwrap_or(&section.title);
                (title, Some(item.slot), balance)
            }
            View::Search { found, page, .. } => {
                let slot = results(found, *page).iter().position(|&i| i == index);
                let slot = slot.and_then(|s| u8::try_from(s).ok());
                (&catalog.settings.search_title, slot, None)
            }
            _ => return self.show(view),
        };
        if title.is_live() {
            return self.show(view);
        }
        let artist = Artist {
            core: self.core,
            ctx: self.ctx,
            player: self.player,
            catalog,
        };
        let put = |slot: u8, stack: &Drawn<'_>| {
            let holder = inventory::menu_holder(self.player);
            raw::inventories::set_slots(self.ctx, &holder, slot.into(), &[stack.handle()])
        };
        if let Some(slot) = slot.filter(|_| item.is_live()) {
            let rates = catalog.rates(player, &section.name);
            put(slot, &Drawn::Made(artist.item(item, section, rates, 1)?))?;
        }
        if let Some(slot) = balance.filter(|_| done)
            && let Some(icon) = catalog.button(Knob::Balance)
        {
            let mut vals = Vals::new(self.player);
            vals.set(Var::Balance, artist.balance(section));
            put(slot, &icon.draw(&vals)?)?;
        }
        Ok(())
    }

    fn trade(&self, slot: u8, index: u32, side: Side, amount: u32, back: &Arc<View>) -> Result<()> {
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
        let wanted = match slot {
            BACK => return self.show(View::clone(back)),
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
        self.show(view(wanted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_paged() {
        let found: Vec<u32> = (0..100).collect();
        assert_eq!(results(&found, 0).len(), 45);
        assert_eq!(results(&found, 2), (90..100).collect::<Vec<_>>());
        assert!(results(&found, 3).is_empty());
    }

    #[test]
    fn amount_steps_fit_the_stack() {
        assert_eq!(steps(64), [64, 16, 1]);
        assert_eq!(steps(16), [16, 4, 1]);
        assert_eq!(steps(1), [10, 5, 1]);
    }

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
