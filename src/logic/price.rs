//! Money arithmetic: what a trade costs, always rounded in the shop's favour.

/// Prices above this are refused: beyond it an `f64` no longer holds cents exactly.
pub const MAX_MONEY: f64 = 1e13;

/// A player's discount and sell multiplier in one section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    /// The part of the buy price the player pays, 0 to 1.
    pub buy: f64,
    /// What the sell price is multiplied with.
    pub sell: f64,
}

impl Rates {
    pub const NONE: Rates = Rates {
        buy: 1.0,
        sell: 1.0,
    };

    /// From a discount in percent and a multiplier.
    pub fn new(discount: f64, multiplier: f64) -> Rates {
        Rates {
            buy: 1.0 - discount.clamp(0.0, 100.0) / 100.0,
            sell: multiplier.clamp(0.0, 1000.0),
        }
    }

    pub fn discount(self) -> f64 {
        (1.0 - self.buy) * 100.0
    }
}

/// The prices of one item for one player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    /// 0: not for sale.
    pub buy: f64,
    /// 0: the shop does not take it.
    pub sell: f64,
}

/// The prices of an item with a player's rates; with `capped`, selling never pays more than
/// buying costs, however high the multiplier is.
pub fn unit(buy: f64, sell: f64, rates: Rates, capped: bool) -> Unit {
    let mine = buy * rates.buy;
    let mut pays = sell * rates.sell;
    // A free item (100 % discount) may not be sold back either.
    if capped && buy > 0.0 {
        pays = pays.min(mine);
    }
    Unit {
        buy: mine,
        sell: pays,
    }
}

/// `amount` rounded up to `digits` decimals (what a player pays).
pub fn up(amount: f64, digits: Option<u32>) -> f64 {
    round(amount, digits, f64::ceil, -1.0)
}

/// `amount` rounded down to `digits` decimals (what a player gets).
pub fn down(amount: f64, digits: Option<u32>) -> f64 {
    round(amount, digits, f64::floor, 1.0)
}

fn round(amount: f64, digits: Option<u32>, to: fn(f64) -> f64, slack: f64) -> f64 {
    let Some(digits) = digits else {
        return amount;
    };
    let scale = 10f64.powi(i32::try_from(digits.min(8)).unwrap_or(2));
    let scaled = amount * scale;
    // 0.1 + 0.2 is a hair above 0.3: that hair is not a cent.
    let slack = slack * (scaled.abs() * 1e-12 + 1e-7);
    (to(scaled + slack) / scale).max(0.0)
}

/// A number for players: grouped thousands, at least two decimals when it has any.
pub fn number(amount: f64) -> String {
    let text = format!("{amount:.4}");
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let (sign, whole) = whole
        .strip_prefix('-')
        .map_or(("", whole), |rest| ("-", rest));
    let mut out = String::with_capacity(text.len() + 4);
    out.push_str(sign);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let fraction = fraction.trim_end_matches('0');
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(fraction);
        if fraction.len() == 1 {
            out.push('0');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buying_rounds_up_and_selling_down() {
        assert_eq!(up(0.101, Some(2)), 0.11);
        assert_eq!(down(0.109, Some(2)), 0.10);
        assert_eq!(up(3.0, Some(0)), 3.0);
        assert_eq!(up(2.1, Some(0)), 3.0);
        assert_eq!(down(2.9, Some(0)), 2.0);
        assert_eq!(up(0.123, None), 0.123);
    }

    #[test]
    fn float_noise_is_not_a_cent() {
        assert_eq!(up(0.1 + 0.2, Some(2)), 0.3);
        assert_eq!(down(0.07 * 100.0, Some(2)), 7.0);
        assert_eq!(down(0.29 * 100.0, Some(2)), 29.0);
        assert_eq!(up(1.1 * 64.0, Some(2)), 70.4);
        for cents in 1..2000u32 {
            let price = f64::from(cents) / 100.0;
            for n in [1u32, 3, 7, 64, 2304] {
                let exact = f64::from(cents * n) / 100.0;
                assert_eq!(up(price * f64::from(n), Some(2)), exact);
                assert_eq!(down(price * f64::from(n), Some(2)), exact);
            }
        }
    }

    #[test]
    fn a_multiplier_never_beats_the_buy_price() {
        let rates = Rates::new(50.0, 3.0);
        let capped = unit(10.0, 4.0, rates, true);
        assert_eq!((capped.buy, capped.sell), (5.0, 5.0));
        let open = unit(10.0, 4.0, rates, false);
        assert_eq!(open.sell, 12.0);
        // Items the shop does not sell have no such limit.
        assert_eq!(unit(0.0, 4.0, rates, true).sell, 12.0);
        assert_eq!(unit(10.0, 4.0, Rates::new(100.0, 1.0), true).sell, 0.0);
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!(number(1_234_567.5), "1,234,567.50");
        assert_eq!(number(999.0), "999");
        assert_eq!(number(0.125), "0.125");
        assert_eq!(number(-1234.0), "-1,234");
    }
}
