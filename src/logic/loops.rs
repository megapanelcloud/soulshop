//! Whether a change of prices lets players earn money by buying and selling in a circle.
//!
//! An offer is an exchange between two goods: a currency and an item. A currency that is an
//! item is the same good as that item, so that a circle through a shop that trades in emeralds
//! is seen too.

use std::collections::HashMap;

use super::price::{self, Rates};

/// The longest circle looked for.
const STEPS: usize = 6;

/// What moves the price of one offer, from the file and `config.toml`.
#[derive(Clone, Copy, Debug)]
pub struct Terms {
    /// 0: not for sale.
    pub buy: f64,
    /// 0: not bought.
    pub sell: f64,
    /// The best discount (percent) and multiplier of any group.
    pub rates: Rates,
    /// `never-sell-above-buy`.
    pub capped: bool,
    /// How far dynamic pricing raises and lowers both prices, as a part of them.
    pub rise: f64,
    pub fall: f64,
}

/// One offer between two goods, at the best prices a player can get: `buy` is the least that
/// is paid for one, `sell` the most that is received. 0: not for that side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub item: u32,
    pub currency: u32,
    pub buy: f64,
    pub sell: f64,
}

/// The least a player can pay and the most they can get for one.
pub fn worst(t: Terms) -> (f64, f64) {
    let unit = price::unit(t.buy, t.sell, t.rates, t.capped);
    (unit.buy * (1.0 - t.fall), unit.sell * (1.0 + t.rise))
}

/// Whether the new prices can only make it harder to earn: buying costs no less than before
/// and selling pays no more. 0 is "not at all".
pub fn narrows(old: (f64, f64), new: (f64, f64)) -> bool {
    let buy = new.0 <= 0.0 || (old.0 > 0.0 && new.0 >= old.0);
    buy && new.1.max(0.0) <= old.1.max(0.0)
}

/// Whether one offer pays more than it asks. `never-sell-above-buy` hides that from players
/// while it is on, so the prices of an offer are compared as the file has them too.
pub fn pays_more(buy: f64, sell: f64) -> bool {
    buy > 0.0 && sell > buy
}

/// How many of `to` one of `from` can be turned into, in at most `STEPS` trades that do not
/// come back to `from` and end at `to`; 0 when there is no way.
fn most(edges: &[(u32, u32, f64)], from: u32, to: u32) -> f64 {
    let mut best = HashMap::from([(from, 1.0)]);
    for _ in 0..STEPS {
        let mut next: HashMap<u32, f64> = best.clone();
        for &(a, b, rate) in edges {
            if b == from || a == to {
                continue;
            }
            if let Some(&have) = best.get(&a) {
                let got = have * rate;
                let old = next.entry(b).or_insert(0.0);
                *old = old.max(got);
            }
        }
        best = next;
    }
    best.get(&to).copied().unwrap_or(0.0)
}

/// Whether trading the offer `changed` can be one step of a circle that ends with more than it
/// started with.
pub fn earns(offers: &[Offer], changed: usize) -> bool {
    let Some(offer) = offers.get(changed) else {
        return false;
    };
    // Rounding errors of prices such as 0.1 * 3 are no earnings.
    let more = |got: f64, paid: f64| got > paid * (1.0 + 1e-9);
    if offer.item == offer.currency {
        // Buying the currency with itself.
        return (offer.buy > 0.0 && more(1.0, offer.buy)) || more(offer.sell, 1.0);
    }
    let edges: Vec<(u32, u32, f64)> = offers
        .iter()
        .flat_map(|o| {
            let buy = (o.buy > 0.0).then(|| (o.currency, o.item, 1.0 / o.buy));
            let sell = (o.sell > 0.0).then_some((o.item, o.currency, o.sell));
            [buy, sell]
        })
        .flatten()
        .collect();
    // Bought at `buy`, the item is turned back into the currency; or the other way round.
    (offer.buy > 0.0 && more(most(&edges, offer.item, offer.currency), offer.buy))
        || (offer.sell > 0.0 && more(most(&edges, offer.currency, offer.item) * offer.sell, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONEY: u32 = 0;
    const EMERALD: u32 = 1;
    const DIRT: u32 = 2;
    const STONE: u32 = 3;

    fn offer(item: u32, currency: u32, buy: f64, sell: f64) -> Offer {
        Offer {
            item,
            currency,
            buy,
            sell,
        }
    }

    #[test]
    fn an_offer_must_not_pay_more_than_it_asks() {
        assert!(pays_more(1.0, 9999.0));
        assert!(!pays_more(1.0, 1.0));
        // Not for sale: any sell price.
        assert!(!pays_more(0.0, 9999.0));
    }

    #[test]
    fn selling_above_buying_is_a_circle() {
        assert!(earns(&[offer(DIRT, MONEY, 5.0, 6.0)], 0));
        assert!(!earns(&[offer(DIRT, MONEY, 5.0, 5.0)], 0));
        assert!(!earns(&[offer(DIRT, MONEY, 0.0, 6.0)], 0));
    }

    #[test]
    fn a_second_offer_of_the_item_counts() {
        let offers = [
            offer(DIRT, MONEY, 10.0, 1.0),
            offer(DIRT, MONEY, 0.0, 12.0),
            offer(STONE, MONEY, 1.0, 0.5),
        ];
        assert!(earns(&offers, 0));
        assert!(earns(&offers, 1));
        assert!(
            !earns(&offers, 2),
            "an unrelated circle does not stop other items"
        );
    }

    #[test]
    fn a_circle_through_an_item_currency_counts() {
        // An emerald costs 1; 1 emerald buys a stone that sells for 3.
        let offers = [
            offer(EMERALD, MONEY, 1.0, 0.0),
            offer(STONE, EMERALD, 1.0, 0.0),
            offer(STONE, MONEY, 0.0, 3.0),
        ];
        assert!((0..3).all(|i| earns(&offers, i)));
        let fair = [
            offer(EMERALD, MONEY, 3.0, 0.0),
            offer(STONE, EMERALD, 1.0, 0.0),
            offer(STONE, MONEY, 0.0, 3.0),
        ];
        assert!((0..3).all(|i| !earns(&fair, i)));
        assert!(earns(&[offer(EMERALD, EMERALD, 0.5, 0.0)], 0));
        assert!(!earns(&[offer(EMERALD, EMERALD, 1.0, 1.0)], 0));
    }

    #[test]
    fn discounts_multipliers_and_demand_count() {
        let terms = Terms {
            buy: 10.0,
            sell: 6.0,
            rates: Rates::new(20.0, 2.0),
            capped: true,
            rise: 0.0,
            fall: 0.0,
        };
        // Capped: nobody gets more than they pay.
        assert_eq!(worst(terms), (8.0, 8.0));
        let open = Terms {
            capped: false,
            ..terms
        };
        assert_eq!(worst(open), (8.0, 12.0));
        let moving = Terms {
            rates: Rates::NONE,
            rise: 0.5,
            fall: 0.5,
            ..terms
        };
        assert_eq!(worst(moving), (5.0, 9.0));
    }

    #[test]
    fn only_a_harder_price_is_a_narrowing() {
        let old = (10.0, 4.0);
        assert!(narrows(old, (10.0, 4.0)));
        assert!(narrows(old, (11.0, 3.0)));
        assert!(narrows(old, (0.0, 0.0)));
        assert!(!narrows(old, (9.0, 4.0)));
        assert!(!narrows(old, (10.0, 5.0)));
        // Not for sale before: any price opens buying.
        assert!(!narrows((0.0, 4.0), (100.0, 4.0)));
    }
}
