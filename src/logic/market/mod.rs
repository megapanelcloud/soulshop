//! What the shop remembers between trades: stock, limits per player and demand. Nothing here
//! ticks: a restock or a recovering price is worked out from the clock when somebody looks.

use std::collections::{HashMap, HashSet};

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

mod file;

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
    /// belongs to items that are not in it is kept behind them: a broken file or a section
    /// that is switched off for a while must not give stock and limits back.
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
        let counted: HashSet<u32> = self.players.keys().map(|&(_, i)| i).collect();
        let mut rest: Vec<(u32, Entry)> = old
            .into_values()
            .filter(|(i, e)| !e.count.is_empty() || e.demand != 0.0 || counted.contains(i))
            .collect();
        rest.sort_by_key(|&(i, _)| i);
        for (i, entry) in rest {
            if let Ok(new) = u32::try_from(self.entries.len()) {
                moved.insert(i, new);
                self.entries.push(entry);
            }
        }
        self.players = std::mem::take(&mut self.players)
            .into_iter()
            .filter_map(|((player, i), count)| Some(((player, *moved.get(&i)?), count)))
            .collect();
    }

    /// Forgets the counts and the demand of an item that was deleted.
    pub fn forget(&mut self, key: &str) {
        let Some((i, entry)) = (0u32..)
            .zip(&mut self.entries)
            .find(|(_, e)| &*e.key == key)
        else {
            return;
        };
        *entry = Entry {
            key: std::mem::take(&mut entry.key),
            ..Entry::default()
        };
        self.players.retain(|&(_, item), _| item != i);
        self.dirty = true;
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

    #[test]
    fn counts_outlive_a_reload_without_their_item() {
        let rules = Rules {
            stock: Some(10),
            buy_limit: Some(10),
            ..Rules::default()
        };
        let mut m = market(2);
        let _ = m.take(1, 7, &rules, Side::Buy, 10, 0).unwrap();
        // The section is broken for one reload, and the server restarts meanwhile.
        m.renumber(["Blocks.0".to_owned()].into_iter(), 1);
        let text = m.save(|_| 0, 1).unwrap();
        let mut again = Market::default();
        assert_eq!(again.load(&text), 0);
        again.renumber(["Blocks.0", "Blocks.1"].iter().map(|s| (*s).to_owned()), 2);
        assert_eq!(again.left(1, 7, &rules, Side::Buy, 2), Some(0));
        assert_eq!(again.stock(1, &rules, Side::Buy, 2), Some(0));
        again.forget("Blocks.1");
        assert_eq!(again.left(1, 7, &rules, Side::Buy, 2), Some(10));
    }
}
