//! `config.toml`: every key falls back to the file the plugin ships, which is the one place
//! that knows the defaults.

mod read;

#[cfg(test)]
mod tests;

use std::str::FromStr;

use crate::text::Template;

pub use read::{economyshopgui_placeholders, read, superseded, unusable};

/// The `config.toml` written on the first start.
pub const DEFAULT: &str = include_str!("../../config.toml");

/// A problem in a file: where and what.
pub type Problems = Vec<String>;

/// The currency a shop trades in, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Money {
    /// A currency of the economy plugin; the empty name is its default.
    Economy(String),
    Levels,
    /// An item's id.
    Item(String),
}

impl FromStr for Money {
    type Err = String;

    fn from_str(s: &str) -> Result<Money, String> {
        let (kind, rest) = s.split_once(':').unwrap_or((s, ""));
        match kind.to_ascii_lowercase().as_str() {
            // The upper case names are EconomyShopGUI's.
            "economy" | "vault" | "" => Ok(Money::Economy(rest.to_owned())),
            "levels" | "level" if rest.is_empty() => Ok(Money::Levels),
            "item" if !rest.is_empty() => Ok(Money::Item(rest.to_ascii_lowercase())),
            _ => Err(format!(
                "unknown currency \"{s}\": use economy, economy:<name>, levels or item:<id>"
            )),
        }
    }
}

/// What a click on an item does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Click {
    #[default]
    None,
    Buy,
    Sell,
    BuyOne,
    BuyStack,
    SellOne,
    SellStack,
    SellAll,
}

impl FromStr for Click {
    type Err = String;

    fn from_str(s: &str) -> Result<Click, String> {
        Ok(match s.to_ascii_lowercase().replace('_', "-").as_str() {
            "none" => Click::None,
            "buy" => Click::Buy,
            "sell" => Click::Sell,
            "buy-one" => Click::BuyOne,
            "buy-stack" | "buy-stacks" => Click::BuyStack,
            "sell-one" => Click::SellOne,
            "sell-stack" => Click::SellStack,
            "sell-all" => Click::SellAll,
            _ => return Err(format!("unknown click action \"{s}\"")),
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Clicks {
    pub left: Click,
    pub right: Click,
    pub shift_left: Click,
    pub shift_right: Click,
    pub drop: Click,
}

/// A sound to play to one player.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub id: Box<str>,
    pub volume: f32,
    pub pitch: f32,
}

impl FromStr for Sound {
    type Err = String;

    fn from_str(s: &str) -> Result<Sound, String> {
        let mut words = s.split_whitespace();
        let id = words.next().unwrap_or_default().into();
        let mut number = |default: f32| match words.next() {
            Some(w) => w
                .parse::<f32>()
                .ok()
                .filter(|n| (0.0..=10.0).contains(n))
                .ok_or_else(|| format!("bad number {w}")),
            None => Ok(default),
        };
        Ok(Sound {
            id,
            volume: number(1.0)?,
            pitch: number(1.0)?,
        })
    }
}

/// A button before its item is looked up.
#[derive(Debug)]
pub struct Button {
    pub slot: u8,
    pub material: String,
    pub name: Template,
    pub lore: Template,
}

/// A group's percentages or multipliers.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The permission node of its members.
    pub node: Box<str>,
    /// For every section.
    pub all: Option<f64>,
    /// Per section, in lower case.
    pub sections: Vec<(Box<str>, f64)>,
}

impl Group {
    /// What the group gets in a section.
    pub fn value(&self, section: &str) -> Option<f64> {
        self.sections
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(section))
            .map(|&(_, value)| value)
            .or(self.all)
    }
}

macro_rules! keyed {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $key:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),* }

        impl $name {
            pub const ALL: &[($name, &str)] = &[$(($name::$variant, $key)),*];
        }
    };
}

keyed! {
    /// The buttons of the screens.
    Knob {
        Fill = "fill",
        Previous = "previous",
        Back = "back",
        Close = "close",
        Balance = "balance",
        Next = "next",
        Add = "add",
        Remove = "remove",
        Max = "max",
        ConfirmBuy = "confirm-buy",
        ConfirmSell = "confirm-sell",
        Info = "info",
        Locked = "locked",
        Empty = "empty",
    }
}

