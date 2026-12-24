//! `/soulshop help` and `/shop help`: the commands the sender may use; a click types one into
//! the chat.

use soulshale_plugin::{
    ClickEvent, Component, HoverEvent, Invocation, Player, Sender, Text, TextColor,
};

use super::{Node, literal};
use crate::catalog::Catalog;
use crate::config::{Help, Msg, Words};
use crate::text::Vals;
use crate::trade;

/// The colour of a command.
const ACCENT: &str = "#5ec8ff";

/// What is shown, what a click types, the permission and the words for it.
const LINES: [(&str, &str, &str, Help); 10] = [
    ("/shop", "/shop", "soulshop.shop", Help::Shop),
    ("/shop <category>", "/shop ", "soulshop.shop", Help::Section),
    (
        "/shop search <name>",
        "/shop search ",
        "soulshop.shop.search",
        Help::Search,
    ),
    ("/sellgui", "/sellgui", "soulshop.sellgui", Help::SellGui),
    ("/sellall", "/sellall", "soulshop.sellall", Help::SellAll),
    (
        "/sellall hand",
        "/sellall hand",
        "soulshop.sellall.hand",
        Help::Hand,
    ),
    (
        "/sellall <item>",
        "/sellall ",
        "soulshop.sellall.item",
        Help::Item,
    ),
    (
        "/shopgive <category> <item>",
        "/shopgive ",
        "soulshop.admin.give",
        Help::Give,
    ),
    ("/editshop", "/editshop ", "soulshop.admin.edit", Help::Edit),
    (
        "/sreload",
        "/sreload",
        "soulshop.admin.reload",
        Help::Reload,
    ),
];

pub fn help(name: &str) -> Node {
    literal(name).executes(|this, _, inv| {
        send(&this.core.catalog(), inv);
        Ok(1)
    })
}

fn line(words: &Words, usage: &str, typed: &str, about: Help) -> Component {
    let usage = words.usage(about).unwrap_or(usage);
    let accent = TextColor::parse(ACCENT).unwrap_or(TextColor::AQUA);
    Component::text("  ")
        .append(Component::text(usage).color(accent))
        .append(Component::text("  "))
        .append(Component::text(words.help(about)).color(TextColor::GRAY))
        .click(ClickEvent::SuggestCommand(typed.to_owned()))
        .hover(HoverEvent::text(
            Component::text(words.help(Help::Click)).color(TextColor::GRAY),
        ))
}

pub fn send(catalog: &Catalog, inv: &Invocation<'_>) {
    let Sender::Player(uuid) = inv.sender() else {
        for (usage, _, _, about) in LINES {
            let english = catalog.settings.words.get(0);
            soulshale_plugin::info!("{usage}: {}", english.help(about));
        }
        return;
    };
    let player = Player::new(uuid);
    trade::say(catalog, uuid, Msg::HelpTitle, &Vals::new(uuid));
    for (usage, typed, node, about) in LINES {
        if player.has_permission(node).unwrap_or(false) {
            // The player may have left meanwhile.
            let _ = player.send(Text::from(line(catalog.words(uuid), usage, typed, about)));
        }
    }
}
