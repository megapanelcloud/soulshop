//! `price.set`, `item.add`, `item.delete` and `reload`: changes of the shop files, on a
//! background thread. A change is built into a shop first and written only if that shop opens
//! no way to earn money, so a refused one leaves the files as they were.

use std::sync::Arc;

use soulshale_plugin::{Error, data};

use super::{No, Request, count, offers, wrong};
use crate::catalog::Catalog;
use crate::commands::{self, item_changes, item_parts, plain_block};
use crate::config::Problems;
use crate::core::Core;
use crate::logic::edit::Change;
use crate::logic::loops;
use crate::logic::tools::{self, Id, price_text};
use crate::storage::shops;

/// The keys of an item that `item.add` can bring back.
const PLAIN_KEYS: &[&str] = &["material", "buy", "sell"];

/// The most problems a `reload` names, and the letters of each.
const PROBLEMS: usize = 20;
const PROBLEM_LENGTH: usize = 200;

/// A change that was made: the answer, and what it replaced for the server's log.
pub struct Changed {
    pub answer: soulshale_plugin::calls::Data,
    pub before: String,
}

type Made = Result<Changed, No>;

pub fn run(core: &Arc<Core>, request: &Request<'_>) -> Made {
    let changed = match request.tool.id {
        Id::PriceSet => price_set(core, request)?,
        Id::ItemAdd => item_add(core, request)?,
        Id::ItemDelete => item_delete(core, request)?,
        Id::Reload => reload(core)?,
        _ => return Err(No::Broken(Error::msg("this function changes nothing"))),
    };
    commands::close_all(core);
    Ok(changed)
}

/// A refusal in the words of the error, without its code.
fn refused(reason: &'static str) -> impl Fn(Error) -> No {
    move |error| {
        let text = error.message().map(str::to_owned);
        No::Refused(reason, text.unwrap_or_else(|| error.to_string()))
    }
}

/// An item of the running shop.
struct Found {
    section: String,
    path: String,
    id: u32,
    material: String,
    buy: f64,
    sell: f64,
}

fn find(catalog: &Catalog, request: &Request<'_>) -> Result<Found, No> {
    let (section, path) = (request.text("section")?, request.text("item")?);
    let missing = || No::Refused("not-found", "There is no such item.".to_owned());
    let (_, section) = catalog.section(&section).ok_or_else(missing)?;
    let (_, item) = catalog.item_at(section, &path).ok_or_else(missing)?;
    Ok(Found {
        section: section.name.to_string(),
        path: item.path.to_string(),
        id: item.id,
        material: item.key.name()?,
        buy: item.buy,
        sell: item.sell,
    })
}

/// The shop as it would be with `text` as the shop file of `section`.
fn prepare(core: &Core, section: &str, text: String) -> Result<(Catalog, Problems), No> {
    let mut problems = Vec::new();
    let mut sources = core.sources(&mut problems).map_err(refused("failed"))?;
    let file = sources.shops.iter_mut().find(|(name, ..)| name == section);
    let Some((_, _, shop)) = file else {
        let why = format!("sections/{section}.yml cannot be read.");
        return Err(No::Refused("failed", why));
    };
    *shop = Some(text);
    let catalog = core
        .build(&sources, &mut problems)
        .map_err(refused("failed"))?;
    Ok((catalog, problems))
}

/// The numbers of the items of `catalog` at this path, one for each slot.
fn slots(catalog: &Catalog, section: &str, path: &str) -> Vec<u32> {
    let Some((_, section)) = catalog.section(section) else {
        return Vec::new();
    };
    catalog
        .section_items(section)
        .filter(|(_, item)| &*item.path == path)
        .map(|(n, _)| n)
        .collect()
}

/// Refuses a shop in which one of these items takes part in a circle that earns money.
fn no_loop(catalog: &Catalog, numbers: &[u32]) -> Result<(), No> {
    let offers = offers::of(catalog)?;
    let earns = numbers.iter().any(|&n| {
        let above = catalog
            .item(n)
            .is_some_and(|item| loops::pays_more(item.buy, item.sell));
        above || loops::earns(&offers, n as usize)
    });
    if !earns {
        return Ok(());
    }
    let why = "With these prices players could earn money by buying and selling in a circle, \
               counting discounts, sell multipliers, dynamic pricing and the other offers of \
               the item. Raise the buy price or lower the sell price; items lists the offers of \
               a material.";
    Err(No::Refused("money-loop", why.to_owned()))
}

/// Writes the shop file and puts the built shop to use.
fn commit(
    core: &Core,
    section: &str,
    text: &str,
    (catalog, problems): (Catalog, Problems),
) -> Result<(), No> {
    shops::put(&core.dir, "shops", section, text).map_err(refused("failed"))?;
    core.swap(catalog);
    for problem in problems {
        soulshale_plugin::warn!("{problem}");
    }
    Ok(())
}

