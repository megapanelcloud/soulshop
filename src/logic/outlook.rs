//! What a confirm button says about the trade it would make. Only to show: the trade itself
//! checks everything again.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outlook {
    Ready,
    /// Only so many would be traded.
    Only(u32),
    /// A limit or the stock is used up.
    SoldOut,
    NoRoom,
    NothingHeld,
    TooPoor,
}

/// Buying `amount` with room for `room` items and `left` of them to be had; `affordable` says
/// whether the player can pay for a number of them.
pub fn buying(
    amount: u32,
    room: u32,
    left: Option<u32>,
    affordable: impl Fn(u32) -> bool,
) -> Outlook {
    if left == Some(0) {
        return Outlook::SoldOut;
    }
    if room == 0 {
        return Outlook::NoRoom;
    }
    let n = amount.min(room).min(left.unwrap_or(u32::MAX));
    if !affordable(n) {
        Outlook::TooPoor
    } else if n < amount {
        Outlook::Only(n)
    } else {
        Outlook::Ready
    }
}

/// Selling `amount` when at most `most` can be sold now and `left` of the limit remain.
pub fn selling(amount: u32, most: u32, left: Option<u32>) -> Outlook {
    match most {
        0 if left == Some(0) => Outlook::SoldOut,
        0 => Outlook::NothingHeld,
        n if n < amount => Outlook::Only(n),
        _ => Outlook::Ready,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_purchase_says_what_stops_it() {
        let rich = |_| true;
        assert_eq!(buying(64, 2304, None, rich), Outlook::Ready);
        assert_eq!(buying(64, 0, None, rich), Outlook::NoRoom);
        assert_eq!(buying(64, 10, None, rich), Outlook::Only(10));
        assert_eq!(buying(64, 100, Some(3), rich), Outlook::Only(3));
        assert_eq!(buying(64, 0, Some(0), rich), Outlook::SoldOut);
        assert_eq!(buying(64, 100, None, |n| n < 64), Outlook::TooPoor);
        // What fits is what is paid for.
        assert_eq!(buying(64, 10, None, |n| n <= 10), Outlook::Only(10));
    }

    #[test]
    fn a_sale_says_what_stops_it() {
        assert_eq!(selling(16, 20, None), Outlook::Ready);
        assert_eq!(selling(16, 5, None), Outlook::Only(5));
        assert_eq!(selling(16, 0, None), Outlook::NothingHeld);
        assert_eq!(selling(16, 0, Some(0)), Outlook::SoldOut);
    }
}
