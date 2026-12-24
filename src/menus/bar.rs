//! The buttons of a screen's last row. Drawing and clicking ask the same question, so they
//! cannot disagree.

use crate::config::Knob;

/// The buttons a row may have, in the order in which one wins a column two share.
pub const ORDER: [Knob; 5] = [
    Knob::Previous,
    Knob::Back,
    Knob::Close,
    Knob::Balance,
    Knob::Next,
];

/// Which of them a screen has.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bar {
    pub previous: bool,
    pub back: bool,
    pub balance: bool,
    pub next: bool,
}

impl Bar {
    /// Below page `page` of `pages`, counted from 0.
    pub fn paged(page: u16, pages: u16, balance: bool) -> Bar {
        Bar {
            previous: page > 0,
            back: true,
            balance,
            next: page + 1 < pages,
        }
    }

    /// The buy and sell screens.
    pub const TRADE: Bar = Bar {
        previous: false,
        back: true,
        balance: true,
        next: false,
    };

    pub fn has(self, knob: Knob) -> bool {
        match knob {
            Knob::Previous => self.previous,
            Knob::Back => self.back,
            Knob::Close => true,
            Knob::Balance => self.balance,
            Knob::Next => self.next,
            _ => false,
        }
    }

    /// The button in this column, given where each button sits.
    pub fn at(self, column: u8, slot_of: impl Fn(Knob) -> Option<u8>) -> Option<Knob> {
        ORDER
            .into_iter()
            .find(|&knob| self.has(knob) && slot_of(knob) == Some(column))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(knob: Knob) -> Option<u8> {
        match knob {
            Knob::Previous => Some(0),
            Knob::Back => Some(3),
            Knob::Close => Some(4),
            Knob::Balance => Some(5),
            Knob::Next => Some(8),
            _ => None,
        }
    }

    #[test]
    fn a_column_holds_only_what_the_screen_has() {
        let first = Bar::paged(0, 2, true);
        assert_eq!(first.at(0, places), None);
        assert_eq!(first.at(8, places), Some(Knob::Next));
        assert_eq!(first.at(4, places), Some(Knob::Close));
        let last = Bar::paged(1, 2, false);
        assert_eq!(last.at(0, places), Some(Knob::Previous));
        assert_eq!(last.at(8, places), None);
        assert_eq!(last.at(5, places), None);
        assert_eq!(Bar::TRADE.at(3, places), Some(Knob::Back));
    }

    #[test]
    fn a_shared_column_goes_to_the_first_button_there_is() {
        let both = |knob| matches!(knob, Knob::Previous | Knob::Close).then_some(0);
        assert_eq!(Bar::paged(0, 1, false).at(0, both), Some(Knob::Close));
        assert_eq!(Bar::paged(1, 2, false).at(0, both), Some(Knob::Previous));
    }
}