fn price_set(core: &Core, request: &Request<'_>) -> Made {
    let (buy, sell) = (request.price("buy")?, request.price("sell")?);
    if buy.is_none() && sell.is_none() {
        return Err(wrong("buy", "or sell is needed").into());
    }
    let files = core.files().map_err(refused("failed"))?;
    let old = find(&core.catalog(), request)?;
    let set: Vec<(&'static str, String)> = [("buy", buy), ("sell", sell)]
        .into_iter()
        .filter_map(|(key, price)| Some((key, price?.to_string())))
        .collect();
    let parts = item_parts(&old.path);
    let text = shops::changed(
        &core.dir,
        "shops",
        &old.section,
        &item_changes(&parts, &set),
    )
    .map_err(refused("invalid"))?;
    let new = prepare(core, &old.section, text.clone())?;
    let numbers = slots(&new.0, &old.section, &old.path);
    let item = numbers.first().and_then(|&n| new.0.item(n));
    let Some(item) = item.filter(|item| item.id == old.id) else {
        let why = "The shop file no longer has this item there; call reload and look again.";
        return Err(No::Refused("changed", why.to_owned()));
    };
    let (buy, sell) = (item.buy, item.sell);
    // Prices that only make earning harder are taken, so that a loop can be closed step by step.
    if !loops::narrows((old.buy, old.sell), (buy, sell)) {
        no_loop(&new.0, &numbers)?;
    }
    commit(core, &old.section, &text, new)?;
    drop(files);
    let (was_buy, was_sell) = (price_text(old.buy), price_text(old.sell));
    Ok(Changed {
        before: format!(" (before: buy={was_buy} sell={was_sell})"),
        answer: data!({
            "section": old.section,
            "item": old.path,
            "material": old.material,
            "buy": price_text(buy),
            "sell": price_text(sell),
            "before": data!({ "buy": was_buy, "sell": was_sell }),
        }),
    })
}

fn item_add(core: &Core, request: &Request<'_>) -> Made {
    let material = request.text("material")?;
    let (Some(buy), Some(sell)) = (request.price("buy")?, request.price("sell")?) else {
        return Err(wrong("buy", "and sell are both needed").into());
    };
    let files = core.files().map_err(refused("failed"))?;
    let running = core.catalog();
    let name = request.text("section")?;
    let Some((_, section)) = running.section(&name) else {
        let why = "There is no such section.".to_owned();
        return Err(No::Refused("not-found", why));
    };
    let section_name = section.name.to_string();
    let found = running.names.find(&material).filter(|(_, id)| *id != 0);
    let Some((material, id)) = found else {
        return Err(No::Refused(
            "not-found",
            "There is no such item.".to_owned(),
        ));
    };
    let old: Vec<&str> = running
        .section_items(section)
        .map(|(_, item)| &*item.path)
        .collect();
    let block = plain_block(&material, &buy.to_string(), &sell.to_string());
    let text = shops::with_items(&core.dir, &section_name, &[block]).map_err(refused("invalid"))?;
    let new = prepare(core, &section_name, text.clone())?;
    let added: Vec<u32> = match new.0.section(&section_name) {
        Some((_, section)) => new
            .0
            .section_items(section)
            .filter(|(_, item)| item.id == id && !old.contains(&&*item.path))
            .map(|(n, _)| n)
            .collect(),
        None => Vec::new(),
    };
    let Some(item) = added.last().and_then(|&n| new.0.item(n)) else {
        let why = "The section's last page has no place for it; an operator has to make room.";
        return Err(No::Refused("no-room", why.to_owned()));
    };
    let path = item.path.to_string();
    let (buy, sell) = (price_text(item.buy), price_text(item.sell));
    no_loop(&new.0, &added)?;
    commit(core, &section_name, &text, new)?;
    drop(files);
    Ok(Changed {
        before: format!(" (added as {path})"),
        answer: data!({
            "section": section_name,
            "item": path,
            "material": material,
            "buy": buy,
            "sell": sell,
        }),
    })
}

fn item_delete(core: &Core, request: &Request<'_>) -> Made {
    let files = core.files().map_err(refused("failed"))?;
    let old = find(&core.catalog(), request)?;
    let keys = shops::item_keys(&core.dir, &old.section, &old.path).map_err(refused("invalid"))?;
    if keys.iter().any(|key| !PLAIN_KEYS.contains(&key.as_str())) {
        let why = "This item has settings that would be lost (only material, buy and sell can \
                   be brought back); an operator can remove it with /editshop deleteitem.";
        return Err(No::Refused("has-settings", why.to_owned()));
    }
    let parts = item_parts(&old.path);
    let remove = [Change::Remove { path: &parts }];
    let text =
        shops::changed(&core.dir, "shops", &old.section, &remove).map_err(refused("invalid"))?;
    let new = prepare(core, &old.section, text.clone())?;
    commit(core, &old.section, &text, new)?;
    // A new item may get the same place: it starts with a clean sheet.
    core.forget(&format!("{}.{}", old.section, old.path));
    drop(files);
    let (buy, sell) = (price_text(old.buy), price_text(old.sell));
    Ok(Changed {
        before: format!(" (was: material={} buy={buy} sell={sell})", old.material),
        answer: data!({
            "section": old.section,
            "item": old.path,
            "material": old.material,
            "buy": buy,
            "sell": sell,
            "deleted": true,
        }),
    })
}

fn reload(core: &Core) -> Made {
    let problems = core.reload(|| Ok(())).map_err(refused("failed"))?;
    for problem in &problems {
        soulshale_plugin::warn!("{problem}");
    }
    let catalog = core.catalog();
    let named: Vec<String> = problems
        .iter()
        .take(PROBLEMS)
        .map(|p| tools::cut(p, PROBLEM_LENGTH))
        .collect();
    Ok(Changed {
        before: String::new(),
        answer: data!({
            "sections": count(catalog.sections.len()),
            "items": count(catalog.items.len()),
            "problems": count(problems.len()),
            "first_problems": named,
        }),
    })
}
