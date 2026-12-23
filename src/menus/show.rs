//! Opens, changes and closes the menus.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use soulshale_plugin::abi::inventories::{MenuSpec, SlotItem};
use soulshale_plugin::abi::{self, Bool};
use soulshale_plugin::{BlockPos, Container, Ctx, Menu, Player, Result, Text, Uuid, raw};

use super::draw::Artist;
use super::screen::rows;
use super::{From, PENDING, Session, View};
use crate::catalog::{Catalog, NOTHING};
use crate::config::Msg;
use crate::core::{Core, on_player};
use crate::inventory;
use crate::text::Vals;
use crate::trade;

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
        let old = core.with_session(player, |s| {
            s.title = title;
            s.view = view;
            std::mem::replace(&mut s.catalog, catalog)
        });
        // An old catalog's stacks go back without a lock held.
        drop(old);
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
