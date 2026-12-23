//! Where items go in a list of slots.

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
}
