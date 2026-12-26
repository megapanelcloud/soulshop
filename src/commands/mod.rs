//! The commands. A command itself sees its world but cannot open menus in it, so what trades or
//! opens one runs right after it, where the player is. What changes files runs in the
//! background and answers when it is done.

mod edit;
mod give;
mod help;
mod reload;
mod sell;
mod shop;

use std::path::Path;
use std::sync::Arc;

use soulshale_plugin::{
    ArgType, Command, Concurrent, Error, Invocation, Load, PermissionDefault, Player, Result,
    Sender, SuggestRequest, Text, Uuid, scheduler,
};

use self::edit::edit;
pub use self::edit::{item_changes, item_parts, plain_block};
use self::give::give;
use self::help::help;
use self::reload::reload;
use self::sell::{sell_all, sell_gui};
use self::shop::shop;
use crate::SoulShop;
use crate::catalog::Catalog;
use crate::core::{Core, on_player};
use crate::logic::markup::quote;
use crate::menus;
use crate::text::Vals;
use crate::trade;

pub type Node = Command<SoulShop, Concurrent>;

/// Suggestions sent at most.
pub const MAX_SUGGESTIONS: usize = 60;

/// Every fixed permission and who has it unless a permission plugin says otherwise.
pub const NODES: &[(&str, PermissionDefault)] = &[
    ("soulshop.shop", PermissionDefault::True),
    ("soulshop.shop.search", PermissionDefault::True),
    ("soulshop.shop.others", PermissionDefault::Op),
    ("soulshop.sellall", PermissionDefault::True),
    ("soulshop.sellall.hand", PermissionDefault::True),
    ("soulshop.sellall.item", PermissionDefault::True),
    ("soulshop.sellgui", PermissionDefault::True),
    ("soulshop.admin.reload", PermissionDefault::Op),
    ("soulshop.admin.give", PermissionDefault::Op),
    ("soulshop.admin.edit", PermissionDefault::Op),
];

/// Whether a node is this plugin's to set a default for: none of another plugin, and none of
/// the fixed ones, whose default is set here.
pub fn is_own_node(node: &str) -> bool {
    node.starts_with("soulshop.") && NODES.iter().all(|(fixed, _)| *fixed != node)
}

pub fn register(load: &mut Load<SoulShop, Concurrent>) -> Result<()> {
    for (node, default) in NODES {
        load.permission(node, *default)?;
    }
    load.command(shop())?;
    load.command(sell_all())?;
    load.command(sell_gui())?;
    load.command(give("shopgive"))?;
    load.command(reload("sreload"))?;
    load.command(edit("editshop"))?;
    load.command(
        Node::literal("soulshop")
            .executes(|this, _, inv| {
                help::send(&this.core.catalog(), inv);
                Ok(1)
            })
            .then(help("help"))
            .then(reload("reload"))
            .then(give("give"))
            .then(edit("edit")),
    )
}

pub fn literal(name: &str) -> Node {
    Node::literal(name)
}

pub fn word(name: &str) -> Node {
    Node::argument(name, ArgType::Word)
}

/// A section's name with suggestions.
pub fn section() -> Node {
    word("section").suggests(|this, _, req| {
        let catalog = this.core.catalog();
        let who = match req_player(req) {
            Some(player) => player,
            None => return Ok(names(&catalog, req.remaining(), |_| true)),
        };
        Ok(names(&catalog, req.remaining(), |s| {
            trade::may_open(who, s)
        }))
    })
}

pub fn req_player(req: &SuggestRequest<'_>) -> Option<Uuid> {
    match req.sender() {
        Sender::Player(uuid) => Some(uuid),
        _ => None,
    }
}

pub fn names(
    catalog: &Catalog,
    typed: &str,
    may: impl Fn(&crate::catalog::Section) -> bool,
) -> Vec<String> {
    let typed = typed.to_ascii_lowercase();
    catalog
        .sections
        .iter()
        .filter(|s| s.name.to_ascii_lowercase().starts_with(&typed) && may(s))
        .map(|s| s.name.to_string())
        .take(MAX_SUGGESTIONS)
        .collect()
}

/// An item's place in its section, with suggestions.
pub fn path() -> Node {
    word("item").suggests(|this, _, req| {
        let catalog = this.core.catalog();
        let Some((_, section)) = catalog.section(req.string("section").unwrap_or_default()) else {
            return Ok(Vec::new());
        };
        Ok(catalog
            .section_items(section)
            .filter(|(_, i)| i.path.starts_with(req.remaining()))
            .map(|(_, i)| i.path.to_string())
            .take(MAX_SUGGESTIONS)
            .collect())
    })
}

pub fn arg<'i>(inv: &'i Invocation<'_>, name: &str) -> Result<&'i str> {
    inv.string(name)
        .ok_or_else(|| Error::msg(format!("{name} is missing")))
}

/// The player an admin command is about: the named one or the sender.
pub fn target(inv: &Invocation<'_>) -> Result<Uuid> {
    match inv.players("player").first() {
        Some(&player) => Ok(player),
        None => Ok(inv.player()?.uuid()),
    }
}

/// Answers a sender, also after the command is over.
#[derive(Clone, Copy)]
pub struct Reply(Option<Uuid>);

impl Reply {
    fn to(inv: &Invocation<'_>) -> Reply {
        Reply(match inv.sender() {
            Sender::Player(player) => Some(player),
            _ => None,
        })
    }

    fn say(self, catalog: &Catalog, good: bool, text: &str) {
        match self.0 {
            Some(player) => {
                let color = if good { "gray" } else { "#ff6b6b" };
                let mut json = String::from("[\"\",");
                let prefix = &catalog.words(player).prefix;
                if !prefix.is_empty() {
                    prefix.write(&mut json, &Vals::new(player));
                    json.push(',');
                }
                json.push_str(&format!(
                    "{{\"text\":{},\"color\":\"{color}\"}}]",
                    quote(text)
                ));
                let _ = Player::new(player).send(Text::json(json));
            }
            None if good => soulshale_plugin::info!("{text}"),
            None => soulshale_plugin::warn!("{text}"),
        }
    }
}

/// Changes files and reloads, in the background.
pub fn change(
    core: &Arc<Core>,
    reply: Reply,
    done: String,
    edit: impl FnOnce(&Path) -> Result<()> + Send + 'static,
) -> Result<()> {
    let core = Arc::clone(core);
    scheduler::run_async(move || match core.reload(|| edit(&core.dir)) {
        Ok(problems) => {
            for problem in &problems {
                soulshale_plugin::warn!("{problem}");
            }
            close_all(&core);
            let catalog = core.catalog();
            reply.say(&catalog, true, &done);
            if let Some(first) = problems.first() {
                let more = match problems.len() {
                    1 => String::new(),
                    n => format!(" (and {} more, see the server's log)", n - 1),
                };
                reply.say(&catalog, false, &format!("{first}{more}"));
            }
        }
        Err(e) => reply.say(&core.catalog(), false, &e.to_string()),
    })
    .map(drop)
}

/// Closes the shops that show the catalog from before a reload. Sell screens stay open: what
/// is in them is sold for the new prices.
pub fn close_all(core: &Arc<Core>) {
    for player in core.viewers() {
        let core = Arc::clone(core);
        let closed = on_player(player, move |ctx| menus::close_outdated(&core, ctx, player));
        if let Err(e) = closed {
            soulshale_plugin::warn!("an open shop cannot be closed: {e}");
        }
    }
}
