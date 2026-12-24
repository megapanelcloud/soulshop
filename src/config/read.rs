//! Reads `config.toml` over the shipped file.

use std::fmt::Display;
use std::str::FromStr;

use soulshale_plugin::abi::game_mode;
use toml::{Table, Value};

use super::{
    Button, Click, Clicks, DEFAULT, Group, Help, Knob, Lore, Money, Msg, Problems, Settings, Sound,
};
use crate::text::Template;

/// The version of the file's layout.
const VERSION: i64 = 1;

/// The `config.toml` of 0.1.x, to tell the values its owner never changed.
const OLD: &str = include_str!("../../defaults/config-0.1.toml");

/// The file with its defaults.
struct Reader<'p> {
    user: Table,
    default: Table,
    old: Table,
    problems: &'p mut Problems,
}

pub fn find<'t>(table: &'t Table, path: &[&str]) -> Option<&'t Value> {
    let (last, dirs) = path.split_last()?;
    let mut table = table;
    for dir in dirs {
        table = table.get(*dir)?.as_table()?;
    }
    table.get(*last)
}

impl Reader<'_> {
    /// The user's value when `read` takes it, else the default's. A value 0.1.x wrote and
    /// nobody changed gives way to the default.
    fn get<T>(
        &mut self,
        path: &[&str],
        want: &str,
        read: impl Fn(&Value) -> Option<T>,
    ) -> Option<T> {
        if let Some(value) = find(&self.user, path)
            && find(&self.old, path) != Some(value)
        {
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

    fn title(&mut self, path: &[&str]) -> Template {
        Template::text(&self.string(path))
    }

    fn click(&mut self, key: &str) -> Click {
        let want = "one of buy, sell, buy-one, buy-stack, sell-one, sell-stack, sell-all or none";
        self.parsed(&["clicks", key], want).unwrap_or_default()
    }

    fn sound(&mut self, key: &str) -> Option<Sound> {
        self.parsed::<Sound>(&["sounds", key], "\"<id> <volume> <pitch>\"")
            .filter(|s| !s.id.is_empty())
    }

    fn messages(&mut self, prefix: &str) -> Vec<Template> {
        Msg::ALL
            .iter()
            .map(|&(message, key)| {
                let text = self.string(&["messages", key]);
                if text.is_empty() {
                    Template::default()
                } else if message.is_part() {
                    Template::text(&text)
                } else {
                    Template::text(&format!("{prefix}{text}"))
                }
            })
            .collect()
    }

    fn settings(&mut self) -> Settings {
        let lore = Lore::ALL
            .iter()
            .map(|(_, key)| Template::lore(&self.strings(&["item-lore", key])))
            .collect();
        let prefix = self.string(&["messages", "prefix"]);
        let messages = self.messages(&prefix);
        let help = Help::ALL
            .iter()
            .map(|(_, key)| self.string(&["help", key]).into())
            .collect();
        let sounds = self.bool(&["sounds", "enabled"]);
        let [trade_sound, refuse_sound, click_sound, page_sound] =
            ["trade", "refuse", "click", "page"].map(|key| self.sound(key).filter(|_| sounds));
        let clicks = Clicks {
            left: self.click("left"),
            right: self.click("right"),
            shift_left: self.click("shift-left"),
            shift_right: self.click("shift-right"),
            drop: self.click("drop"),
        };
        let currency = "economy, economy:<name>, levels or item:<id>";
        Settings {
            money: self
                .parsed(&["currency"], currency)
                .unwrap_or(Money::Economy(String::new())),
            money_format: self.string(&["currency-format", "economy"]).into(),
            levels_format: self.string(&["currency-format", "levels"]).into(),
            item_format: self.string(&["currency-format", "item"]).into(),
            blocked_gamemodes: self.game_modes(),
            disabled_worlds: self
                .strings(&["disabled-worlds"])
                .iter()
                .map(|w| w.as_str().into())
                .collect(),
            never_sell_above_buy: self.bool(&["never-sell-above-buy"]),
            sell_damaged: self.bool(&["sell-damaged"]),
            close_after_trade: self.bool(&["close-after-trade"]),
            hide_forbidden: self.bool(&["hide-forbidden-sections"]),
            transaction_log: self.bool(&["transaction-log"]),
            clicks,
            discounts: self.groups("discounts", "soulshop.discount.", 100.0),
            multipliers: self.groups("sell-multipliers", "soulshop.multiplier.", 1000.0),
            menu_title: self.title(&["main-menu", "title"]),
            menu_rows: self.int(&["main-menu", "rows"], 1, 6).unwrap_or(6),
            sell_gui_title: self.title(&["sell-gui", "title"]),
            sell_gui_rows: self.int(&["sell-gui", "rows"], 1, 6).unwrap_or(6),
            buy_title: self.title(&["screens", "buy"]),
            sell_title: self.title(&["screens", "sell"]),
            search_title: self.title(&["screens", "search"]),
            trade_sound,
            refuse_sound,
            click_sound,
            page_sound,
            prefix: Template::text(&prefix),
            help,
            lore,
            messages,
        }
    }

    fn buttons(&mut self) -> Vec<Button> {
        Knob::ALL
            .iter()
            .map(|(_, key)| {
                let name = self.string(&["buttons", key, "name"]);
                Button {
                    slot: self.int(&["buttons", key, "slot"], 0, 8).unwrap_or(0),
                    material: self.string(&["buttons", key, "material"]),
                    name: if name.is_empty() {
                        Template::default()
                    } else {
                        Template::name(&name)
                    },
                    lore: Template::lore(&self.strings(&["buttons", key, "lore"])),
                }
            })
            .collect()
    }

    fn game_modes(&mut self) -> u32 {
        let mut bits = 0;
        for name in self.strings(&["blocked-gamemodes"]) {
            let mode = match name.to_ascii_lowercase().as_str() {
                "survival" => game_mode::SURVIVAL,
                "creative" => game_mode::CREATIVE,
                "adventure" => game_mode::ADVENTURE,
                "spectator" => game_mode::SPECTATOR,
                _ => {
                    self.problems.push(format!(
                        "config.toml: blocked-gamemodes: there is no game mode \"{name}\""
                    ));
                    continue;
                }
            };
            bits |= 1 << mode;
        }
        bits
    }

    fn groups(&mut self, key: &str, node: &str, max: f64) -> Vec<Group> {
        let Some(Value::Table(groups)) = self.user.get(key) else {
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
                self.problems.push(format!(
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
                    self.problems.push(format!(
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

/// Why this file must not take effect: with the defaults in place of what it means to say,
/// prices would be charged in another currency.
pub fn unusable(text: &str) -> Option<String> {
    let table = match text.parse::<Table>() {
        Ok(table) => table,
        Err(e) => {
            return Some(format!(
                "config.toml cannot be read: {}",
                e.to_string().trim_end()
            ));
        }
    };
    let currency = table.get("currency")?;
    let known = currency
        .as_str()
        .is_some_and(|c| c.parse::<Money>().is_ok());
    (!known).then(|| "config.toml: currency is no currency".to_owned())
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
        old: OLD.parse().unwrap_or_default(),
        problems,
    };
    let _: Option<i64> = r.int(&["config-version"], VERSION, VERSION);
    let settings = r.settings();
    let buttons = r.buttons();
    unknown_keys(&r.user, &r.default, "", r.problems);
    (settings, buttons)
}

/// How many values of the file are still the ones 0.1.x wrote, so the new default counts.
pub fn superseded(text: &str) -> usize {
    fn count(user: &Table, old: &Table, new: &Table) -> usize {
        user.iter()
            .map(|(key, value)| match (value, old.get(key), new.get(key)) {
                (Value::Table(user), Some(Value::Table(old)), Some(Value::Table(new))) => {
                    count(user, old, new)
                }
                (value, Some(old), Some(new)) => usize::from(value == old && value != new),
                _ => 0,
            })
            .sum()
    }
    let parse = |text: &str| text.parse::<Table>().unwrap_or_default();
    count(&parse(text), &parse(OLD), &parse(DEFAULT))
}

/// Whether `economyshopgui-placeholders` is on; read once, when the plugin loads.
pub fn economyshopgui_placeholders(text: &str) -> bool {
    text.parse::<Table>()
        .ok()
        .and_then(|t| t.get("economyshopgui-placeholders")?.as_bool())
        .unwrap_or(true)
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
