//! `/sellall` and `/sellgui`.

use std::sync::Arc;

use soulshale_plugin::{ArgType, Key, Uuid};

use super::{Node, arg, literal};
use crate::SoulShop;
use crate::config::Msg;
use crate::core::on_player;
use crate::menus;
use crate::text::Vals;
use crate::trade::{self, Pick};

pub fn sell_all() -> Node {
    let sell = |this: &SoulShop, player: Uuid, pick| {
        let core = Arc::clone(&this.core);
        on_player(player, move |ctx| {
            trade::sell(&core, ctx, player, &core.catalog(), pick, u32::MAX).map(drop)
        })?;
        Ok(1)
    };
    literal("sellall")
        .requires("soulshop.sellall")
        .executes(move |this, _, inv| sell(this, inv.player()?.uuid(), Pick::All))
        .then(
            literal("hand")
                .requires("soulshop.sellall.hand")
                .executes(move |this, ctx, inv| {
                    let player = inv.player()?.uuid();
                    let slot = ctx.player(player).selected_slot()?;
                    let slot = usize::try_from(slot).unwrap_or(0).min(8);
                    sell(this, player, Pick::Slot(slot))
                }),
        )
        .then(
            Node::argument("item", ArgType::Resource("minecraft:item"))
                .requires("soulshop.sellall.item")
                .executes(move |this, _, inv| {
                    let player = inv.player()?.uuid();
                    let key = Key::of(arg(inv, "item")?)?;
                    let catalog = this.core.catalog();
                    let Some(item) = catalog.items.iter().find(|i| i.key == key && i.sell > 0.0)
                    else {
                        trade::refuse(&catalog, player, Msg::NotWanted, &Vals::new(player));
                        return Ok(0);
                    };
                    sell(this, player, Pick::Kind(item.id))
                }),
        )
}

pub fn sell_gui() -> Node {
    literal("sellgui")
        .requires("soulshop.sellgui")
        .executes(|this, _, inv| {
            let (core, player) = (Arc::clone(&this.core), inv.player()?.uuid());
            on_player(player, move |ctx| menus::open_sell_gui(&core, ctx, player))?;
            Ok(1)
        })
}
