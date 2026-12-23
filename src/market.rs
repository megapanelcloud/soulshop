//! What the shop remembers between trades: stock, limits per player and demand. Nothing here
//! ticks: a restock or a recovering price is worked out from the clock when somebody looks.

use std::collections::HashMap;
use std::fmt::Write as _;

/// Which way a trade goes, seen from the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

/// Prices that follow demand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dynamic {
    /// How much one item moves the price, as a part of it (0.001 is 0.1 %).
    pub step: f64,
    /// The furthest the price rises and falls, as a part of it.
    pub up: f64,
    pub down: f64,
    /// Seconds until a price at its limit is back to normal; 0: it stays.
    pub recovery: u32,
}

/// The limits of one item. `None`: no limit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rules {
    /// Bought by everybody together, and by one player.
    pub stock: Option<u32>,
    pub buy_limit: Option<u32>,
    /// Sold by everybody together, and by one player.
    pub sell_stock: Option<u32>,
    pub sell_limit: Option<u32>,
    /// Seconds after the first trade until the counts start again; 0: never.
    pub restock: u32,
    pub dynamic: Option<Dynamic>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        *self == Rules::default()
    }

    fn counts_all(&self) -> bool {
        self.stock.is_some() || self.sell_stock.is_some()
    }

    fn counts_player(&self) -> bool {
        self.buy_limit.is_some() || self.sell_limit.is_some()
    }
}

/// Counts since `since` (seconds since 1970).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Count {
    bought: u32,
    sold: u32,
    since: u64,
}

impl Count {
    fn over(&self, restock: u32, now: u64) -> bool {
        restock > 0 && now >= self.since.saturating_add(u64::from(restock))
    }

    fn at(self, restock: u32, now: u64) -> Count {
        if self.over(restock, now) {
            Count::default()
        } else {
            self
        }
    }

    fn side(&mut self, side: Side) -> &mut u32 {
        match side {
            Side::Buy => &mut self.bought,
            Side::Sell => &mut self.sold,
        }
    }

    fn add(&mut self, side: Side, n: u32, now: u64) {
        if self.bought == 0 && self.sold == 0 {
            self.since = now;
        }
        let count = self.side(side);
        *count = count.saturating_add(n);
    }

    fn is_empty(&self) -> bool {
        self.bought == 0 && self.sold == 0
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    /// `<section>.<path>`, which outlives a reload.
    key: Box<str>,
    count: Count,
    /// -1 to 1 times the limits of [`Dynamic`], as it was at `demand_at`.
    demand: f64,
    demand_at: u64,
}

/// The ledger. Items are numbered as the catalog numbers those with [`Rules`].
#[derive(Debug, Default)]
pub struct Market {
    entries: Vec<Entry>,
    players: HashMap<(u128, u32), Count>,
    /// Which catalog the numbers belong to.
    generation: u64,
    /// Something changed since the last [`Market::save`].
    dirty: bool,
}

/// What a trade took from the ledger, to put it back when the trade fails.
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct Ticket {
    item: u32,
    player: u128,
    side: Side,
    n: u32,
    demand: f64,
}

fn demand_now(entry: &Entry, dynamic: &Dynamic, now: u64) -> f64 {
    let demand = entry.demand.clamp(-dynamic.down, dynamic.up);
    if dynamic.recovery == 0 || demand == 0.0 {
        return demand;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds are far below 2^52, and a price needs no more"
    )]
    let passed = now.saturating_sub(entry.demand_at) as f64 / f64::from(dynamic.recovery);
    if demand > 0.0 {
        (demand - passed * dynamic.up).max(0.0)
    } else {
        (demand + passed * dynamic.down).min(0.0)
    }
}

/// The mean of `demand` on the way from `from` over `n` steps, kept within the limits.
fn mean(from: f64, side: Side, n: u32, d: &Dynamic) -> (f64, f64) {
    let n = f64::from(n);
    let (limit, step) = match side {
        Side::Buy => (d.up, d.step),
        Side::Sell => (-d.down, -d.step),
    };
    let to = from + step * n;
    if n == 0.0 || step == 0.0 {
        return (from, from);
    }
    // Steps until the limit is reached; the rest of the way is flat.
    let free = ((limit - from) / step).clamp(0.0, n);
    let end = if free < n { limit } else { to };
    (((from + end) / 2.0 * free + limit * (n - free)) / n, end)
}

