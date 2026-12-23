//! A player's 36 slots: how much fits, where it goes, and one write per run of changed slots.

use soulshale_plugin::abi::inventories::{Holder, SlotContent, holder};
use soulshale_plugin::abi::{self, item_stack};
use soulshale_plugin::{
    BlockPos, Container, Ctx, Error, ItemStack, Key, Owner, Result, Uuid, WorldHandle, raw,
    scheduler,
};

/// The slots a player carries items in (hotbar and the three rows), without armour and offhand.
pub const SLOTS: usize = 36;

const EMPTY: SlotContent = SlotContent {
    item: 0,
    count: 0,
    stack: item_stack::EMPTY,
};

/// A set of slots, one bit each. Menus have up to 54.
pub type Mask = u64;

/// The slots of a holder as they were read. The stacks with components are handles this owns.
#[derive(Debug)]
pub struct Contents {
    pub slots: Vec<SlotContent>,
    owned: Vec<ItemStack>,
}

impl Contents {
    pub fn of_player(ctx: &Ctx<'_>, player: Uuid) -> Result<Contents> {
        Contents::read(ctx, &player_holder(player), SLOTS)
    }

    pub fn read(ctx: &Ctx<'_>, holder: &Holder, len: usize) -> Result<Contents> {
        let mut slots = vec![EMPTY; len];
        raw::inventories::slot_contents(ctx, holder, 0, &mut slots)?;
        let owned = slots
            .iter()
            .filter(|s| s.stack != item_stack::EMPTY)
            .map(|s| ItemStack::from_handle(s.stack))
            .collect();
        Ok(Contents { slots, owned })
    }

    /// The counts of the slots with plain stacks of `item`, 0 for empty slots.
    pub fn plain_counts(&self, item: u32) -> Vec<Option<u32>> {
        self.counts(|_, s| s.item == item && s.stack == item_stack::EMPTY)
    }

    /// The counts of the slots `is` picks, 0 for empty slots.
    pub fn counts(&self, is: impl Fn(usize, &SlotContent) -> bool) -> Vec<Option<u32>> {
        self.slots
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if is_empty(s) {
                    Some(0)
                } else {
                    is(i, s).then(|| count(s))
                }
            })
            .collect()
    }

    /// Writes the changed slots back into the player's inventory.
    pub fn write_player(&self, ctx: &Ctx<'_>, player: Uuid, changed: Mask) -> Result<()> {
        write(ctx, &player_holder(player), &self.slots, changed)
    }

    /// The stack with components of a slot; `None` for a plain or empty one.
    pub fn stack(&self, slot: usize) -> Option<&ItemStack> {
        let handle = self.slots.get(slot)?.stack;
        self.owned.iter().find(|s| s.handle() == handle)
    }
}

pub fn player_holder(player: Uuid) -> Holder {
    record(holder::ENTITY, player, 0)
}

pub fn menu_holder(player: Uuid) -> Holder {
    record(holder::MENU, player, 0)
}

pub fn container_holder(container: u64) -> Holder {
    record(holder::CONTAINER, Uuid::from_u128(0), container)
}

fn record(kind: u32, entity: Uuid, container: u64) -> Holder {
    Holder {
        size: abi::size_of::<Holder>(),
        kind,
        entity,
        pos: BlockPos { x: 0, y: 0, z: 0 },
        world: WorldHandle {
            index: 0,
            generation: 0,
        },
        container,
    }
}

/// What items are sold out of.
#[derive(Clone, Copy, Debug)]
pub enum Place<'a> {
    Player(Uuid),
    /// The sell screen's own slots.
    Container(&'a Container),
}

