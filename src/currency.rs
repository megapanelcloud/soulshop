//! What a shop trades in: the economy plugin's money, experience levels or items.

use soulshale_plugin::services::{Economy, Refusal};
use soulshale_plugin::{Ctx, ErrorCode, Key, Result, Uuid};

use crate::config::{Reason, Settings, Words};
use crate::inventory::{self, Contents};
use crate::logic::markup::amount_text;
use crate::logic::{price, slots};

/// The most stacks of an item currency a payment drops at a player's feet.
const MAX_DROPPED: u32 = 100;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A currency of the economy plugin; the empty name is its default.
    Economy(Box<str>),
    Levels,
    /// A plain item: key, number, stack size.
    Item(Key, u32, u32),
}

/// How a payment ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paid {
    Done,
    TooPoor,
    /// Nobody provides an economy.
    NoEconomy,
    /// The economy plugin said no, and why.
    Refused(Reason),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Currency {
    pub kind: Kind,
    /// The name of the item, for the format.
    pub name: Box<str>,
}

impl Currency {
    /// Decimals of an amount; `None`: any.
    fn digits(&self) -> Option<u32> {
        match self.kind {
            Kind::Economy(_) => match Economy::fractional_digits() {
                Ok(n) => u32::try_from(n).ok(),
                Err(_) => Some(2),
            },
            Kind::Levels | Kind::Item(..) => Some(0),
        }
    }

    /// What a player pays for a price.
    pub fn cost(&self, amount: f64) -> f64 {
        price::up(amount, self.digits())
    }

    /// What a player gets for a price.
    pub fn yields(&self, amount: f64) -> f64 {
        price::down(amount, self.digits())
    }

    /// An amount as players read it.
    pub fn text(&self, amount: f64, settings: &Settings, words: &Words) -> String {
        let format = match &self.kind {
            Kind::Economy(name) => {
                if settings.money_format.is_empty() {
                    return Economy::format(name, amount).unwrap_or_else(|_| price::number(amount));
                }
                &settings.money_format
            }
            Kind::Levels => &words.levels_format,
            Kind::Item(..) => &words.item_format,
        };
        amount_text(format, &price::number(amount), &self.name)
    }

    /// What the player has; `None` without an economy.
    pub fn balance(&self, ctx: &Ctx<'_>, player: Uuid) -> Result<Option<f64>> {
        match self.kind {
            Kind::Economy(ref name) => match Economy::balance(player, name) {
                Ok(balance) => Ok(Some(balance)),
                Err(e) if e.code() == ErrorCode::NotFound => {
                    // No account yet, or nobody who keeps accounts.
                    Ok(Economy::available().then_some(0.0))
                }
                Err(e) => Err(e),
            },
            #[expect(clippy::cast_precision_loss, reason = "levels are 32 bit")]
            Kind::Levels => Ok(Some(ctx.player(player).xp_level()? as f64)),
            Kind::Item(_, id, _) => {
                let contents = Contents::of_player(ctx, player)?;
                Ok(Some(f64::from(
                    contents.plain_counts(id).iter().flatten().sum::<u32>(),
                )))
            }
        }
    }

