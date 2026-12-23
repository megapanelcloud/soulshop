//! The ledger as a text file, and back.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::{Count, Entry, Market};

impl Market {
    /// The file's text when something changed since the last call. Counts that restocked
    /// meanwhile are forgotten here, so neither memory nor file grow with players long gone.
    pub fn save(&mut self, restock: impl Fn(u32) -> u32, now: u64) -> Option<String> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        self.players
            .retain(|(_, i), c| !c.is_empty() && !c.over(restock(*i), now));
        self.players.shrink_to_fit();
        let mut out =
            String::from("# SoulShop: stock, limits and demand. Written by the plugin.\n");
        for e in &self.entries {
            if !e.count.is_empty() || e.demand != 0.0 {
                let Count {
                    bought,
                    sold,
                    since,
                } = e.count;
                let _ = writeln!(
                    out,
                    "item\t{}\t{bought}\t{sold}\t{since}\t{}\t{}",
                    e.key, e.demand, e.demand_at
                );
            }
        }
        for ((player, i), c) in &self.players {
            if let Some(e) = self.entries.get(*i as usize) {
                let Count {
                    bought,
                    sold,
                    since,
                } = c;
                let _ = writeln!(
                    out,
                    "player\t{}\t{player:032x}\t{bought}\t{sold}\t{since}",
                    e.key
                );
            }
        }
        Some(out)
    }

    /// Marks the ledger as unsaved, after writing the file failed.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// Reads what [`Market::save`] wrote; how many lines did not read. Items the ledger has not
    /// been numbered for are added to it, so that [`Market::renumber`] finds them.
    pub fn load(&mut self, text: &str) -> usize {
        let mut index: HashMap<Box<str>, u32> = self
            .entries
            .iter()
            .zip(0..)
            .map(|(e, i)| (e.key.clone(), i))
            .collect();
        let mut bad = 0;
        for line in text
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            if self.load_line(&mut index, line).is_none() {
                bad += 1;
            }
        }
        bad
    }

    /// The number of an item, which is added when it has none.
    fn number_of(&mut self, index: &mut HashMap<Box<str>, u32>, key: &str) -> Option<u32> {
        if let Some(&i) = index.get(key) {
            return Some(i);
        }
        let i = u32::try_from(self.entries.len()).ok()?;
        self.entries.push(Entry {
            key: key.into(),
            ..Entry::default()
        });
        index.insert(key.into(), i);
        Some(i)
    }

    fn load_line(&mut self, index: &mut HashMap<Box<str>, u32>, line: &str) -> Option<()> {
        let fields: Vec<&str> = line.split('\t').collect();
        match *fields.as_slice() {
            ["item", key, bought, sold, since, demand, demand_at] => {
                let count = Count {
                    bought: bought.parse().ok()?,
                    sold: sold.parse().ok()?,
                    since: since.parse().ok()?,
                };
                let demand: f64 = demand.parse().ok().filter(|d: &f64| d.is_finite())?;
                let demand_at = demand_at.parse().ok()?;
                let i = self.number_of(index, key)?;
                let entry = self.entries.get_mut(i as usize)?;
                entry.count = count;
                entry.demand = demand;
                entry.demand_at = demand_at;
            }
            ["player", key, player, bought, sold, since] => {
                let player = u128::from_str_radix(player, 16).ok()?;
                let count = Count {
                    bought: bought.parse().ok()?,
                    sold: sold.parse().ok()?,
                    since: since.parse().ok()?,
                };
                let i = self.number_of(index, key)?;
                self.players.insert((player, i), count);
            }
            _ => return None,
        }
        Some(())
    }
}