impl Place<'_> {
    pub fn read(&self, ctx: &Ctx<'_>) -> Result<Contents> {
        match *self {
            Place::Player(player) => Contents::of_player(ctx, player),
            Place::Container(c) => {
                Contents::read(ctx, &container_holder(c.handle()), c.size() as usize)
            }
        }
    }

    /// Writes the slots of `changed`. `key` names the plain items in them.
    pub fn write(
        &self,
        ctx: &Ctx<'_>,
        slots: &[SlotContent],
        changed: Mask,
        key: impl Fn(u32) -> Option<Key>,
    ) -> Result<()> {
        let container = match *self {
            Place::Player(player) => return write(ctx, &player_holder(player), slots, changed),
            Place::Container(container) => container,
        };
        // While the screen closes, a write through its holder waits for the end of the event
        // and may be dropped then, with everything else this plugin wrote in it. A container's
        // own function writes at once.
        for (first, run) in runs(slots, changed) {
            for (slot, s) in (first..).zip(run) {
                if is_empty(s) {
                    container.clear(slot)?;
                } else if s.stack != item_stack::EMPTY {
                    raw::inventories::set_container_slot(container.handle(), slot, s.stack)?;
                } else {
                    let key = key(s.item).ok_or_else(|| Error::msg("an unknown item"))?;
                    container.set(slot, &ItemStack::new(key, count(s))?)?;
                }
            }
        }
        Ok(())
    }
}

/// Drops stacks where a player stands. The world does it, not the player: it also works for one
/// who is just leaving.
pub fn drop_at(ctx: &Ctx<'_>, player: Uuid, stacks: Vec<ItemStack>) -> Result<()> {
    if stacks.is_empty() {
        return Ok(());
    }
    let at = ctx.entity(player).location()?;
    scheduler::run_on(Owner::World(at.world), 0, move |ctx| {
        let kind = Key::of("minecraft:item")?;
        for stack in &stacks {
            let item = stack.to_snbt()?;
            let nbt = format!("{{Item:{item},PickupDelay:10s}}");
            if let Err(e) = ctx.world(at.world).spawn(kind, at.pos, 0.0, 0.0, &nbt) {
                soulshale_plugin::error!("this could not be dropped for a player: {item}: {e}");
            }
        }
        Ok(())
    })
    .map(drop)
}

/// Drops `n` plain items where a player stands.
pub fn drop_plain(ctx: &Ctx<'_>, player: Uuid, key: Key, n: u32, max: u32) -> Result<()> {
    let (max, mut left, mut stacks) = (max.max(1), n, Vec::new());
    while left > 0 {
        let count = left.min(max);
        stacks.push(ItemStack::new(key, count)?);
        left -= count;
    }
    drop_at(ctx, player, stacks)
}

/// Writes the slots of `changed`, neighbours in one call.
pub fn write(ctx: &Ctx<'_>, holder: &Holder, slots: &[SlotContent], changed: Mask) -> Result<()> {
    for (first, run) in runs(slots, changed) {
        raw::inventories::set_slot_contents(ctx, holder, first, run)?;
    }
    Ok(())
}

fn runs(slots: &[SlotContent], changed: Mask) -> impl Iterator<Item = (u32, &[SlotContent])> {
    let mut at = 0u32;
    std::iter::from_fn(move || {
        let rest = changed.checked_shr(at)?;
        if rest == 0 {
            return None;
        }
        let first = at + rest.trailing_zeros();
        let len = changed.checked_shr(first)?.trailing_ones();
        at = first + len;
        let range = first as usize..slots.len().min(at as usize);
        Some((first, slots.get(range)?))
    })
}

fn bit(slot: usize) -> Mask {
    u32::try_from(slot)
        .ok()
        .and_then(|s| 1u64.checked_shl(s))
        .unwrap_or(0)
}

pub fn is_empty(slot: &SlotContent) -> bool {
    slot.stack == item_stack::EMPTY && (slot.item == 0 || slot.count <= 0)
}

/// The count of a slot, which reads carry for stacks with components too.
pub fn count(slot: &SlotContent) -> u32 {
    u32::try_from(slot.count).unwrap_or(0)
}

/// Where `n` items go.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Placement {
    /// Slot and its new count.
    pub into: Vec<(usize, u32)>,
    /// What did not fit.
    pub left: u32,
}

/// Places `n` items as Vanilla does, first onto stacks of the item, then into empty slots.
/// `counts` has the count of every slot that holds the item, 0 for an empty slot and `None`
/// for one with something else.
pub fn place(counts: &[Option<u32>], n: u32, max: u32) -> Placement {
    let max = max.max(1);
    let mut left = n;
    let mut into = Vec::new();
    for empty in [false, true] {
        for (slot, count) in counts.iter().enumerate() {
            let Some(count) = count.filter(|&c| (c == 0) == empty && c < max) else {
                continue;
            };
            if left == 0 {
                return Placement { into, left };
            }
            let add = left.min(max - count);
            into.push((slot, count + add));
            left -= add;
        }
    }
    Placement { into, left }
}

