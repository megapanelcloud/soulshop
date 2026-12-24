//! The screens. A screen is drawn when it is shown and forgotten: only what a player looks at
//! costs anything, and screens of the same size change in place instead of opening again.

mod amount;
mod bar;
mod draw;
mod item;
mod screen;
mod show;

use std::sync::Arc;

use soulshale_plugin::Container;

use crate::catalog::Catalog;
use crate::logic::market::Side;

pub use bar::Bar;
pub use draw::Artist;
pub use show::{close_all, close_outdated, open, open_sell_gui, search, show};

/// Slots of the amount screen.
pub const ITEM: u8 = 13;

pub const REMOVE: [u8; 3] = [19, 20, 21];

pub const MAX: u8 = 22;

pub const ADD: [u8; 3] = [23, 24, 25];

pub const CONFIRM: u8 = 31;

pub const TRADE_ROWS: u8 = 5;

pub const SEARCH_ROWS: u8 = 6;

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
    pub rows: u8,
    /// A hash of the title, to open the screen anew only when it changes.
    pub title: u64,
    pub view: View,
    pub catalog: Arc<Catalog>,
}

/// No menu has this container id.
pub const PENDING: u32 = u32::MAX;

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
