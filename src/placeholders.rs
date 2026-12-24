//! `%soulshop_...%` for other plugins, and EconomyShopGUI's `%esgui_...%`. Called from any
//! thread, as often as a scoreboard likes: no world is read and nothing is waited for.

use std::sync::{Arc, Weak};

use soulshale_plugin::services::{ServicePriority, register_placeholders};
use soulshale_plugin::{Player, Result, Uuid};

use crate::catalog::{Catalog, Item, Section};
use crate::core::{Core, now};
use crate::logic::duration::time_left;
use crate::logic::market::Side;
use crate::logic::price::{Rates, number};

pub fn register(core: &Arc<Core>, economyshopgui: bool) -> Result<()> {
    let names = ["soulshop", "esgui"];
    for name in names.iter().take(if economyshopgui { 2 } else { 1 }) {
        let core: Weak<Core> = Arc::downgrade(core);
        register_placeholders(name, ServicePriority::Normal, move |player, params| {
            resolve(&*core.upgrade()?, player, params)
        })?;
    }
    Ok(())
}

fn resolve(core: &Core, player: Option<Uuid>, params: &str) -> Option<String> {
    let catalog = core.catalog();
    let (what, of) = params.split_once('_').unwrap_or((params, ""));
    // EconomyShopGUI's name of the multiplier has a `_` of its own.
    let (what, of) = match of.strip_prefix("multiplier_") {
        Some(section) if what == "sell" => ("multiplier", section),
        _ => (what, of),
    };
    let rates = |section: &Section| {
        player.map_or(Rates::NONE, |p| {
            catalog.rates(Player::new(p), &section.name)
        })
    };
    match what {
        "sections" => return Some(catalog.sections.len().to_string()),
        "items" => {
            return Some(match catalog.section(of) {
                Some((_, section)) => section.len.to_string(),
                None => catalog.items.len().to_string(),
            });
        }
        "discount" => return Some(number(rates(catalog.section(of)?.1).discount())),
        "multiplier" => return Some(number(rates(catalog.section(of)?.1).sell)),
        _ => {}
    }
    let (_, item) = find(&catalog, of)?;
    let section = catalog.section_of(item)?;
    let unit = catalog.unit(item, rates(section));
    let currency = &section.currency;
    let who = player.map_or(0, |p| p.to_u128());
    let words = player.map_or_else(|| catalog.settings.words.get(0), |p| catalog.words(p));
    let price = |side: Side| {
        let price = match side {
            Side::Buy => unit.buy,
            Side::Sell => unit.sell,
        };
        let factor = item
            .rules()
            .and_then(|(i, r)| core.ledger(&catalog, |m| m.factor(i, r, side, 1, now())))
            .unwrap_or(1.0);
        price * factor
    };
    let left = |side: Side| {
        item.rules()
            .and_then(|(i, r)| core.ledger(&catalog, |m| m.left(i, who, r, side, now()))?)
            .map_or_else(|| "unlimited".to_owned(), |n| n.to_string())
    };
    Some(match what {
        "buyprice" if item.buy > 0.0 => {
            currency.text(currency.cost(price(Side::Buy)), &catalog.settings, words)
        }
        "sellprice" if item.sell > 0.0 => {
            currency.text(price(Side::Sell), &catalog.settings, words)
        }
        "buyprice-raw" if item.buy > 0.0 => currency.cost(price(Side::Buy)).to_string(),
        "sellprice-raw" if item.sell > 0.0 => price(Side::Sell).to_string(),
        "buyprice" | "sellprice" | "buyprice-raw" | "sellprice-raw" => "-".to_owned(),
        "stock" => item
            .rules()
            .and_then(|(i, r)| core.ledger(&catalog, |m| m.stock(i, r, Side::Buy, now()))?)
            .map_or_else(|| "unlimited".to_owned(), |n| n.to_string()),
        "buy-left" => left(Side::Buy),
        "sell-left" => left(Side::Sell),
        "restock" => item
            .rules()
            .and_then(|(i, r)| core.ledger(&catalog, |m| m.restocks_in(i, who, r, now()))?)
            .map_or_else(|| "-".to_owned(), time_left),
        _ => return None,
    })
}

/// `Blocks.page1.items.7`, `Blocks.7`, or an item's id for its first offer.
fn find<'c>(catalog: &'c Catalog, name: &str) -> Option<(u32, &'c Item)> {
    if let Some((section, path)) = name.split_once('.') {
        return catalog.item_at(catalog.section(section)?.1, path);
    }
    let (_, id) = catalog.names.find(name)?;
    (0..)
        .zip(&*catalog.items)
        .find(|(_, i)| i.id == id && i.is_traded() && i.product().is_none())
}