/// How many items of a kind fit.
pub fn room(counts: &[Option<u32>], max: u32) -> u32 {
    counts
        .iter()
        .flatten()
        .map(|&c| max.saturating_sub(c))
        .sum()
}

/// Takes up to `n` items out of the slots that hold them; the slots' new counts and what was
/// taken. Later slots go first, so that the hotbar is emptied last.
pub fn take(counts: &[Option<u32>], n: u32) -> (Vec<(usize, u32)>, u32) {
    let mut left = n;
    let mut out = Vec::new();
    for (slot, count) in counts.iter().enumerate().rev() {
        let Some(count) = count.filter(|&c| c > 0) else {
            continue;
        };
        if left == 0 {
            break;
        }
        let taken = count.min(left);
        out.push((slot, count - taken));
        left -= taken;
    }
    (out, n - left)
}

/// Sets a slot to a plain stack and notes it in `changed`.
pub fn set_plain(slots: &mut [SlotContent], changed: &mut Mask, slot: usize, item: u32, n: u32) {
    set(slots, changed, slot, |s| {
        *s = if n == 0 {
            EMPTY
        } else {
            SlotContent {
                item,
                count: i32::try_from(n).unwrap_or(i32::MAX),
                stack: item_stack::EMPTY,
            }
        };
    });
}

/// Sets a slot to a stack with components, which must live until the write.
pub fn set_stack(slots: &mut [SlotContent], changed: &mut Mask, slot: usize, stack: &ItemStack) {
    set(slots, changed, slot, |s| {
        *s = SlotContent {
            stack: stack.handle(),
            ..EMPTY
        };
    });
}

fn set(
    slots: &mut [SlotContent],
    changed: &mut Mask,
    slot: usize,
    f: impl FnOnce(&mut SlotContent),
) {
    if let Some(s) = slots.get_mut(slot) {
        f(s);
        *changed |= bit(slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_merge_before_they_fill_slots() {
        let counts = [None, Some(0), Some(60), Some(64), Some(0)];
        assert_eq!(room(&counts, 64), 132);
        let p = place(&counts, 70, 64);
        assert_eq!(p.into, [(2, 64), (1, 64), (4, 2)]);
        assert_eq!(p.left, 0);
        assert_eq!(place(&counts, 200, 64).left, 68);
        assert_eq!(place(&[None], 5, 64).left, 5);
        assert_eq!(place(&[Some(0), Some(0)], 2, 1).into, [(0, 1), (1, 1)]);
    }

    #[test]
    fn overfull_stacks_take_nothing_more() {
        assert_eq!(room(&[Some(99)], 64), 0);
        assert_eq!(place(&[Some(99)], 1, 64).left, 1);
    }

    #[test]
    fn items_are_taken_from_the_back() {
        let counts = [Some(10), None, Some(5), Some(0), Some(64)];
        assert_eq!(take(&counts, 66), (vec![(4, 0), (2, 3)], 66));
        assert_eq!(take(&counts, 1000).1, 79);
        assert_eq!(take(&counts, 0), (vec![], 0));
    }

    #[test]
    fn changed_slots_are_written_in_runs() {
        let mut slots = vec![EMPTY; 36];
        let mut changed = 0;
        for slot in [0, 1, 5, 34, 35] {
            set_plain(&mut slots, &mut changed, slot, 7, 3);
        }
        let found: Vec<_> = runs(&slots, changed)
            .map(|(at, run)| (at, run.len()))
            .collect();
        assert_eq!(found, [(0, 2), (5, 1), (34, 2)]);
        assert_eq!(runs(&slots, 0).count(), 0);
        let all = vec![EMPTY; 54];
        let whole: Vec<_> = runs(&all, (1 << 54) - 1)
            .map(|(a, r)| (a, r.len()))
            .collect();
        assert_eq!(whole, [(0, 54)]);
    }
}