keyed! {
    /// The groups of lines below an item.
    Lore {
        Buy = "buy",
        Sell = "sell",
        Discount = "discount",
        Stock = "stock",
        BuyLeft = "buy-left",
        SellLeft = "sell-left",
        Restock = "restock",
        ClickBuy = "click-buy",
        ClickSell = "click-sell",
        NoMoney = "no-money",
        NoRoom = "no-room",
        NoneHeld = "none-held",
        OnlySome = "only-some",
        SoldOut = "sold-out",
    }
}

keyed! {
    /// The messages.
    Msg {
        Bought = "bought",
        Sold = "sold",
        SoldMany = "sold-many",
        SoldDetail = "sold-detail",
        SoldMore = "sold-more",
        NoMoney = "no-money",
        NoRoom = "no-room",
        NothingToSell = "nothing-to-sell",
        NoneOfItem = "none-of-item",
        NotForSale = "not-for-sale",
        NotWanted = "not-wanted",
        Minimum = "minimum",
        SoldOut = "sold-out",
        SoldOutUntil = "sold-out-until",
        Kept = "kept",
        NoPermission = "no-permission",
        NoSection = "no-section",
        NoResults = "no-results",
        WrongGamemode = "wrong-gamemode",
        WrongWorld = "wrong-world",
        NoEconomy = "no-economy",
        Refused = "refused",
        Failed = "failed",
        TooLittle = "too-little",
        TooMuch = "too-much",
        Cancelled = "cancelled",
        UnsafeName = "unsafe-name",
        Reloaded = "reloaded",
        HelpTitle = "help-title",
    }
}

impl Msg {
    /// Whether it is a part of a message, which has no prefix of its own.
    pub fn is_part(self) -> bool {
        matches!(self, Msg::SoldDetail | Msg::SoldMore)
    }
}

keyed! {
    /// The words of the help lines, as plain text.
    Help {
        Click = "click",
        Shop = "shop",
        Section = "section",
        Search = "search",
        SellGui = "sellgui",
        SellAll = "sellall",
        Hand = "hand",
        Item = "item",
        Give = "give",
        Edit = "edit",
        Reload = "reload",
    }
}

/// The settings that need no server to be read.
#[derive(Debug)]
pub struct Settings {
    pub money: Money,
    pub money_format: Box<str>,
    pub levels_format: Box<str>,
    pub item_format: Box<str>,
    /// Bits `1 << game mode`.
    pub blocked_gamemodes: u32,
    pub disabled_worlds: Vec<Box<str>>,
    pub never_sell_above_buy: bool,
    pub sell_damaged: bool,
    pub close_after_trade: bool,
    pub hide_forbidden: bool,
    pub transaction_log: bool,
    pub clicks: Clicks,
    pub discounts: Vec<Group>,
    pub multipliers: Vec<Group>,
    pub menu_title: Template,
    pub menu_rows: u8,
    pub sell_gui_title: Template,
    pub sell_gui_rows: u8,
    pub buy_title: Template,
    pub sell_title: Template,
    pub search_title: Template,
    pub trade_sound: Option<Sound>,
    pub refuse_sound: Option<Sound>,
    pub click_sound: Option<Sound>,
    pub page_sound: Option<Sound>,
    /// Stands before every message.
    pub prefix: Template,
    pub(super) help: Vec<Box<str>>,
    pub(super) lore: Vec<Template>,
    pub(super) messages: Vec<Template>,
}

impl Settings {
    pub fn lore(&self, group: Lore) -> Option<&Template> {
        self.lore.get(group as usize).filter(|t| !t.is_empty())
    }

    pub fn help(&self, line: Help) -> &str {
        self.help.get(line as usize).map_or("", |h| h)
    }

    /// A message; `None` when it is switched off.
    pub fn message(&self, message: Msg) -> Option<&Template> {
        self.messages
            .get(message as usize)
            .filter(|t| !t.is_empty())
    }
}