    /// Takes `amount`, all of it or nothing.
    pub fn charge(&self, ctx: &Ctx<'_>, player: Uuid, amount: f64) -> Result<Paid> {
        if amount <= 0.0 {
            return Ok(Paid::Done);
        }
        match self.kind {
            Kind::Economy(ref name) => match Economy::withdraw(player, name, amount) {
                Ok(outcome) => Ok(match outcome.refused {
                    None => Paid::Done,
                    Some(Refusal::InsufficientFunds | Refusal::NoAccount) => Paid::TooPoor,
                    Some(why) => Paid::Refused(reason(why)),
                }),
                Err(e) if e.code() == ErrorCode::NotFound => Ok(Paid::NoEconomy),
                Err(e) => Err(e),
            },
            Kind::Levels => {
                let entity = ctx.player(player);
                let has = entity.xp_level()?;
                let Some(left) = has.checked_sub(whole(amount)).filter(|&l| l >= 0) else {
                    return Ok(Paid::TooPoor);
                };
                entity.set_xp_level(left)?;
                Ok(Paid::Done)
            }
            Kind::Item(_, id, _) => {
                let mut contents = Contents::of_player(ctx, player)?;
                let n = u32::try_from(whole(amount)).unwrap_or(u32::MAX);
                let (slots, taken) = slots::take(&contents.plain_counts(id), n);
                if taken < n {
                    return Ok(Paid::TooPoor);
                }
                let mut changed = 0;
                for (slot, count) in slots {
                    inventory::set_plain(&mut contents.slots, &mut changed, slot, id, count);
                }
                contents.write_player(ctx, player, changed)?;
                Ok(Paid::Done)
            }
        }
    }

    /// Whether an amount can be paid out: items are only dropped up to [`MAX_DROPPED`] stacks.
    pub fn carries(&self, ctx: &Ctx<'_>, player: Uuid, amount: f64) -> Result<bool> {
        let Kind::Item(_, id, max) = self.kind else {
            return Ok(true);
        };
        let contents = Contents::of_player(ctx, player)?;
        let room = slots::room(&contents.plain_counts(id), max);
        let limit = u64::from(room) + u64::from(max) * u64::from(MAX_DROPPED);
        Ok(u64::try_from(whole(amount)).unwrap_or(0) <= limit)
    }

    /// Pays `amount` out.
    pub fn pay(&self, ctx: &Ctx<'_>, player: Uuid, amount: f64) -> Result<Paid> {
        if amount <= 0.0 {
            return Ok(Paid::Done);
        }
        match self.kind {
            Kind::Economy(ref name) => {
                let mut outcome = Economy::deposit(player, name, amount);
                if matches!(&outcome, Ok(o) if o.refused == Some(Refusal::NoAccount)) {
                    Economy::create_account(player)?;
                    outcome = Economy::deposit(player, name, amount);
                }
                match outcome {
                    Ok(outcome) => Ok(outcome
                        .refused
                        .map_or(Paid::Done, |why| Paid::Refused(reason(why)))),
                    Err(e) if e.code() == ErrorCode::NotFound => Ok(Paid::NoEconomy),
                    Err(e) => Err(e),
                }
            }
            Kind::Levels => {
                let entity = ctx.player(player);
                let level = entity.xp_level()?.saturating_add(whole(amount));
                entity.set_xp_level(level.min(i64::from(i32::MAX)))?;
                Ok(Paid::Done)
            }
            Kind::Item(key, id, max) => {
                let n = u32::try_from(whole(amount)).unwrap_or(u32::MAX);
                let mut contents = Contents::of_player(ctx, player)?;
                let placed = slots::place(&contents.plain_counts(id), n, max);
                // Every stack to drop is made before a slot changes.
                let rest = inventory::stacks(key, placed.left, max)?;
                let mut changed = 0;
                for (slot, count) in placed.into {
                    inventory::set_plain(&mut contents.slots, &mut changed, slot, id, count);
                }
                contents.write_player(ctx, player, changed)?;
                // A part is paid: the sold items must not come back now.
                if let Err(e) = inventory::drop_at(ctx, player, rest) {
                    soulshale_plugin::error!("{} of a payment cannot be dropped: {e}", placed.left);
                }
                Ok(Paid::Done)
            }
        }
    }
}

/// A rounded amount as a whole number.
fn whole(amount: f64) -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "prices are capped far below 2^63"
    )]
    let n = amount as i64;
    n
}

fn reason(why: Refusal) -> Reason {
    match why {
        Refusal::InsufficientFunds => Reason::Funds,
        Refusal::NoAccount => Reason::Account,
        Refusal::InvalidAmount => Reason::Amount,
        Refusal::Limit => Reason::Limit,
        // `Failed`, and what a later server may add.
        _ => Reason::Failed,
    }
}
