//! SoulShop: a GUI shop for Soulshale, laid out as EconomyShopGUI's files.

mod catalog;
mod commands;
mod config;
mod core;
mod currency;
mod edit;
mod files;
mod inventory;
mod market;
mod placeholders;
mod price;
mod shopfile;
mod text;
mod trade;
mod ui;

use std::sync::Arc;

use soulshale_plugin::abi::inventories::SlotContent;
use soulshale_plugin::{
    Concurrent, ConcurrentPlugin, Container, Ctx, Error, ItemStack, Load, Owner, Result, World,
    data_dir, event, scheduler,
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
        files::write_defaults(&dir)
            .map_err(|e| Error::msg(format!("the default shops cannot be written: {e}")))?;
        commands::register(load)?;
        let handlers = vec![
            load.on::<event::InventoryClick>()
                .handle(|this, ctx, e| ui::on_click(&this.core, ctx, e))?,
            load.on::<event::InventoryDrag>().handle(|this, _, e| {
                ui::on_drag(&this.core, e);
                Ok(())
            })?,
            // Nested: a menu this plugin replaces or closes ends its session as any other.
            load.on::<event::InventoryClose>()
                .nested()
                .handle(|this, ctx, e| ui::on_close(&this.core, ctx, e))?,
        ];
        let text = files::read_text(&dir.join("config.toml")).unwrap_or_default();
        let core = Arc::new(Core::new(dir, event));
        core.set_handlers(handlers);
        placeholders::register(&core, config::economyshopgui_placeholders(&text))?;
        Ok(SoulShop { core })
    }

    /// Reads the shops: item stacks exist only once the server has its data.
    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        // Nobody shops yet.
        self.core.update_gate();
        for problem in self.core.start()? {
            soulshale_plugin::warn!("{problem}");
        }
        // Slots can be read where a world ticks.
        let core = Arc::clone(&self.core);
        let world = World::find("minecraft:overworld")?;
        scheduler::run_on(Owner::World(world.0), 0, move |ctx| {
            let checked = check_numbers(ctx, &core.catalog());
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
        ui::close_all(&self.core, ctx);
        self.core.save();
        Ok(())
    }
}

/// Makes sure that slots number items as the item registry lists them, which selling relies on:
/// with other numbers the shop would buy the wrong items.
fn check_numbers(ctx: &Ctx<'_>, catalog: &catalog::Catalog) -> Result<()> {
    let container = Container::new(1)?;
    let holder = inventory::container_holder(container.handle());
    let last = catalog.items.len().saturating_sub(1);
    for item in catalog.items.iter().step_by((last / 8).max(1)) {
        container.set(0, &ItemStack::new(item.key, 1)?)?;
        let read = inventory::Contents::read(ctx, &holder, 1)?;
        let number = read.slots.first().map(|s: &SlotContent| s.item);
        if number != Some(item.id) {
            return Err(Error::msg(format!(
                "this server numbers {} as {number:?}, not {}: the shop stays closed",
                item.key.name()?,
                item.id
            )));
        }
    }
    Ok(())
}

soulshale_plugin::export_plugin!(concurrent SoulShop);
