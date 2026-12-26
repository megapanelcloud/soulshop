//! `sections` and `items`: what the shop offers.

use soulshale_plugin::calls::Data;
use soulshale_plugin::data;

use super::{Done, No, Request, count};
use crate::catalog::{Catalog, Item, Section};
use crate::core::{Core, now};
use crate::currency::Kind;
use crate::logic::market::Side;
use crate::logic::tools::{self, ITEMS, Id, SECTIONS, price_text};

/// The most letters of a name that somebody wrote.
const NAME_LENGTH: usize = 64;

/// The most bytes of the entries of one answer. As JSON they grow by about a quarter, and an
/// answer has to stay below 20 kB.
const MOST_BYTES: usize = 14 * 1024;

pub fn run(core: &Core, request: &Request<'_>) -> Done {
    let catalog = core.catalog();
    match request.tool.id {
        Id::Sections => sections(&catalog, request),
        _ => items(core, &catalog, request),
    }
}

/// A currency as `config.toml` and the section files name it.
fn currency(kind: &Kind) -> String {
    match kind {
        Kind::Economy(name) if name.is_empty() => "economy".to_owned(),
        Kind::Economy(name) => format!("economy:{name}"),
        Kind::Levels => "levels".to_owned(),
        Kind::Item(key, ..) => format!("item:{}", key.name().unwrap_or_default()),
    }
}

/// The entries from `range` that fit into one answer, and where the list goes on.
fn listed(
    what: &str,
    total: usize,
    range: std::ops::Range<usize>,
    mut entry: impl FnMut(usize) -> Option<Data>,
) -> Done {
    let mut shown = Vec::new();
    let mut bytes = 0;
    let mut next = range.start;
    for n in range {
        let Some(data) = entry(n) else { break };
        bytes += data.encode()?.len();
        if bytes > MOST_BYTES && !shown.is_empty() {
            break;
        }
        shown.push(data);
        next = n + 1;
    }
    let mut answer = data!({ "total": count(total) });
    if let Data::Fields(fields) = &mut answer {
        fields.insert(what.to_owned(), Data::List(shown));
        if next < total {
            fields.insert("next".to_owned(), Data::Int(count(next)));
        }
    }
    Ok(answer)
}

fn section_entry(section: &Section) -> Data {
    data!({
        "name": section.name.to_string(),
        "title": tools::cut(&section.faces.get(0).plain_title, NAME_LENGTH),
        "currency": currency(&section.currency.kind),
        "items": i64::from(section.len),
        "pages": i64::from(section.pages),
        "in_main_menu": section.slot.is_some(),
    })
}

fn sections(catalog: &Catalog, request: &Request<'_>) -> Done {
    let total = catalog.sections.len();
    let range = request.page(total, SECTIONS)?;
    listed("sections", total, range, |n| {
        catalog.sections.get(n).map(section_entry)
    })
}

/// The numbers of the items in the section and of the material that are asked for.
fn wanted(catalog: &Catalog, request: &Request<'_>) -> Result<Vec<u32>, No> {
    let section = match request.optional("section")? {
        Some(name) => Some(
            catalog
                .section(&name)
                .ok_or_else(|| No::Refused("not-found", "There is no such section.".to_owned()))?,
        ),
        None => None,
    };
    let material = match request.optional("material")? {
        Some(name) => Some(
            catalog
                .names
                .find(&name)
                .ok_or_else(|| No::Refused("not-found", "There is no such item.".to_owned()))?
                .1,
        ),
        None => None,
    };
    Ok((0u32..)
        .zip(&catalog.items)
        .filter(|(_, item)| section.is_none_or(|(n, _)| item.section == n))
        .filter(|(_, item)| material.is_none_or(|id| item.id == id))
        .map(|(n, _)| n)
        .collect())
}

/// Stock, limits and the prices of now, for an item that has them.
fn ledger(core: &Core, catalog: &Catalog, item: &Item, out: &mut Vec<(&'static str, Data)>) {
    let Some((number, rules)) = item.rules() else {
        return;
    };
    let time = now();
    for (name, side) in [("stock_left", Side::Buy), ("sell_stock_left", Side::Sell)] {
        let left = core
            .ledger(catalog, |m| m.stock(number, rules, side, time))
            .flatten();
        if let Some(left) = left {
            out.push((name, Data::Int(left.into())));
        }
    }
    for (name, limit) in [
        ("buy_limit_per_player", rules.buy_limit),
        ("sell_limit_per_player", rules.sell_limit),
    ] {
        if let Some(limit) = limit {
            out.push((name, Data::Int(limit.into())));
        }
    }
    if rules.dynamic.is_none() {
        return;
    }
    for (name, side, price) in [
        ("buy_now", Side::Buy, item.buy),
        ("sell_now", Side::Sell, item.sell),
    ] {
        let factor = core.ledger(catalog, |m| m.factor(number, rules, side, 1, time));
        if let Some(factor) = factor
            && price > 0.0
        {
            let now = (price * factor * 10_000.0).round() / 10_000.0;
            out.push((name, Data::Text(price_text(now))));
        }
    }
}

fn item_entry(core: &Core, catalog: &Catalog, item: &Item) -> Option<Data> {
    let section = catalog.section_of(item)?;
    let mut fields = vec![
        ("section", Data::Text(section.name.to_string())),
        ("item", Data::Text(item.path.to_string())),
        ("material", Data::Text(item.key.name().unwrap_or_default())),
        ("buy", Data::Text(price_text(item.buy))),
        ("sell", Data::Text(price_text(item.sell))),
    ];
    if item.hidden {
        fields.push(("hidden", Data::Bool(true)));
    }
    if let Some(extra) = item.extra.as_deref() {
        if let Some(name) = &extra.plain_name {
            fields.push(("name", Data::Text(tools::cut(name, NAME_LENGTH))));
        }
        if let Some(node) = &extra.permission {
            fields.push(("permission", Data::Text(tools::cut(node, NAME_LENGTH))));
        }
        for (name, set) in [
            ("custom_item", extra.product.is_some()),
            ("runs_commands", !extra.buy_commands.is_empty()),
            ("runs_commands", !extra.sell_commands.is_empty()),
        ] {
            if set {
                fields.push((name, Data::Bool(true)));
            }
        }
    }
    ledger(core, catalog, item, &mut fields);
    Some(Data::Fields(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    ))
}

fn items(core: &Core, catalog: &Catalog, request: &Request<'_>) -> Done {
    let found = wanted(catalog, request)?;
    let range = request.page(found.len(), ITEMS)?;
    listed("items", found.len(), range, |n| {
        let item = catalog.item(*found.get(n)?)?;
        item_entry(core, catalog, item)
    })
}
