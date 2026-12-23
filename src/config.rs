//! `config.toml`: every key falls back to the file the plugin ships, which is the one place
//! that knows the defaults.

use std::fmt::Display;
use std::str::FromStr;

use soulshale_plugin::abi::game_mode;
use toml::{Table, Value};

use crate::text::Template;

/// The `config.toml` written on the first start.
pub const DEFAULT: &str = include_str!("../config.toml");

/// A problem in a file: where and what.
pub type Problems = Vec<String>;

/// The file with its defaults.
struct Reader<'p> {
    user: Table,
    default: Table,
    problems: &'p mut Problems,
}

fn find<'t>(table: &'t Table, path: &[&str]) -> Option<&'t Value> {
    let (last, dirs) = path.split_last()?;
    let mut table = table;
    for dir in dirs {
        table = table.get(*dir)?.as_table()?;
    }
    table.get(*last)
}

impl Reader<'_> {
    /// The user's value when `read` takes it, else the default's.
    fn get<T>(
        &mut self,
        path: &[&str],
        want: &str,
        read: impl Fn(&Value) -> Option<T>,
    ) -> Option<T> {
        if let Some(value) = find(&self.user, path) {
            match read(value) {
                Some(value) => return Some(value),
                None => self.problems.push(format!(
                    "config.toml: {} must be {want}; the default is used",
                    path.join(".")
                )),
            }
        }
        find(&self.default, path).and_then(read)
    }

    fn bool(&mut self, path: &[&str]) -> bool {
        self.get(path, "true or false", Value::as_bool)
            .unwrap_or_default()
    }

    fn string(&mut self, path: &[&str]) -> String {
        self.get(path, "a text", |v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    fn strings(&mut self, path: &[&str]) -> Vec<String> {
        self.get(path, "a list of texts", strings)
            .unwrap_or_default()
    }

    fn int<T: TryFrom<i64>>(&mut self, path: &[&str], min: i64, max: i64) -> Option<T> {
        let want = format!("a whole number from {min} to {max}");
        self.get(path, &want, |v| {
            v.as_integer()
                .filter(|n| (min..=max).contains(n))
                .and_then(|n| T::try_from(n).ok())
        })
    }

    fn parsed<T: FromStr<Err: Display>>(&mut self, path: &[&str], want: &str) -> Option<T> {
        self.get(path, want, |v| v.as_str()?.parse().ok())
    }
}

fn strings(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(line) => Some(vec![line.clone()]),
        Value::Array(lines) => lines
            .iter()
            .map(|l| l.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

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
        Balance = "balance",
        Next = "next",
        Add = "add",
        Remove = "remove",
        Max = "max",
        ConfirmBuy = "confirm-buy",
        ConfirmSell = "confirm-sell",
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
    }
}

keyed! {
    /// The messages.
    Msg {
        Bought = "bought",
        Sold = "sold",
        SoldMany = "sold-many",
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
        Cancelled = "cancelled",
        Reloaded = "reloaded",
    }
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
    lore: Vec<Template>,
    messages: Vec<Template>,
}

impl Settings {
    pub fn lore(&self, group: Lore) -> Option<&Template> {
        self.lore.get(group as usize).filter(|t| !t.is_empty())
    }

    /// A message; `None` when it is switched off.
    pub fn message(&self, message: Msg) -> Option<&Template> {
        self.messages
            .get(message as usize)
            .filter(|t| !t.is_empty())
    }
}

/// Reads the file; a file that is no TOML gives the defaults and a problem.
pub fn read(text: &str, problems: &mut Problems) -> (Settings, Vec<Button>) {
    let user = text.parse::<Table>().unwrap_or_else(|e| {
        problems.push(format!(
            "config.toml cannot be read, the defaults are used: {}",
            e.to_string().trim_end()
        ));
        Table::new()
    });
    let mut r = Reader {
        user,
        default: DEFAULT.parse().unwrap_or_default(),
        problems,
    };
    let title = |r: &mut Reader<'_>, path: &[&str]| Template::text(&r.string(path));
    let text_or_none = |r: &mut Reader<'_>, path: &[&str]| {
        let text = r.string(path);
        if text.is_empty() {
            Template::default()
        } else {
            Template::text(&text)
        }
    };
    let lore = Lore::ALL
        .iter()
        .map(|(_, key)| Template::lore(&r.strings(&["item-lore", key])))
        .collect();
    let messages = Msg::ALL
        .iter()
        .map(|(_, key)| text_or_none(&mut r, &["messages", key]))
        .collect();
    let click = "one of buy, sell, buy-one, buy-stack, sell-one, sell-stack, sell-all or none";
    let clicks = Clicks {
        left: r.parsed(&["clicks", "left"], click).unwrap_or_default(),
        right: r.parsed(&["clicks", "right"], click).unwrap_or_default(),
        shift_left: r
            .parsed(&["clicks", "shift-left"], click)
            .unwrap_or_default(),
        shift_right: r
            .parsed(&["clicks", "shift-right"], click)
            .unwrap_or_default(),
        drop: r.parsed(&["clicks", "drop"], click).unwrap_or_default(),
    };
    let sound = |r: &mut Reader<'_>, key: &str| {
        r.parsed::<Sound>(&["sounds", key], "\"<id> <volume> <pitch>\"")
            .filter(|s| !s.id.is_empty())
    };
    let settings = Settings {
        money: r
            .parsed(
                &["currency"],
                "economy, economy:<name>, levels or item:<id>",
            )
            .unwrap_or(Money::Economy(String::new())),
        money_format: r.string(&["currency-format", "economy"]).into(),
        levels_format: r.string(&["currency-format", "levels"]).into(),
        item_format: r.string(&["currency-format", "item"]).into(),
        blocked_gamemodes: game_modes(&mut r),
        disabled_worlds: r
            .strings(&["disabled-worlds"])
            .iter()
            .map(|w| w.as_str().into())
            .collect(),
        never_sell_above_buy: r.bool(&["never-sell-above-buy"]),
        sell_damaged: r.bool(&["sell-damaged"]),
        close_after_trade: r.bool(&["close-after-trade"]),
        hide_forbidden: r.bool(&["hide-forbidden-sections"]),
        transaction_log: r.bool(&["transaction-log"]),
        clicks,
        discounts: groups(&mut r, "discounts", "soulshop.discount.", 100.0),
        multipliers: groups(&mut r, "sell-multipliers", "soulshop.multiplier.", 1000.0),
        menu_title: title(&mut r, &["main-menu", "title"]),
        menu_rows: r.int(&["main-menu", "rows"], 1, 6).unwrap_or(6),
        sell_gui_title: title(&mut r, &["sell-gui", "title"]),
        sell_gui_rows: r.int(&["sell-gui", "rows"], 1, 6).unwrap_or(6),
        buy_title: title(&mut r, &["screens", "buy"]),
        sell_title: title(&mut r, &["screens", "sell"]),
        search_title: title(&mut r, &["screens", "search"]),
        trade_sound: sound(&mut r, "trade"),
        refuse_sound: sound(&mut r, "refuse"),
        click_sound: sound(&mut r, "click"),
        lore,
        messages,
    };
    let buttons = Knob::ALL
        .iter()
        .map(|(_, key)| {
            let name = r.string(&["buttons", key, "name"]);
            Button {
                slot: r.int(&["buttons", key, "slot"], 0, 8).unwrap_or(0),
                material: r.string(&["buttons", key, "material"]),
                name: if name.is_empty() {
                    Template::default()
                } else {
                    Template::name(&name)
                },
                lore: Template::lore(&r.strings(&["buttons", key, "lore"])),
            }
        })
        .collect();
    unknown_keys(&r.user, &r.default, "", r.problems);
    (settings, buttons)
}