impl Market {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn entry(&self, item: u32) -> Option<&Entry> {
        self.entries.get(item as usize)
    }

    /// How many more of an item `player` may trade; `None`: any number.
    pub fn left(
        &self,
        item: u32,
        player: u128,
        rules: &Rules,
        side: Side,
        now: u64,
    ) -> Option<u32> {
        let (all, own) = match side {
            Side::Buy => (rules.stock, rules.buy_limit),
            Side::Sell => (rules.sell_stock, rules.sell_limit),
        };
        let all = all.map(|limit| {
            let mut count = self.entry(item).map_or(Count::default(), |e| e.count);
            count = count.at(rules.restock, now);
            limit.saturating_sub(*count.side(side))
        });
        let own = own.map(|limit| {
            let count = self.players.get(&(player, item)).copied();
            let mut count = count.unwrap_or_default().at(rules.restock, now);
            limit.saturating_sub(*count.side(side))
        });
        match (all, own) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// How many are left for everybody together.
    pub fn stock(&self, item: u32, rules: &Rules, side: Side, now: u64) -> Option<u32> {
        let shared = Rules {
            buy_limit: None,
            sell_limit: None,
            ..*rules
        };
        self.left(item, 0, &shared, side, now)
    }

    /// Seconds until the counts of an item start again for `player`; `None` when nothing is
    /// counted or nothing restocks.
    pub fn restocks_in(&self, item: u32, player: u128, rules: &Rules, now: u64) -> Option<u64> {
        if rules.restock == 0 {
            return None;
        }
        let all = self.entry(item).map(|e| e.count);
        let own = self.players.get(&(player, item)).copied();
        [all, own]
            .into_iter()
            .flatten()
            .map(|c| c.at(rules.restock, now))
            .filter(|c| !c.is_empty())
            .map(|c| c.since.saturating_add(u64::from(rules.restock)) - now)
            .max()
    }

    /// What the price is multiplied with for the next `n` items.
    pub fn factor(&self, item: u32, rules: &Rules, side: Side, n: u32, now: u64) -> f64 {
        match (&rules.dynamic, self.entry(item)) {
            (Some(d), Some(entry)) => 1.0 + mean(demand_now(entry, d, now), side, n, d).0,
            _ => 1.0,
        }
    }

    /// Takes up to `n` items: how many, the factor of their price, and the ticket that undoes
    /// it. `None` when nothing is left.
    pub fn take(
        &mut self,
        item: u32,
        player: u128,
        rules: &Rules,
        side: Side,
        n: u32,
        now: u64,
    ) -> Option<(u32, f64, Ticket)> {
        let n = self
            .left(item, player, rules, side, now)
            .map_or(n, |left| left.min(n));
        if n == 0 {
            return None;
        }
        let entry = self.entries.get_mut(item as usize)?;
        let mut factor = 1.0;
        let mut moved = 0.0;
        if let Some(d) = &rules.dynamic {
            let from = demand_now(entry, d, now);
            let (mean, end) = mean(from, side, n, d);
            factor = 1.0 + mean;
            moved = end - from;
            entry.demand = end;
            entry.demand_at = now;
        }
        if rules.counts_all() {
            entry.count = entry.count.at(rules.restock, now);
            entry.count.add(side, n, now);
        }
        if rules.counts_player() {
            let count = self.players.entry((player, item)).or_default();
            *count = count.at(rules.restock, now);
            count.add(side, n, now);
        }
        self.dirty = true;
        let ticket = Ticket {
            item,
            player,
            side,
            n,
            demand: moved,
        };
        Some((n, factor, ticket))
    }

    /// Undoes a trade that failed after [`Market::take`].
    pub fn put_back(&mut self, ticket: Ticket) {
        let back = |count: &mut Count| {
            let side = count.side(ticket.side);
            *side = side.saturating_sub(ticket.n);
        };
        if let Some(entry) = self.entries.get_mut(ticket.item as usize) {
            back(&mut entry.count);
            entry.demand -= ticket.demand;
        }
        if let Some(count) = self.players.get_mut(&(ticket.player, ticket.item)) {
            back(count);
        }
        self.dirty = true;
    }

    /// Renumbers the ledger for a new catalog, whose items with rules have these keys. What
    /// belongs to items that are gone is dropped.
    pub fn renumber(&mut self, keys: impl Iterator<Item = String>, generation: u64) {
        self.generation = generation;
        let mut old: HashMap<Box<str>, (u32, Entry)> = std::mem::take(&mut self.entries)
            .into_iter()
            .zip(0..)
            .map(|(e, i)| (e.key.clone(), (i, e)))
            .collect();
        let mut moved = HashMap::new();
        for (new, key) in (0u32..).zip(keys) {
            let entry = match old.remove(key.as_str()) {
                Some((i, entry)) => {
                    moved.insert(i, new);
                    entry
                }
                None => Entry {
                    key: key.into(),
                    ..Entry::default()
                },
            };
            self.entries.push(entry);
        }
        self.players = std::mem::take(&mut self.players)
            .into_iter()
            .filter_map(|((player, i), count)| Some(((player, *moved.get(&i)?), count)))
            .collect();
    }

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

    /// Reads what [`Market::save`] wrote into a ledger with its items numbered; how many lines
    /// did not read.
    pub fn load(&mut self, text: &str) -> usize {
        let index: HashMap<Box<str>, u32> = self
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
            if self.load_line(&index, line).is_none() {
                bad += 1;
            }
        }
        bad
    }

