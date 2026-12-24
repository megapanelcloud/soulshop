//! `/shop`.

use std::sync::Arc;

use soulshale_plugin::{ArgType, Error, Result, Uuid};

use super::{Node, arg, help, literal, section, target};
use crate::catalog::Catalog;
use crate::config::Msg;
use crate::core::{Core, on_player};
use crate::menus::{self, View};
use crate::text::{Vals, Var};
use crate::trade;

fn no_section(catalog: &Catalog, player: Uuid) {
    trade::refuse(catalog, player, Msg::NoSection, &Vals::new(player));
}

pub fn shop() -> Node {
    literal("shop")
        .requires("soulshop.shop")
        .executes(|this, _, inv| {
            open(&this.core, inv.player()?.uuid(), View::Main)?;
            Ok(1)
        })
        .then(literal("search").requires("soulshop.shop.search").then(
            Node::argument("name", ArgType::GreedyString).executes(|this, _, inv| {
                let player = inv.player()?.uuid();
                let query: String = arg(inv, "name")?.trim().chars().take(40).collect();
                let catalog = this.core.catalog();
                let found = menus::search(&catalog, player, &query);
                if found.is_empty() {
                    let mut vals = Vals::new(player);
                    vals.set(Var::Query, query);
                    trade::refuse(&catalog, player, Msg::NoResults, &vals);
                    return Ok(0);
                }
                let view = View::Search {
                    query: query.as_str().into(),
                    found,
                    page: 0,
                };
                open(&this.core, player, view)?;
                Ok(1)
            }),
        ))
        .then(literal("help").executes(|this, _, inv| {
            // A category called "help" keeps its command.
            if this.core.catalog().section("help").is_some() {
                return open_section(&this.core, inv.player()?.uuid(), "help");
            }
            help::send(&this.core.catalog(), inv);
            Ok(1)
        }))
        .then(
            section()
                .executes(|this, _, inv| {
                    open_section(&this.core, inv.player()?.uuid(), arg(inv, "section")?)
                })
                .then(
                    Node::argument("player", ArgType::Player)
                        .requires("soulshop.shop.others")
                        .executes(|this, _, inv| {
                            let name = arg(inv, "section")?;
                            if this.core.catalog().section(name).is_none() {
                                return Err(Error::msg(format!("There is no section {name}.")));
                            }
                            open_section(&this.core, target(inv)?, name)
                        }),
                ),
        )
}

/// Opens a screen right after the command.
fn open(core: &Arc<Core>, player: Uuid, view: View) -> Result<()> {
    let core = Arc::clone(core);
    on_player(player, move |ctx| menus::open(&core, ctx, player, view))
}

fn open_section(core: &Arc<Core>, player: Uuid, name: &str) -> Result<i32> {
    let catalog = core.catalog();
    let Some((index, section)) = catalog.section(name) else {
        no_section(&catalog, player);
        return Ok(0);
    };
    if !trade::may_open(player, section) {
        trade::refuse(&catalog, player, Msg::NoPermission, &Vals::new(player));
        return Ok(0);
    }
    let view = View::Page {
        section: index,
        page: 0,
    };
    open(core, player, view)?;
    Ok(1)
}
