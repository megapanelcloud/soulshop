//! Buying and selling. Everything is taken before anything is given, in one callback, and a
//! step that fails puts back what the steps before it took.

mod buy;
mod deal;
mod lines;
mod sell;
mod sellgui;
mod settle;
mod take;

use soulshale_plugin::abi::players::sound_source;
use soulshale_plugin::{Ctx, Player, Result, Uuid, World};

use crate::catalog::{Catalog, Section};
use crate::config::{Msg, Sound};
use crate::text::Vals;

pub use buy::{buy, most_to_buy};
pub use lines::counts;
pub use sell::{most_to_sell, sell};
pub use sellgui::{give_back, sell_container};

/// What of an inventory is for sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    All,
    /// One offer of the shop.
    Item(u32),
    /// Any item with this number.
    Kind(u32),
    Slot(usize),
}

/// Sends a message, if it is switched on.
pub fn say(catalog: &Catalog, player: Uuid, message: Msg, vals: &Vals<'_>) {
    if let Some(text) = catalog.words(player).message(message) {
        // A player who left meanwhile needs no message.
        let _ = Player::new(player).send(text.render(vals));
    }
}

/// Tells a player why nothing happens, with the sound for it.
pub fn refuse(catalog: &Catalog, player: Uuid, message: Msg, vals: &Vals<'_>) {
    say(catalog, player, message, vals);
    play(catalog.settings.refuse_sound.as_ref(), player);
}

pub fn play(sound: Option<&Sound>, player: Uuid) {
    if let Some(s) = sound {
        let player = Player::new(player);
        // An unknown sound id is no reason to stop a trade.
        let _ = player
            .position()
            .and_then(|at| player.sound(&s.id, sound_source::MASTER, at.pos, s.volume, s.pitch));
    }
}

/// Why this player cannot trade where and as they are.
pub fn blocked(catalog: &Catalog, player: Uuid) -> Result<Option<Msg>> {
    let settings = &catalog.settings;
    if settings.blocked_gamemodes == 0 && settings.disabled_worlds.is_empty() {
        return Ok(None);
    }
    let info = Player::new(player).info()?;
    if settings.blocked_gamemodes & (1 << info.game_mode.min(31)) != 0 {
        return Ok(Some(Msg::WrongGamemode));
    }
    if settings.disabled_worlds.is_empty() {
        return Ok(None);
    }
    let off = settings
        .disabled_worlds
        .iter()
        .any(|name| World::find(name).is_ok_and(|world| world == World(info.world)));
    Ok(off.then_some(Msg::WrongWorld))
}

/// Whether the player is dead: what would go into their inventory is gone at the respawn.
pub fn is_dead(ctx: &Ctx<'_>, player: Uuid) -> bool {
    ctx.player(player)
        .health()
        .is_ok_and(|health| health <= 0.0)
}

/// Whether the player may use a section.
pub fn may_open(player: Uuid, section: &Section) -> bool {
    Player::new(player)
        .has_permission(&section.node)
        .unwrap_or(false)
}
