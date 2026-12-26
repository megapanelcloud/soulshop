//! `/editshop` for single items.

use std::path::Path;
use std::sync::Arc;

use soulshale_plugin::{ArgType, Ctx, Error, Invocation, Result, Uuid};

use super::super::{Node, Reply, arg, change, literal, path, section, word};
use super::section_name;
use crate::SoulShop;
use crate::inventory;
use crate::logic::edit::{self, Change};
use crate::logic::price::MAX_MONEY;
use crate::storage::shops;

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

fn price(name: &str) -> Node {
    Node::argument(
        name,
        ArgType::Double {
            min: Some(-1.0),
            max: Some(MAX_MONEY),
        },
    )
}

/// An item without anything but its material and prices, as it stands in a shop file.
pub fn plain_block(material: &str, buy: &str, sell: &str) -> String {
    format!("material: {material}\nbuy: {buy}\nsell: {sell}")
}

/// Changes fields of the item at `path` (`page1.items.7`).
pub fn item_changes<'a>(
    parts: &'a [&'a str],
    set: &'a [(&'static str, String)],
) -> Vec<Change<'a>> {
    set.iter()
        .map(|(key, value)| Change::Set {
            path: parts,
            key,
            value,
        })
        .collect()
}

/// The keys that lead to an item in a shop file.
pub fn item_parts(path: &str) -> Vec<&str> {
    ["pages"].into_iter().chain(path.split('.')).collect()
}

/// `buy` and `sell` of a command as YAML numbers.
fn prices(inv: &Invocation<'_>) -> (String, String) {
    let price = |name| inv.float(name).unwrap_or(-1.0).to_string();
    (price("buy"), price("sell"))
}

pub fn add_node() -> Node {
    literal("additem").then(section().then(
        Node::argument("material", ArgType::Resource("minecraft:item")).then(price("buy").then(
            price("sell").executes(|this, _, inv| {
                let material = arg(inv, "material")?.to_owned();
                let (buy, sell) = prices(inv);
                let block = plain_block(&material, &buy, &sell);
                add_item(this, inv, block, &material)
            }),
        )),
    ))
}

pub fn add_hand_node() -> Node {
    literal("addhanditem").then(section().then(price("buy").then(price("sell").executes(
        |this, ctx, inv| {
            let player = inv.player()?.uuid();
            let block = hand_block(ctx, player, prices(inv))?;
            add_item(this, inv, block, "the item in your hand")
        },
    ))))
}

pub fn set_price_node() -> Node {
    literal("setprice").then(section().then(path().then(price("buy").then(
        price("sell").executes(|this, _, inv| {
            let (buy, sell) = prices(inv);
            set_fields(this, inv, vec![("buy", buy), ("sell", sell)])
        }),
    ))))
}

pub fn set_field_node() -> Node {
    let value = Node::argument("value", ArgType::GreedyString).executes(|this, _, inv| {
        let field = arg(inv, "field")?;
        let Some(field) = FIELDS.iter().find(|f| **f == field) else {
            return Err(Error::msg(format!("There is no field {field}.")));
        };
        let value = arg(inv, "value")?;
        // Numbers and switches stay as they are, everything else is a text.
        let plain =
            value.parse::<f64>().is_ok_and(f64::is_finite) || matches!(value, "true" | "false");
        let value = if plain {
            value.to_owned()
        } else {
            edit::quoted(value)
        };
        set_fields(this, inv, vec![(field, value)])
    });
    let field = word("field")
        .suggests(|_, _, req| Ok(fields(req.remaining())))
        .then(value);
    literal("setfield").then(section().then(path().then(field)))
}

pub fn delete_node() -> Node {
    literal("deleteitem").then(section().then(path().executes(|this, _, inv| {
        let (name, path) = existing(this, inv)?;
        let done = format!("Removed {name}.{path}.");
        let core = Arc::clone(&this.core);
        change(&this.core, Reply::to(inv), done, move |dir: &Path| {
            let parts = item_parts(&path);
            shops::rewrite(dir, "shops", &name, &[Change::Remove { path: &parts }])?;
            // A new item may get the same place: it starts with a clean sheet.
            core.forget(&format!("{name}.{path}"));
            Ok(())
        })?;
        Ok(1)
    })))
}

fn fields(typed: &str) -> Vec<String> {
    FIELDS
        .iter()
        .filter(|f| f.starts_with(typed))
        .map(|f| (*f).to_owned())
        .collect()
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

fn set_fields(
    this: &SoulShop,
    inv: &Invocation<'_>,
    set: Vec<(&'static str, String)>,
) -> Result<i32> {
    let (name, path) = existing(this, inv)?;
    let done = format!("Changed {name}.{path}.");
    change(&this.core, Reply::to(inv), done, move |dir: &Path| {
        let parts = item_parts(&path);
        shops::rewrite(dir, "shops", &name, &item_changes(&parts, &set))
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
    change(&this.core, Reply::to(inv), done, move |dir: &Path| {
        shops::add_items(dir, &name, &[block])
    })?;
    Ok(1)
}
