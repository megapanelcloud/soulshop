//! An item of a shop file: prices, amounts, limits and what a click does.

use yaml_rust2::Yaml;

use super::reader::Reader;
use super::{Act, MAX_AMOUNT, RawItem};
use crate::logic::market::{Dynamic, Rules};

impl Reader<'_> {
    pub fn rules(&mut self, map: &Yaml) -> Rules {
        let dynamic = match Self::field(map, &["dynamic-pricing"]) {
            None | Some(Yaml::Boolean(false)) => None,
            Some(value) => {
                let mut part = |keys: &[&str], default: f64, max: f64| {
                    let value = self.number(value, keys).unwrap_or(default);
                    value.clamp(0.0, max) / 100.0
                };
                Some(Dynamic {
                    step: part(&["step"], 0.05, 100.0),
                    up: part(&["rise"], 50.0, 10_000.0),
                    // Falling by all of it would give the item away.
                    down: part(&["fall"], 50.0, 99.0),
                    recovery: self.duration(value, &["recovery"]).unwrap_or(12 * 3600),
                })
            }
        };
        let rules = Rules {
            stock: self.count(map, &["stock-limit-global", "stock"]),
            buy_limit: self.count(map, &["stock-limit-player", "buy-limit"]),
            sell_stock: self.count(map, &["sell-limit-global"]),
            sell_limit: self.count(map, &["sell-limit-player", "sell-limit"]),
            restock: self.duration(map, &["restock"]).unwrap_or(0),
            dynamic,
        };
        if rules.restock > 0
            && rules
                == (Rules {
                    restock: rules.restock,
                    ..Rules::default()
                })
        {
            self.problem("restock does nothing without a limit");
        }
        rules
    }

    pub fn act(&mut self, map: &Yaml) -> Act {
        if let Some(section) = self.text(map, &["section"]) {
            return Act::Section(section);
        }
        match self
            .text(map, &["action"])
            .map(|a| a.to_ascii_uppercase())
            .as_deref()
        {
            None => Act::None,
            Some("CLOSE") => Act::Close,
            Some("BACK") => Act::Back,
            Some("PAGE_BACK") => Act::PageBack,
            Some("PAGE_NEXT") => Act::PageNext,
            Some(other) => {
                self.problem(format_args!("unknown action {other}"));
                Act::None
            }
        }
    }

    pub fn item(&mut self, map: &Yaml, path: String) -> Option<RawItem> {
        let look = self.look(map)?;
        let (buy, sell) = (self.price(map, "buy"), self.price(map, "sell"));
        let limit =
            |n: Option<u32>, default: u32| n.filter(|&n| n > 0).unwrap_or(default).min(MAX_AMOUNT);
        let item = RawItem {
            path,
            slot: 0,
            look,
            buy,
            sell,
            amount: limit(self.count(map, &["stack-size"]), 1),
            min_buy: limit(self.count(map, &["min-buy"]), 1),
            max_buy: limit(self.count(map, &["max-buy"]), MAX_AMOUNT),
            min_sell: limit(self.count(map, &["min-sell"]), 1),
            max_sell: limit(self.count(map, &["max-sell"]), MAX_AMOUNT),
            hidden: self.bool(map, &["hidden"], false),
            give: self.bool(map, &["giveItem", "give-item"], true),
            close: self.bool(map, &["close-menu"], false),
            permission: self.text(map, &["permission"]),
            buy_commands: self.lines(map, &["buy-commands"]),
            sell_commands: self.lines(map, &["sell-commands"]),
            rules: self.rules(map),
            act: self.act(map),
        };
        if item.min_buy > item.max_buy || item.min_sell > item.max_sell {
            self.problem("the smallest amount is above the largest");
            return None;
        }
        Some(item)
    }
}
