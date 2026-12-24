//! Where the sections go in the main menu, and offers that do not fit together.

use super::{Item, Section};
use crate::config::Problems;
use crate::logic::arbitrage::{self, Offer};

/// The slot of a section that stays out of the main menu.
pub const HIDDEN: u8 = u8::MAX;

/// The slot of a section that takes the next free one.
pub const NEXT: u8 = u8::MAX - 1;

/// Names plain items that one offer sells for less than another one pays in the same currency:
/// `never-sell-above-buy` looks at each offer alone.
pub fn warn_of_loops(sections: &[Section], items: &[Item], problems: &mut Problems) {
    let offers = items
        .iter()
        .filter(|i| i.product().is_none())
        .filter_map(|i| {
            let currency = &sections.get(usize::from(i.section))?.currency;
            Some(Offer {
                item: i.id,
                currency,
                buy: i.buy,
                sell: i.sell,
                data: i,
            })
        });
    for (cheap, dear) in arbitrage::loops(offers) {
        let name = |i: &Item| {
            let section = sections.get(usize::from(i.section));
            format!("{}.{}", section.map_or("", |s| &s.name), i.path)
        };
        problems.push(format!(
            "{} sells for {} but {} pays {} for it: players can earn money in a loop",
            name(cheap),
            cheap.buy,
            name(dear),
            dear.sell
        ));
    }
}

/// Gives the sections of the main menu their slots; `HIDDEN` stays out of it.
pub fn places(sections: &mut [Section], rows: u8, problems: &mut Problems) {
    let size = rows * 9;
    let mut taken = 0u64;
    for s in sections.iter_mut() {
        if let Some(slot) = s.slot.filter(|&slot| slot != HIDDEN && slot != NEXT) {
            if slot >= size || taken & (1 << slot) != 0 {
                problems.push(format!(
                    "sections/{}.yml: slot {slot} is taken or outside of the main menu",
                    s.name
                ));
                s.slot = Some(NEXT);
            } else {
                taken |= 1 << slot;
            }
        }
    }
    for s in sections.iter_mut() {
        match s.slot {
            Some(HIDDEN) => s.slot = None,
            Some(NEXT) => {
                s.slot = (0..size).find(|slot| taken & (1 << slot) == 0);
                if let Some(slot) = s.slot {
                    taken |= 1 << slot;
                }
            }
            _ => {}
        }
    }
}
