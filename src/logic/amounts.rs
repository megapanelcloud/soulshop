//! Numbers of items: steps, pages and what fits a purse.

/// Items on a page of search results.
pub const RESULTS: usize = 45;

/// The steps of the amount buttons, the largest first: a stack, a quarter of it, one.
pub fn steps(max_stack: u8) -> [u32; 3] {
    let max = u32::from(max_stack);
    if max < 4 {
        [10, 5, 1]
    } else {
        [max, max / 4, 1]
    }
}

/// The items on a page of results.
pub fn results(found: &[u32], page: u16) -> &[u32] {
    let first = usize::from(page) * RESULTS;
    let rest = found.get(first..).unwrap_or_default();
    rest.get(..RESULTS).unwrap_or(rest)
}

/// Whether a section can have this name: it is part of a file name and of permission nodes.
/// `search` and `others` are nodes of `/shop` itself.
pub fn is_name(name: &str) -> bool {
    !["search", "others"]
        .iter()
        .any(|taken| name.eq_ignore_ascii_case(taken))
        && (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The most of `most` items whose price fits `balance`. The price only grows with the amount.
pub fn affordable(most: u32, balance: f64, price: impl Fn(u32) -> f64) -> u32 {
    let (mut low, mut high) = (0, most);
    while low < high {
        let middle = high - (high - low) / 2;
        if price(middle) <= balance {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_paged() {
        let found: Vec<u32> = (0..100).collect();
        assert_eq!(results(&found, 0).len(), 45);
        assert_eq!(results(&found, 2), (90..100).collect::<Vec<_>>());
        assert!(results(&found, 3).is_empty());
    }

    #[test]
    fn amount_steps_fit_the_stack() {
        assert_eq!(steps(64), [64, 16, 1]);
        assert_eq!(steps(16), [16, 4, 1]);
        assert_eq!(steps(1), [10, 5, 1]);
    }

    #[test]
    fn the_most_that_fits_a_purse_is_found() {
        let price = |n: u32| f64::from(n) * 3.0;
        assert_eq!(affordable(100, 31.0, price), 10);
        assert_eq!(affordable(5, 1000.0, price), 5);
        assert_eq!(affordable(100, 2.0, price), 0);
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        assert!(is_name("Blocks_2-a"));
        // These would take over the permissions of `/shop search` and `/shop <section> <player>`.
        assert!(!is_name("Search") && !is_name("others"));
        for bad in ["", "../x", "a/b", "a.b", "ä", "a b"] {
            assert!(!is_name(bad), "{bad}");
        }
    }
}
