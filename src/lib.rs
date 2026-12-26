//! SoulShop: a GUI shop for Soulshale, laid out as EconomyShopGUI's files. This file only
//! starts the plugin and registers it.

mod catalog;
mod commands;
mod config;
mod core;
mod currency;
mod events;
mod inventory;
mod lang;
mod logic;
mod menus;
mod placeholders;
mod shopfile;
mod storage;
mod text;
mod tools;
mod trade;

use std::sync::Arc;

use soulshale_plugin::{
    Concurrent, ConcurrentPlugin, Ctx, Error, Load, Owner, Result, World, data_dir, event,
    scheduler,
};

use crate::core::Core;

struct SoulShop {
    core: Arc<Core>,
}

impl ConcurrentPlugin for SoulShop {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        load.config(config::DEFAULT)?;
        let event = load.event_kind("soulshop:transaction")?;
        let dir = data_dir()?;
        storage::write_defaults(&dir)
            .map_err(|e| Error::msg(format!("the default shops cannot be written: {e}")))?;
        commands::register(load)?;
        events::follow_languages(load)?;
        let handlers = vec![
            load.on::<event::InventoryClick>()
                .handle(|this, ctx, e| events::on_click(&this.core, ctx, e))?,
            load.on::<event::InventoryDrag>().handle(|this, _, e| {
                events::on_drag(&this.core, e);
                Ok(())
            })?,
            // Nested: a menu this plugin replaces or closes ends its session as any other.
            load.on::<event::InventoryClose>()
                .nested()
                .handle(|this, ctx, e| events::on_close(&this.core, ctx, e))?,
        ];
        let text = storage::read_text(&dir.join("config.toml")).unwrap_or_default();
        let core = Arc::new(Core::new(dir, event));
        core.set_handlers(handlers);
        placeholders::register(&core, config::economyshopgui_placeholders(&text))?;
        tools::register(load)?;
        Ok(SoulShop { core })
    }

    /// Reads the shops: item stacks exist only once the server has its data.
    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        // Nobody shops yet.
        self.core.update_gate();
        match self.core.start() {
            Ok(problems) => {
                for problem in problems {
                    soulshale_plugin::warn!("{problem}");
                }
            }
            // The plugin stays enabled, so that `/sreload` can open the shop once it is fixed.
            Err(e) => soulshale_plugin::error!("the shop stays empty until /sreload: {e}"),
        }
        // Slots can be read where a world ticks.
        let core = Arc::clone(&self.core);
        let world = World::find("minecraft:overworld")?;
        scheduler::run_on(Owner::World(world.0), 0, move |ctx| {
            let checked = catalog::check_numbers(ctx, &core.catalog());
            if let Err(e) = &checked {
                core.shut(e.to_string());
            }
            checked
        })?;
        let catalog = self.core.catalog();
        soulshale_plugin::info!(
            "{} sections with {} items",
            catalog.sections.len(),
            catalog.items.len()
        );
        if !soulshale_plugin::services::Economy::available() && catalog.needs_economy() {
            soulshale_plugin::warn!(
                "no economy plugin is installed: set currency in config.toml to \"levels\" or \
                 \"item:minecraft:emerald\" to trade without one"
            );
        }
        Ok(())
    }

    fn disable(&self, ctx: &Ctx<'_>) -> Result<()> {
        menus::close_all(&self.core, ctx);
        self.core.close();
        Ok(())
    }
}

soulshale_plugin::export_plugin!(concurrent SoulShop);