    fn load_line(&mut self, index: &HashMap<Box<str>, u32>, line: &str) -> Option<()> {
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
                // An item that is gone from the shop is no error.
                if let Some(entry) = index
                    .get(key)
                    .and_then(|&i| self.entries.get_mut(i as usize))
                {
                    entry.count = count;
                    entry.demand = demand;
                    entry.demand_at = demand_at;
                }
            }
            ["player", key, player, bought, sold, since] => {
                let player = u128::from_str_radix(player, 16).ok()?;
                let count = Count {
                    bought: bought.parse().ok()?,
                    sold: sold.parse().ok()?,
                    since: since.parse().ok()?,
                };
                if let Some(&i) = index.get(key) {
                    self.players.insert((player, i), count);
                }
            }
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DYNAMIC: Dynamic = Dynamic {
        step: 0.01,
        up: 0.5,
        down: 0.4,
        recovery: 100,
    };

    fn market(n: usize) -> Market {
        let mut m = Market::default();
        m.renumber((0..n).map(|i| format!("Blocks.{i}")), 0);
        m
    }

    #[test]
    fn stock_is_shared_and_limits_are_not() {
        let rules = Rules {
            stock: Some(100),
            buy_limit: Some(40),
            restock: 60,
            ..Rules::default()
        };
        let mut m = market(1);
        let (n, factor, _) = m.take(0, 1, &rules, Side::Buy, 64, 1000).unwrap();
        assert_eq!((n, factor), (40, 1.0));
        assert!(m.take(0, 1, &rules, Side::Buy, 1, 1000).is_none());
        assert_eq!(m.take(0, 2, &rules, Side::Buy, 64, 1001).unwrap().0, 40);
        assert_eq!(m.take(0, 3, &rules, Side::Buy, 64, 1002).unwrap().0, 20);
        assert_eq!(m.stock(0, &rules, Side::Buy, 1002), Some(0));
        assert_eq!(m.left(0, 1, &rules, Side::Sell, 1002), None);
        // Restocked 60 seconds after the first trade.
        assert_eq!(m.restocks_in(0, 3, &rules, 1010), Some(52));
        assert_eq!(m.left(0, 1, &rules, Side::Buy, 1059), Some(0));
        assert_eq!(m.left(0, 1, &rules, Side::Buy, 1060), Some(40));
        assert_eq!(m.take(0, 1, &rules, Side::Buy, 64, 1060).unwrap().0, 40);
        assert_eq!(m.stock(0, &rules, Side::Buy, 1060), Some(60));
    }

