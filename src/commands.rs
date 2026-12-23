//! The commands. A command itself sees its world but cannot open menus in it, so what trades or
//! opens one runs right after it, where the player is. What changes files runs in the
//! background and answers when it is done.

use std::path::Path;
use std::sync::Arc;

use soulshale_plugin::{
    ArgType, Command, Concurrent, Ctx, Error, ErrorCode, Invocation, Key, Load, PermissionDefault,
    Player, Result, Sender, SuggestRequest, Text, Uuid, scheduler,
};

use crate::SoulShop;
use crate::catalog::Catalog;
use crate::config::Msg;
use crate::core::{Core, on_player};
use crate::edit::{self, Change};
use crate::files;
use crate::inventory;
use crate::shopfile::MAX_AMOUNT;
use crate::text::{Vals, Var, quote};
use crate::trade::{self, Pick};
use crate::ui::{self, View};

type Node = Command<SoulShop, Concurrent>;

/// Suggestions sent at most.
const MAX_SUGGESTIONS: usize = 60;

/// Every fixed permission and who has it unless a permission plugin says otherwise.
const NODES: &[(&str, PermissionDefault)] = &[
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

pub fn register(load: &mut Load<SoulShop, Concurrent>) -> Result<()> {
    for (node, default) in NODES {
        load.permission(node, *default)?;
    }
    load.command(shop())?;
    load.command(sell_all())?;
    load.command(
        Node::literal("sellgui")
            .requires("soulshop.sellgui")
            .executes(|this, _, inv| {
                let (core, player) = (Arc::clone(&this.core), inv.player()?.uuid());
                on_player(player, move |ctx| ui::open_sell_gui(&core, ctx, player))?;
                Ok(1)
            }),
    )?;
    load.command(give("shopgive"))?;
    load.command(reload("sreload"))?;
    load.command(edit("editshop"))?;
    load.command(
        Node::literal("soulshop")
            .then(reload("reload"))
            .then(give("give"))
            .then(edit("edit")),
    )
}

fn literal(name: &str) -> Node {
    Node::literal(name)
}

fn word(name: &str) -> Node {
    Node::argument(name, ArgType::Word)
}

/// A section's name with suggestions.
fn section() -> Node {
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

fn req_player(req: &SuggestRequest<'_>) -> Option<Uuid> {
    match req.sender() {
        Sender::Player(uuid) => Some(uuid),
        _ => None,
    }
}

fn names(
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
fn path() -> Node {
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

fn no_section(catalog: &Catalog, player: Uuid) {
    trade::refuse(catalog, player, Msg::NoSection, &Vals::new(player));
}

fn shop() -> Node {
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
                let found = ui::search(&catalog, player, &query);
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
    on_player(player, move |ctx| ui::open(&core, ctx, player, view))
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

fn sell_all() -> Node {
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

fn arg<'i>(inv: &'i Invocation<'_>, name: &str) -> Result<&'i str> {
    inv.string(name)
        .ok_or_else(|| Error::msg(format!("{name} is missing")))
}

/// The player an admin command is about: the named one or the sender.
fn target(inv: &Invocation<'_>) -> Result<Uuid> {
    match inv.players("player").first() {
        Some(&player) => Ok(player),
        None => Ok(inv.player()?.uuid()),
    }
}

/// Answers a sender, also after the command is over.
#[derive(Clone, Copy)]
struct Reply(Option<Uuid>);

impl Reply {
    fn to(inv: &Invocation<'_>) -> Reply {
        Reply(match inv.sender() {
            Sender::Player(player) => Some(player),
            _ => None,
        })
    }

    fn say(self, good: bool, text: &str) {
        match self.0 {
            Some(player) => {
                let color = if good { "green" } else { "red" };
                let json = format!("{{\"text\":{},\"color\":\"{color}\"}}", quote(text));
                let _ = Player::new(player).send(Text::json(json));
            }
            None if good => soulshale_plugin::info!("{text}"),
            None => soulshale_plugin::warn!("{text}"),
        }
    }
}

/// Changes files and reloads, in the background.
fn change(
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
            reply.say(true, &done);
            if let Some(first) = problems.first() {
                let more = match problems.len() {
                    1 => String::new(),
                    n => format!(" (and {} more, see the server's log)", n - 1),
                };
                reply.say(false, &format!("{first}{more}"));
            }
        }
        Err(e) => reply.say(false, &e.to_string()),
    })
    .map(drop)
}

/// Closes the shops that show the catalog from before a reload. Sell screens stay open: what
/// is in them is sold for the new prices.
fn close_all(core: &Arc<Core>) {
    for player in core.viewers() {
        let core = Arc::clone(core);
        let closed = on_player(player, move |ctx| ui::close_outdated(&core, ctx, player));
        if let Err(e) = closed {
            soulshale_plugin::warn!("an open shop cannot be closed: {e}");
        }
    }
}

fn reload(name: &str) -> Node {
    literal(name)
        .requires("soulshop.admin.reload")
        .executes(|this, _, inv| {
            change(
                &this.core,
                Reply::to(inv),
                "The shop was reloaded.".into(),
                |_| Ok(()),
            )?;
            Ok(1)
        })
}

fn give(name: &str) -> Node {
    fn run(this: &SoulShop, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
        let target = target(inv)?;
        let catalog = this.core.catalog();
        let (name, path) = (arg(inv, "section")?, arg(inv, "item")?);
        let Some((index, _)) = catalog
            .section(name)
            .and_then(|(_, section)| catalog.item_at(section, path))
        else {
            return Err(Error::msg(format!("There is no item {name}.{path}.")));
        };
        let amount = inv.int("amount").unwrap_or(1);
        let amount = u32::try_from(amount).unwrap_or(1).clamp(1, MAX_AMOUNT);
        on_player(target, move |ctx| {
            let Some(item) = catalog.item(index) else {
                return Ok(());
            };
            let mut left = amount;
            while left > 0 {
                let n = left.min(u32::from(item.max_stack));
                ctx.player(target).give(&item.stack(n)?)?;
                left -= n;
            }
            Ok(())
        })?;
        let who = Player::new(target).name()?;
        Reply::to(inv).say(true, &format!("Gave {amount}x {name}.{path} to {who}."));
        Ok(1)
    }
    let player = || Node::argument("player", ArgType::Player).executes(run);
    literal(name).requires("soulshop.admin.give").then(
        section().then(
            path().executes(run).then(
                Node::argument(
                    "amount",
                    ArgType::Integer {
                        min: Some(1),
                        max: Some(i32::try_from(MAX_AMOUNT).unwrap_or(i32::MAX)),
                    },
                )
                .executes(run)
                .then(player()),
            ),
        ),
    )
}

// ---- /editshop ----------------------------------------------------------------------------------

fn price(name: &str) -> Node {
    Node::argument(
        name,
        ArgType::Double {
            min: Some(-1.0),
            max: Some(crate::price::MAX_MONEY),
        },
    )
}

/// `buy` and `sell` of a command as YAML numbers.
fn prices(inv: &Invocation<'_>) -> (String, String) {
    let price = |name| inv.float(name).unwrap_or(-1.0).to_string();
    (price("buy"), price("sell"))
}

fn edit(name: &str) -> Node {
    literal(name)
        .requires("soulshop.admin.edit")
        .then(literal("additem").then(section().then(
            Node::argument("material", ArgType::Resource("minecraft:item")).then(
                price("buy").then(price("sell").executes(|this, _, inv| {
                    let material = arg(inv, "material")?.to_owned();
                    let (buy, sell) = prices(inv);
                    let block = format!("material: {material}\nbuy: {buy}\nsell: {sell}");
                    add_item(this, inv, block, &material)
                })),
            ),
        )))
        .then(
            literal("addhanditem").then(section().then(price("buy").then(price("sell").executes(
                |this, ctx, inv| {
                    let player = inv.player()?.uuid();
                    let block = hand_block(ctx, player, prices(inv))?;
                    add_item(this, inv, block, "the item in your hand")
                },
            )))),
        )
        .then(
            literal("setprice").then(section().then(path().then(price("buy").then(
                price("sell").executes(|this, _, inv| {
                    let (buy, sell) = prices(inv);
                    set_fields(this, inv, vec![("buy", buy), ("sell", sell)])
                }),
            )))),
        )
        .then(
            literal("setfield").then(
                section().then(
                    path().then(
                        word("field")
                            .suggests(|_, _, req| Ok(fields(req.remaining())))
                            .then(Node::argument("value", ArgType::GreedyString).executes(
                                |this, _, inv| {
                                    let field = arg(inv, "field")?;
                                    let Some(field) = FIELDS.iter().find(|f| **f == field) else {
                                        return Err(Error::msg(format!(
                                            "There is no field {field}."
                                        )));
                                    };
                                    let value = arg(inv, "value")?;
                                    // Numbers and switches stay as they are, everything else is a text.
                                    let plain = value.parse::<f64>().is_ok_and(f64::is_finite)
                                        || matches!(value, "true" | "false");
                                    let value = if plain {
                                        value.to_owned()
                                    } else {
                                        edit::quoted(value)
                                    };
                                    set_fields(this, inv, vec![(field, value)])
                                },
                            )),
                    ),
                ),
            ),
        )
        .then(
            literal("deleteitem").then(section().then(path().executes(|this, _, inv| {
                let (name, path) = existing(this, inv)?;
                let done = format!("Removed {name}.{path}.");
                change(&this.core, Reply::to(inv), done, move |dir| {
                    let parts: Vec<&str> = ["pages"].into_iter().chain(path.split('.')).collect();
                    rewrite(dir, "shops", &name, &[Change::Remove { path: &parts }])
                })?;
                Ok(1)
            }))),
        )
        .then(
            literal("addsection").then(
                word("name").then(
                    Node::argument("material", ArgType::Resource("minecraft:item"))
                        .executes(add_section)
                        .then(Node::argument("title", ArgType::GreedyString).executes(add_section)),
                ),
            ),
        )
        .then(
            literal("disablesection").then(section().executes(|this, _, inv| {
                let name = section_name(this, inv)?;
                let done = format!(
                    "Section {name} is switched off. Its files are kept; \
                     set enable: true in sections/{name}.yml to bring it back."
                );
                change(&this.core, Reply::to(inv), done, move |dir| {
                    let off = Change::Set {
                        path: &[],
                        key: "enable",
                        value: "false",
                    };
                    rewrite(dir, "sections", &name, &[off])
                })?;
                Ok(1)
            })),
        )
        .then(literal("import").then(section().then(
            Node::argument("file", ArgType::GreedyString).executes(|this, _, inv| {
                let name = section_name(this, inv)?;
                let file = arg(inv, "file")?.to_owned();
                let done = format!("Imported the prices of {file} into {name}.");
                change(&this.core, Reply::to(inv), done, move |dir| {
                    import(dir, &name, &file)
                })?;
                Ok(1)
            }),
        )))
}

/// The fields `/editshop setfield` changes.
const FIELDS: &[&str] = &[
    "buy",
    "sell",
    "name",
    "displayname",
    "material",
    "slot",
    "stack-size",
    "min-buy",
    "max-buy",
    "min-sell",
    "max-sell",
    "stock-limit-global",
    "stock-limit-player",
    "sell-limit-global",
    "sell-limit-player",
    "restock",
    "hidden",
    "close-menu",
    "permission",
    "dynamic-pricing",
];

fn fields(typed: &str) -> Vec<String> {
    FIELDS
        .iter()
        .filter(|f| f.starts_with(typed))
        .map(|f| (*f).to_owned())
        .collect()
}

/// The section of a command as its files are called.
fn section_name(this: &SoulShop, inv: &Invocation<'_>) -> Result<String> {
    let name = arg(inv, "section")?;
    match this.core.catalog().section(name) {
        Some((_, section)) => Ok(section.name.to_string()),
        None => Err(Error::msg(format!("There is no section {name}."))),
    }
}

/// The section and full path of the item of a command.
fn existing(this: &SoulShop, inv: &Invocation<'_>) -> Result<(String, String)> {
    let name = section_name(this, inv)?;
    let path = arg(inv, "item")?;
    let catalog = this.core.catalog();
    match catalog
        .section(&name)
        .and_then(|(_, s)| catalog.item_at(s, path))
    {
        Some((_, item)) => Ok((name, item.path.to_string())),
        None => Err(Error::msg(format!("There is no item {name}.{path}."))),
    }
}

/// Applies changes to a file of a section and writes it when all of them work.
fn rewrite(dir: &Path, kind: &str, name: &str, changes: &[Change<'_>]) -> Result<()> {
    let path = dir.join(kind).join(format!("{name}.yml"));
    let fail = |e: String| Error::msg(format!("{kind}/{name}.yml: {e}"));
    let mut text = files::read_text(&path).map_err(|e| fail(e.to_string()))?;
    for change in changes {
        text = edit::apply(&text, change).map_err(fail)?;
    }
    files::write(&path, &text).map_err(|e| fail(e.to_string()))
}

fn set_fields(
    this: &SoulShop,
    inv: &Invocation<'_>,
    set: Vec<(&'static str, String)>,
) -> Result<i32> {
    let (name, path) = existing(this, inv)?;
    let done = format!("Changed {name}.{path}.");
    change(&this.core, Reply::to(inv), done, move |dir| {
        let parts: Vec<&str> = ["pages"].into_iter().chain(path.split('.')).collect();
        let changes: Vec<Change<'_>> = set
            .iter()
            .map(|(key, value)| Change::Set {
                path: &parts,
                key,
                value,
            })
            .collect();
        rewrite(dir, "shops", &name, &changes)
    })?;
    Ok(1)
}

/// The item in the player's hand as fields of a shop item.
fn hand_block(ctx: &Ctx<'_>, player: Uuid, (buy, sell): (String, String)) -> Result<String> {
    let contents = inventory::Contents::of_player(ctx, player)?;
    let slot = usize::try_from(ctx.player(player).selected_slot()?).unwrap_or(0);
    let hand = ctx.entity(player).slot("weapon.mainhand")?;
    if hand.is_empty() {
        return Err(Error::msg("There is nothing in your hand."));
    }
    let what = if contents.stack(slot).is_some() {
        hand.set_count(1)?;
        format!("stack: {}", edit::quoted(&hand.to_snbt()?))
    } else {
        format!("material: {}", hand.kind()?.name()?)
    };
    Ok(format!("{what}\nbuy: {buy}\nsell: {sell}"))
}

/// Adds an item to the last page of a section, or to a new page when that one is full.
fn add_item(this: &SoulShop, inv: &Invocation<'_>, block: String, what: &str) -> Result<i32> {
    let name = section_name(this, inv)?;
    let done = format!("Added {what} to {name}.");
    change(&this.core, Reply::to(inv), done, move |dir| {
        add_items(dir, &name, &[block])
    })?;
    Ok(1)
}

fn add_items(dir: &Path, name: &str, blocks: &[String]) -> Result<()> {
    let path = dir.join("shops").join(format!("{name}.yml"));
    let fail = |e: String| Error::msg(format!("shops/{name}.yml: {e}"));
    let mut text = files::read_text(&path).map_err(|e| fail(e.to_string()))?;
    let mut pages = edit::keys(&text, &["pages"]).map_err(fail)?;
    for block in blocks {
        let last = pages.last().cloned().unwrap_or_default();
        let items = edit::keys(&text, &["pages", &last, "items"]).map_err(fail)?;
        let rows = edit::number(&text, &["pages", &last], "gui-rows").unwrap_or(6);
        let room = usize::try_from(rows.clamp(2, 6) - 1).unwrap_or(5) * 9;
        if items.len() < room {
            let key = edit::next_number(&items).to_string();
            let add = Change::Add {
                path: &["pages", &last, "items"],
                key: &key,
                block,
            };
            text = edit::apply(&text, &add).map_err(fail)?;
            continue;
        }
        let mut n = pages.len() + 1;
        while pages.contains(&format!("page{n}")) {
            n += 1;
        }
        let page = format!("page{n}");
        let lines: Vec<String> = block.lines().map(|l| format!("    {l}")).collect();
        let add = Change::Add {
            path: &["pages"],
            key: &page,
            block: &format!("gui-rows: 6\nitems:\n  1:\n{}", lines.join("\n")),
        };
        text = edit::apply(&text, &add).map_err(fail)?;
        pages.push(page);
    }
    files::write(&path, &text).map_err(|e| fail(e.to_string()))
}

fn add_section(this: &SoulShop, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let name = arg(inv, "name")?.to_owned();
    if !files::is_name(&name) {
        return Err(Error::msg(
            "A section's name has up to 48 letters, digits, _ and -.",
        ));
    }
    let title = inv.string("title").unwrap_or(&name);
    let material = arg(inv, "material")?;
    let section = format!(
        "enable: true\ntitle: {title}\nitem:\n  material: {material}\n  displayname: {title}\n",
        title = edit::quoted(title),
    );
    let done = format!("Added the section {name}. Fill it with /editshop additem {name} ...");
    change(&this.core, Reply::to(inv), done, move |dir| {
        for kind in ["sections", "shops"] {
            if dir.join(kind).join(format!("{name}.yml")).exists() {
                return Err(Error::msg(format!("{kind}/{name}.yml exists already.")));
            }
        }
        let write = |kind: &str, text: &str| {
            files::write(&dir.join(kind).join(format!("{name}.yml")), text)
                .map_err(|e| Error::msg(format!("{kind}/{name}.yml: {e}")))
        };
        write(
            "shops",
            "pages:\n  page1:\n    gui-rows: 6\n    items: {}\n",
        )?;
        write("sections", &section)
    })?;
    Ok(1)
}

/// Adds every item of an Essentials `worth.yml` in the plugin's folder, to be sold only.
fn import(dir: &Path, name: &str, file: &str) -> Result<()> {
    let plain = Path::new(file).file_name().and_then(|f| f.to_str()) == Some(file);
    if !plain || !(file.ends_with(".yml") || file.ends_with(".yaml")) {
        return Err(Error::msg(
            "Put the .yml file into the plugin's folder and give its name only.",
        ));
    }
    let text = files::read_text(&dir.join(file))
        .map_err(|e| Error::new(ErrorCode::NotFound, format!("{file}: {e}")))?;
    let known = soulshale_plugin::registry_entries("minecraft:item")?;
    let blocks: Vec<String> = edit::worth(&text, &known)
        .map_err(|e| Error::msg(format!("{file}: {e}")))?
        .into_iter()
        .map(|(item, price)| format!("material: {item}\nsell: {price}"))
        .collect();
    if blocks.is_empty() {
        return Err(Error::msg(format!("{file} has no prices of known items.")));
    }
    add_items(dir, name, &blocks)
}