/// Whether `economyshopgui-placeholders` is on; read once, when the plugin loads.
pub fn economyshopgui_placeholders(text: &str) -> bool {
    text.parse::<Table>()
        .ok()
        .and_then(|t| t.get("economyshopgui-placeholders")?.as_bool())
        .unwrap_or(true)
}

fn game_modes(r: &mut Reader<'_>) -> u32 {
    let mut bits = 0;
    for name in r.strings(&["blocked-gamemodes"]) {
        let mode = match name.to_ascii_lowercase().as_str() {
            "survival" => game_mode::SURVIVAL,
            "creative" => game_mode::CREATIVE,
            "adventure" => game_mode::ADVENTURE,
            "spectator" => game_mode::SPECTATOR,
            _ => {
                r.problems.push(format!(
                    "config.toml: blocked-gamemodes: there is no game mode \"{name}\""
                ));
                continue;
            }
        };
        bits |= 1 << mode;
    }
    bits
}

fn groups(r: &mut Reader<'_>, key: &str, node: &str, max: f64) -> Vec<Group> {
    let Some(Value::Table(groups)) = r.user.get(key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, values) in groups {
        let mut group = Group {
            node: format!("{node}{}", name.to_ascii_lowercase()).into(),
            all: None,
            sections: Vec::new(),
        };
        let Some(values) = values.as_table() else {
            r.problems.push(format!(
                "config.toml: {key}.{name} must be a table such as [{key}.{name}] with all = 5"
            ));
            continue;
        };
        for (section, value) in values {
            #[expect(clippy::cast_precision_loss, reason = "checked below against `max`")]
            let number = value
                .as_float()
                .or_else(|| value.as_integer().map(|n| n as f64))
                .filter(|n| (0.0..=max).contains(n));
            let Some(number) = number else {
                r.problems.push(format!(
                    "config.toml: {key}.{name}.{section} must be a number from 0 to {max}"
                ));
                continue;
            };
            if section.eq_ignore_ascii_case("all") {
                group.all = Some(number);
            } else {
                group
                    .sections
                    .push((section.to_ascii_lowercase().into(), number));
            }
        }
        out.push(group);
    }
    out
}

