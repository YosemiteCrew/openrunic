//! Facts, days, times and amounts, the way a patient reads them.
//!
//! The staff read the same day a hundred times and want it short. A patient reads it once, and it has to be plain which
//! day is meant and who owes whom.

use jiff::tz::Offset;
use maud::{Html, html};
use openrunic_api_portal::statements::Money;
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;

/// Facts, each below its name or beside it.
pub(crate) fn facts(facts: &[(&str, Html)]) -> Html {
    html! {
        dl class="portal-data-list" {
            @for (name, value) in facts {
                div class="portal-data-list__row" {
                    dt class="portal-data-list__term" { (name) }
                    dd class="portal-data-list__value" { (value) }
                }
            }
        }
    }
}

/// "September 3, 2026".
pub(crate) fn day(t: Language, at: Instant) -> String {
    t.long_date(Offset::UTC.to_datetime(*at).date())
}

/// "Thursday, September 3, 2026 at 09:30".
pub(crate) fn moment(t: Language, at: Instant) -> String {
    let at = Offset::UTC.to_datetime(*at);
    say!(
        t,
        "portal.dateTime",
        date = t.long_date_with_weekday(at.date()),
        time = t.time(at.time())
    )
}

/// "20 minutes", "1 hour", or "1 hour 30 minutes".
pub(crate) fn duration(t: Language, minutes: i32) -> String {
    let hours = |count| counted!(t, "portal.duration.hour", "portal.duration.hours", count);
    let rest = |count| {
        counted!(
            t,
            "portal.duration.minute",
            "portal.duration.minutes",
            count
        )
    };
    match (minutes / 60, minutes % 60) {
        (0, _) => rest(minutes),
        (whole, 0) => hours(whole),
        (whole, left) => say!(
            t,
            "portal.duration.hoursAndMinutes",
            hours = hours(whole),
            minutes = rest(left)
        ),
    }
}

/// An amount with its currency, such as "$38.00".
///
/// Below zero the practice owes it to the patient. The word beside it says so, because a minus is easily overlooked.
pub(crate) fn amount(t: Language, money: &Money) -> Html {
    figure(
        t,
        money,
        t.money(money.amount_minor.unsigned_abs(), &money.currency),
    )
}

/// The same with the code of the currency, "$38.00 USD", where the amount stands by itself: a dollar is not the same
/// everywhere.
pub(crate) fn amount_with_code(t: Language, money: &Money) -> Html {
    figure(t, money, amount_in_words(t, money))
}

/// The same for a sentence, which says itself whose money it is.
pub(crate) fn amount_in_words(t: Language, money: &Money) -> String {
    let amount = t.money(money.amount_minor.unsigned_abs(), &money.currency);
    format!("{amount} {}", money.currency)
}

fn figure(t: Language, money: &Money, amount: String) -> Html {
    html! {
        span class="portal-money" {
            span class="portal-money__figure" { (amount) }
            @if money.amount_minor < 0 {
                " " span class="portal-money__credit" { (say!(t, "portal.money.credit")) }
            }
        }
    }
}
