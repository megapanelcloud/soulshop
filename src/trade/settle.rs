//! The second half of a sale: the payment for what was taken.

use soulshale_plugin::Result;
use soulshale_plugin::abi::inventories::SlotContent;

use super::deal::Deal;
use super::take::{Sale, Selling, Sold, Trouble};
use crate::config::Msg;
use crate::currency::{Currency, Kind, Paid};
use crate::logic::market::Side;
use crate::logic::markup::uuid_text;

/// The sales of one currency.
struct Payment<'a> {
    currency: &'a Currency,
    total: f64,
    sales: Vec<Sale<'a>>,
}

/// One payment per currency. Money comes first: only that can be refused, and items paid out
/// may land in a sold item's slot.
fn payments(mut sales: Vec<Sale<'_>>) -> Vec<Payment<'_>> {
    sales.sort_by_key(|s| match s.section.currency.kind {
        Kind::Economy(_) => 0,
        Kind::Levels => 1,
        Kind::Item(..) => 2,
    });
    let mut out = Vec::new();
    while let Some(first) = sales.first() {
        let currency = &first.section.currency;
        let (now, later): (Vec<_>, Vec<_>) = sales
            .into_iter()
            .partition(|s| s.section.currency == *currency);
        sales = later;
        let total = currency.yields(now.iter().map(|s| s.price).sum());
        out.push(Payment {
            currency,
            total,
            sales: now,
        });
    }
    out
}

impl Selling<'_> {
    /// Gives the items of sales that are not paid for back to their slots.
    fn unsell(&self, before: &[SlotContent], sales: &[Sale<'_>]) {
        let slots = sales.iter().fold(0, |all, s| all | s.slots);
        sales.iter().for_each(|s| self.put_back(s.ticket));
        let catalog = self.catalog;
        if let Err(e) = self
            .from
            .write(self.ctx, before, slots, |id| catalog.key(id))
        {
            for s in sales {
                soulshale_plugin::error!(
                    "{} lost {}x {}.{}: neither paid nor given back: {e}",
                    uuid_text(self.player.to_u128()),
                    s.n,
                    s.section.name,
                    s.item.path
                );
            }
        }
    }

    /// Why a payment is not even tried.
    fn hopeless(&self, payment: &Payment<'_>) -> Result<Option<Msg>> {
        // Rounded down to nothing: the items would be gone for free.
        if payment.total <= 0.0 {
            return Ok(Some(Msg::TooLittle));
        }
        let carries = payment
            .currency
            .carries(self.ctx, self.player, payment.total)?;
        Ok((!carries).then_some(Msg::TooMuch))
    }
}

/// Pays for the sales whose items are taken. Items of a payment that fails go back to their
/// slots.
pub fn settle(
    selling: &Selling<'_>,
    before: &[SlotContent],
    sales: Vec<Sale<'_>>,
    sold: &mut Sold,
) -> Result<()> {
    let mut totals: Vec<String> = Vec::new();
    // What cannot be paid goes back before anything is paid into the slots.
    let mut due = Vec::new();
    for payment in payments(sales) {
        match selling.hopeless(&payment) {
            Ok(None) => due.push(payment),
            Ok(Some(message)) => {
                selling.unsell(before, &payment.sales);
                sold.why = Some(Trouble::Message(message));
            }
            Err(e) => {
                soulshale_plugin::error!("a payment cannot be checked: {e}");
                selling.unsell(before, &payment.sales);
                sold.why = Some(Trouble::Message(Msg::Failed));
            }
        }
    }
    let catalog = selling.catalog;
    for payment in due {
        let Payment {
            currency,
            total,
            sales,
        } = payment;
        let paid = currency.pay(selling.ctx, selling.player, total);
        if !matches!(paid, Ok(Paid::Done)) {
            selling.unsell(before, &sales);
            sold.why = Some(match paid {
                Ok(why) => Trouble::Unpaid(why),
                Err(e) => {
                    let player = uuid_text(selling.player.to_u128());
                    soulshale_plugin::error!("{player} cannot be paid: {e}");
                    Trouble::Message(Msg::Failed)
                }
            });
            continue;
        }
        let words = catalog.words(selling.player);
        totals.push(currency.text(total, &catalog.settings, words));
        for s in &sales {
            Deal {
                player: selling.player,
                side: Side::Sell,
                section: s.section,
                item: s.item,
                amount: s.n,
                price: s.price,
            }
            .finish(selling.core, catalog);
            sold.lines.push((s.index, s.n));
        }
    }
    sold.total = totals.join(", ");
    Ok(())
}