/// Names keys nobody reads, which are mostly typing errors.
fn unknown_keys(user: &Table, default: &Table, path: &str, problems: &mut Problems) {
    for (key, value) in user {
        let full = format!("{path}{key}");
        match (value, default.get(key)) {
            _ if matches!(full.as_str(), "discounts" | "sell-multipliers") => {}
            (Value::Table(user), Some(Value::Table(default))) => {
                unknown_keys(user, default, &format!("{full}."), problems);
            }
            (_, Some(_)) => {}
            (_, None) if path.starts_with("buttons.") && full.ends_with("slot") => {}
            (_, None) if path.starts_with("buttons.") && matches!(&**key, "name" | "lore") => {}
            (_, None) => problems.push(format!("config.toml: {full} is no setting")),
        }
    }
}

/// Fills `%amount%` and `%currency%` of a currency format.
pub fn amount_text(format: &str, amount: &str, currency: &str) -> String {
    format
        .replace("%amount%", amount)
        .replace("%currency%", currency)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_is_complete() {
        let mut problems = Vec::new();
        let (s, buttons) = read(DEFAULT, &mut problems);
        assert_eq!(problems, Vec::<String>::new());
        let table: Table = DEFAULT.parse().unwrap();
        for (_, key) in Msg::ALL {
            assert!(find(&table, &["messages", key]).is_some(), "messages.{key}");
        }
        for (_, key) in Lore::ALL {
            assert!(
                find(&table, &["item-lore", key]).is_some(),
                "item-lore.{key}"
            );
        }
        for (_, key) in Knob::ALL {
            assert!(
                find(&table, &["buttons", key, "material"]).is_some(),
                "{key}"
            );
        }
        assert_eq!(buttons.len(), Knob::ALL.len());
        assert_eq!(s.money, Money::Economy(String::new()));
        assert_eq!(s.clicks.shift_right, Click::SellAll);
        assert_eq!(s.blocked_gamemodes, 0b1010);
        assert!(s.click_sound.is_none() && s.trade_sound.is_some());
        assert!(s.message(Msg::Bought).is_some());
        assert!(s.discounts.is_empty());
        assert!(economyshopgui_placeholders(DEFAULT));
    }

    #[test]
    fn wrong_values_fall_back_and_are_named() {
        let mut problems = Vec::new();
        let (s, _) = read(
            "currency = \"gold\"\nsell-damaged = 3\nnope = 1\n[main-menu]\nrows = 9\n",
            &mut problems,
        );
        assert_eq!(s.money, Money::Economy(String::new()));
        assert!(s.sell_damaged);
        assert_eq!(s.menu_rows, 4);
        assert_eq!(problems.len(), 4, "{problems:?}");
        problems.clear();
        let (s, _) = read("not toml", &mut problems);
        assert_eq!((problems.len(), s.menu_rows), (1, 4));
    }

    #[test]
    fn groups_have_values_per_section() {
        let mut problems = Vec::new();
        let (s, _) = read(
            "[discounts.VIP]\nall = 5\nBlocks = 10.5\n[discounts.bad]\nall = 101\n\
             [sell-multipliers.vip]\nFood = 2\n",
            &mut problems,
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
        let vip = s
            .discounts
            .iter()
            .find(|g| g.node.ends_with("vip"))
            .unwrap();
        assert_eq!(&*vip.node, "soulshop.discount.vip");
        assert_eq!(vip.value("blocks"), Some(10.5));
        assert_eq!(vip.value("Food"), Some(5.0));
        assert_eq!(s.multipliers[0].value("Food"), Some(2.0));
        assert_eq!(s.multipliers[0].value("Blocks"), None);
    }

    #[test]
    fn currencies_read_economyshopgui_names_too() {
        assert_eq!("VAULT".parse(), Ok(Money::Economy(String::new())));
        assert_eq!("economy:gems".parse(), Ok(Money::Economy("gems".into())));
        assert_eq!(
            "ITEM:minecraft:emerald".parse(),
            Ok(Money::Item("minecraft:emerald".into()))
        );
        assert!("item".parse::<Money>().is_err());
        assert!("EXP".parse::<Money>().is_err());
    }
}