    #[test]
    fn a_failed_trade_leaves_no_trace() {
        let rules = Rules {
            stock: Some(10),
            sell_limit: Some(5),
            dynamic: Some(DYNAMIC),
            ..Rules::default()
        };
        let mut m = market(1);
        for side in [Side::Buy, Side::Sell] {
            let (_, _, ticket) = m.take(0, 7, &rules, side, 5, 0).unwrap();
            m.put_back(ticket);
            assert_eq!(m.left(0, 7, &rules, Side::Buy, 0), Some(10));
            assert_eq!(m.left(0, 7, &rules, Side::Sell, 0), Some(5));
            assert!((m.factor(0, &rules, Side::Buy, 0, 0) - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn demand_moves_prices_within_limits_and_recovers() {
        let rules = Rules {
            dynamic: Some(DYNAMIC),
            ..Rules::default()
        };
        let mut m = market(1);
        let (_, factor, _) = m.take(0, 1, &rules, Side::Buy, 10, 0).unwrap();
        assert!((factor - 1.05).abs() < 1e-12);
        let _ = m.take(0, 1, &rules, Side::Buy, 1000, 0).unwrap();
        assert!((m.factor(0, &rules, Side::Buy, 1, 0) - 1.5).abs() < 1e-12);
        assert!((m.factor(0, &rules, Side::Buy, 0, 50) - 1.25).abs() < 1e-12);
        assert!((m.factor(0, &rules, Side::Buy, 0, 500) - 1.0).abs() < 1e-12);
        let _ = m.take(0, 1, &rules, Side::Sell, 1000, 500).unwrap();
        assert!((m.factor(0, &rules, Side::Sell, 1, 500) - 0.6).abs() < 1e-12);
    }

    #[test]
    fn splitting_or_reversing_trades_never_earns_money() {
        let rules = Rules {
            dynamic: Some(DYNAMIC),
            ..Rules::default()
        };
        // Equal prices are the worst case the catalog allows.
        let mut m = market(1);
        let mut money = 0.0;
        let mut held = 0u32;
        for (i, n) in [3u32, 60, 1, 17, 200, 5, 90].into_iter().enumerate() {
            let (n, f, _) = m.take(0, 1, &rules, Side::Buy, n, 0).unwrap();
            money -= f * f64::from(n);
            held += n;
            let out = if i % 2 == 0 { held / 2 } else { held };
            if out > 0 {
                let (n, f, _) = m.take(0, 1, &rules, Side::Sell, out, 0).unwrap();
                money += f * f64::from(n);
                held -= n;
            }
        }
        if held > 0 {
            let (n, f, _) = m.take(0, 1, &rules, Side::Sell, held, 0).unwrap();
            money += f * f64::from(n);
        }
        assert!(money <= 1e-9, "{money}");
    }

    #[test]
    fn the_file_round_trips_and_follows_renamed_numbers() {
        let rules = Rules {
            stock: Some(100),
            buy_limit: Some(50),
            restock: 60,
            dynamic: Some(DYNAMIC),
            ..Rules::default()
        };
        let mut m = market(3);
        let _ = m.take(1, 0xabc, &rules, Side::Buy, 8, 1000).unwrap();
        let text = m.save(|_| 60, 1001).unwrap();
        assert!(m.save(|_| 60, 1001).is_none());

        let mut again = Market::default();
        again.renumber(["Blocks.1", "Blocks.9"].iter().map(|s| (*s).to_owned()), 1);
        assert_eq!(again.load(&text), 0);
        assert_eq!(again.left(0, 0xabc, &rules, Side::Buy, 1001), Some(42));
        assert_eq!(again.stock(0, &rules, Side::Buy, 1001), Some(92));
        assert_eq!(
            again.factor(0, &rules, Side::Buy, 1, 1001),
            m.factor(1, &rules, Side::Buy, 1, 1001)
        );
        again.renumber(["Blocks.9", "Blocks.1"].iter().map(|s| (*s).to_owned()), 1);
        assert_eq!(again.left(1, 0xabc, &rules, Side::Buy, 1001), Some(42));
        assert_eq!(again.left(0, 0xabc, &rules, Side::Buy, 1001), Some(50));
        assert_eq!(again.load("item\tx\nplayer\t\n"), 2);
    }

    #[test]
    fn old_counts_are_forgotten_when_saving() {
        let rules = Rules {
            buy_limit: Some(5),
            restock: 10,
            ..Rules::default()
        };
        let mut m = market(1);
        let _ = m.take(0, 1, &rules, Side::Buy, 5, 0).unwrap();
        let _ = m.take(0, 2, &rules, Side::Buy, 5, 9).unwrap();
        let text = m.save(|_| 10, 12).unwrap();
        assert_eq!(text.matches("player\t").count(), 1);
        assert_eq!(m.players.len(), 1);
    }
}
