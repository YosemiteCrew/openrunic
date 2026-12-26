//! Dates and times, for the staff and for patients.

use jiff::{
    SignedDuration,
    civil::{Date, Time},
};
use openrunic_i18n::Language::{self, En, Es};

fn day(year: i16, month: i8, day: i8) -> Date {
    Date::constant(year, month, day)
}

/// 08/12 is a day in August or one in December. On a chart nobody may have to guess.
#[test]
fn a_date_for_the_staff_is_in_the_same_order_in_every_language() {
    let date = day(2026, 8, 12);
    let dates = [En, Es].map(|language| language.short_date(date));
    assert_eq!(dates, ["12 Aug 2026", "12 ago 2026"]);
    let dates = [En, Es].map(|language| language.short_date_without_year(date));
    assert_eq!(dates, ["12 Aug", "12 ago"]);
    // A day of one digit stays one digit, and a year is no quantity.
    assert_eq!(En.short_date(day(1903, 1, 2)), "2 Jan 1903");
}

#[test]
fn a_date_for_a_patient_is_written_the_way_their_language_says_it() {
    let date = day(2026, 9, 3);
    let dates = [En, Es].map(|language| language.long_date(date));
    assert_eq!(dates, ["September 3, 2026", "3 de septiembre de 2026"]);
    let dates = [En, Es].map(|language| language.long_date_with_weekday(date));
    let expected = [
        "Thursday, September 3, 2026",
        "jueves, 3 de septiembre de 2026",
    ];
    assert_eq!(dates, expected);
}

#[test]
fn every_month_has_its_own_name() {
    let months = |language: Language| {
        let month = |month| language.short_date_without_year(day(2026, month, 1));
        (1..=12).map(month).collect::<Vec<_>>().join(", ")
    };
    assert_eq!(
        months(En),
        "1 Jan, 1 Feb, 1 Mar, 1 Apr, 1 May, 1 Jun, 1 Jul, 1 Aug, 1 Sep, 1 Oct, 1 Nov, 1 Dec"
    );
    assert_eq!(
        months(Es),
        "1 ene, 1 feb, 1 mar, 1 abr, 1 may, 1 jun, 1 jul, 1 ago, 1 sept, 1 oct, 1 nov, 1 dic"
    );
    let english = "January February March April May June \
                   July August September October November December";
    let spanish = "enero febrero marzo abril mayo junio \
                   julio agosto septiembre octubre noviembre diciembre";
    for (month, (english, spanish)) in (1..).zip(english.split(' ').zip(spanish.split(' '))) {
        let date = day(2026, month, 1);
        assert_eq!(En.long_date(date), format!("{english} 1, 2026"));
        assert_eq!(Es.long_date(date), format!("1 de {spanish} de 2026"));
    }
}

#[test]
fn every_day_of_the_week_has_its_own_name() {
    let monday = day(2026, 8, 10);
    let weekdays = |language: Language| {
        let weekday = |days: i64| {
            let date = monday + SignedDuration::from_hours(24 * days);
            let date = language.long_date_with_weekday(date);
            date.split_once(',').unwrap().0.to_owned()
        };
        (0..7).map(weekday).collect::<Vec<_>>().join(" ")
    };
    let english = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday";
    assert_eq!(weekdays(En), english);
    assert_eq!(
        weekdays(Es),
        "lunes martes miércoles jueves viernes sábado domingo"
    );
}

#[test]
fn a_time_counts_to_24_in_every_language() {
    for (hour, minute, written) in [(0, 0, "00:00"), (9, 5, "09:05"), (14, 30, "14:30")] {
        let time = Time::constant(hour, minute, 59, 0);
        assert_eq!(
            [En, Es].map(|language| language.time(time)),
            [written, written]
        );
    }
}
