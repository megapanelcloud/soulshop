//! One trade, for the listeners of `soulshop:transaction`, the commands of an item and the log.

use std::sync::Arc;

use soulshale_plugin::{Ctx, Player, Uuid, run_console};

use crate::catalog::{Catalog, Item, Section};
use crate::core::{Core, now};
use crate::logic::duration::date;
use crate::logic::market::Side;
use crate::logic::markup::{quote, uuid_text};

pub struct Deal<'a> {
    pub player: Uuid,
    pub side: Side,
    pub section: &'a Section,
    pub item: &'a Item,
    pub amount: u32,
    pub price: f64,
}

impl Deal<'_> {
    fn action(&self) -> &'static str {
        match self.side {
            Side::Buy => "buy",
            Side::Sell => "sell",
        }
    }

    /// Asks the other plugins; whether one of them forbids it.
    pub fn is_cancelled(&self, core: &Core, ctx: &Ctx<'_>) -> bool {
        let id = self.item.key.name().unwrap_or_default();
        let json = format!(
            "{{\"player\":\"{}\",\"action\":\"{}\",\"section\":\"{}\",\"path\":{},\
             \"item\":\"{id}\",\"amount\":{},\"price\":{}}}",
            uuid_text(self.player.to_u128()),
            self.action(),
            self.section.name,
            quote(&self.item.path),
            self.amount,
            self.price,
        );
        match ctx.fire(core.event, json.as_bytes()) {
            Ok(cancelled) => cancelled,
            Err(e) => {
                soulshale_plugin::error!("soulshop:transaction cannot be fired: {e}");
                false
            }
        }
    }

    /// Runs its commands and writes it down.
    pub fn finish(&self, core: &Arc<Core>, catalog: &Catalog) {
        let extra = self.item.extra.as_deref();
        let commands = extra.map_or(&[][..], |e| match self.side {
            Side::Buy => &e.buy_commands,
            Side::Sell => &e.sell_commands,
        });
        if commands.is_empty() && !catalog.settings.transaction_log {
            return;
        }
        let name = Player::new(self.player).name().unwrap_or_default();
        for line in commands {
            let line = line
                .trim_start_matches('/')
                .replace("%player%", &name)
                .replace("%player_name%", &name)
                .replace("%amount%", &self.amount.to_string());
            if let Err(e) = run_console(&line) {
                soulshale_plugin::error!(
                    "{}.{}: cannot run \"{line}\": {e}",
                    self.section.name,
                    self.item.path
                );
            }
        }
        if catalog.settings.transaction_log {
            core.log(&format!(
                "{} {name} {} {} {}x {} {}.{} {}",
                date(now()),
                uuid_text(self.player.to_u128()),
                self.action(),
                self.amount,
                self.item.key.name().unwrap_or_default(),
                self.section.name,
                self.item.path,
                self.price,
            ));
        }
    }
}
