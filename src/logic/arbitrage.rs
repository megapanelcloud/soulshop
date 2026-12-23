//! Offers that pay for an item more than another offer asks for it.

use std::collections::HashMap;
use std::hash::Hash;

/// One offer of a plain item.
pub struct Offer<K, T> {
    pub item: u32,
    pub currency: K,
    /// 0: not for sale.
    pub buy: f64,
    /// 0: not bought.
    pub sell: f64,
    pub data: T,
}

/// The cheapest offer to buy from and the best one to sell to, for every item and currency
/// where buying at the one and selling at the other earns money.
pub fn loops<K: Hash + Eq, T: Copy>(offers: impl Iterator<Item = Offer<K, T>>) -> Vec<(T, T)> {
    type Best<T> = (Option<(f64, T)>, Option<(f64, T)>);
    let mut best: HashMap<(u32, K), Best<T>> = HashMap::new();
    for o in offers {
        let (cheap, dear) = best.entry((o.item, o.currency)).or_default();
        if o.buy > 0.0 && cheap.is_none_or(|(buy, _)| o.buy < buy) {
            *cheap = Some((o.buy, o.data));
        }
        if o.sell > 0.0 && dear.is_none_or(|(sell, _)| o.sell > sell) {
            *dear = Some((o.sell, o.data));
        }
    }
    best.into_values()
        .filter_map(|pair| match pair {
            (Some((buy, cheap)), Some((sell, dear))) if sell > buy => Some((cheap, dear)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_offer_that_pays_more_is_found() {
        let offer = |item, currency, buy, sell, data| Offer {
            item,
            currency,
            buy,
            sell,
            data,
        };
        let found = loops(
            [
                offer(1, "money", 1.0, 0.5, "a"),
                offer(1, "money", 0.0, 2.0, "b"),
                offer(1, "levels", 0.0, 9.0, "c"),
                offer(2, "money", 3.0, 3.0, "d"),
            ]
            .into_iter(),
        );
        assert_eq!(found, [("a", "b")]);
    }
}
