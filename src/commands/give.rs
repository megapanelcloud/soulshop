//! `/shopgive`.

use soulshale_plugin::{ArgType, Ctx, Error, Invocation, Player, Result};

use super::{Node, Reply, arg, literal, path, section, target};
use crate::SoulShop;
use crate::core::on_player;
use crate::shopfile::MAX_AMOUNT;

pub fn give(name: &str) -> Node {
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
        Reply::to(inv).say(
            &this.core.catalog(),
            true,
            &format!("Gave {amount}x {name}.{path} to {who}."),
        );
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
