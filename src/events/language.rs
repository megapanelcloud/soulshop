//! Which language each player's client shows.

use soulshale_plugin::event::{PlayerClientOptions, PlayerLeave};
use soulshale_plugin::{Concurrent, Load, Result};

use crate::SoulShop;

pub fn register(load: &mut Load<SoulShop, Concurrent>) -> Result<()> {
    // Sent as the player joins and on every change.
    load.on::<PlayerClientOptions>().handle(|this, _, e| {
        this.core.readers.set(e.player().to_u128(), e.locale());
        Ok(())
    })?;
    load.on::<PlayerLeave>().handle(|this, _, e| {
        this.core.readers.forget(e.player().to_u128());
        Ok(())
    })?;
    Ok(())
}
