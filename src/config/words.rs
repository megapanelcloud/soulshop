//! The texts of one language: the owner's own where `config.toml` was changed, else what
//! `lang/` says, else the shipped `config.toml`.

use super::read::Reader;
use super::{Help, Lore, Msg, Reason};
use crate::lang::Table;
use crate::text::Template;

/// Every text of the shop in one language.
#[derive(Debug, Default)]
pub struct Words {
    pub levels_format: Box<str>,
    pub item_format: Box<str>,
    pub menu_title: Template,
    pub sell_gui_title: Template,
    pub buy_title: Template,
    pub sell_title: Template,
    pub search_title: Template,
    /// Stands before every message.
    pub prefix: Template,
    /// Days, hours, minutes and seconds behind a number.
    pub units: [Box<str>; 4],
    help: Vec<Box<str>>,
    usage: Vec<Box<str>>,
    reasons: Vec<Box<str>>,
    lore: Vec<Template>,
    messages: Vec<Template>,
}

impl Words {
    pub fn lore(&self, group: Lore) -> Option<&Template> {
        self.lore.get(group as usize).filter(|t| !t.is_empty())
    }

    pub fn help(&self, line: Help) -> &str {
        self.help.get(line as usize).map_or("", |h| h)
    }

    /// How a help line shows its command, when the language writes it its own way.
    pub fn usage(&self, line: Help) -> Option<&str> {
        let usage = self.usage.get(line as usize)?;
        (!usage.is_empty()).then_some(usage)
    }

    pub fn reason(&self, why: Reason) -> &str {
        self.reasons.get(why as usize).map_or("", |r| r)
    }

    /// A message; `None` when it is switched off.
    pub fn message(&self, message: Msg) -> Option<&Template> {
        self.messages
            .get(message as usize)
            .filter(|t| !t.is_empty())
    }
}

/// A text only `lang/` has.
fn own(table: &Table, key: &str) -> Box<str> {
    table.get(key).map_or("", String::as_str).into()
}

impl Reader<'_> {
    /// A text in the language of `table`.
    pub(super) fn phrase(&mut self, table: &Table, path: &[&str]) -> String {
        if !self.changed(path)
            && let Some(text) = table.get(&path.join("."))
        {
            return text.clone();
        }
        self.string(path)
    }

    /// Lines in the language of `table`.
    pub(super) fn phrases(&mut self, table: &Table, path: &[&str]) -> Vec<String> {
        if !self.changed(path)
            && let Some(text) = table.get(&path.join("."))
        {
            return text.split('\n').map(str::to_owned).collect();
        }
        self.strings(path)
    }

    fn messages(&mut self, table: &Table, prefix: &str) -> Vec<Template> {
        Msg::ALL
            .iter()
            .map(|&(message, key)| {
                let text = self.phrase(table, &["messages", key]);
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

    pub(super) fn words(&mut self, table: &Table) -> Words {
        let prefix = self.phrase(table, &["messages", "prefix"]);
        let mut title = |path: &[&str]| Template::text(&self.phrase(table, path));
        Words {
            menu_title: title(&["main-menu", "title"]),
            sell_gui_title: title(&["sell-gui", "title"]),
            buy_title: title(&["screens", "buy"]),
            sell_title: title(&["screens", "sell"]),
            search_title: title(&["screens", "search"]),
            levels_format: self.phrase(table, &["currency-format", "levels"]).into(),
            item_format: self.phrase(table, &["currency-format", "item"]).into(),
            units: ["days", "hours", "minutes", "seconds"]
                .map(|unit| own(table, &format!("time.{unit}"))),
            help: Help::ALL
                .iter()
                .map(|(_, key)| self.phrase(table, &["help", key]).into())
                .collect(),
            usage: Help::ALL
                .iter()
                .map(|(_, key)| own(table, &format!("usage.{key}")))
                .collect(),
            reasons: Reason::ALL
                .iter()
                .map(|(_, key)| own(table, &format!("reason.{key}")))
                .collect(),
            lore: Lore::ALL
                .iter()
                .map(|(_, key)| Template::lore(&self.phrases(table, &["item-lore", key])))
                .collect(),
            messages: self.messages(table, &prefix),
            prefix: Template::text(&prefix),
        }
    }
}
