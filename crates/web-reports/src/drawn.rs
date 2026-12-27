//! Numbers as a line and as bars. The number itself always stands beside them, so a page reads the same without them.

use maud::{Html, html};
use openrunic_i18n::{Message, message};

/// How wide a line is, and how high. Its ends keep two away from the edge, so that the stroke is not cut off.
const WIDTH: usize = 96;
const HEIGHT: usize = 32;
const EDGE: usize = 2;

/// A line through some numbers, the oldest first. It shows a direction and nothing else, so it has no axes, and only
/// whoever sees it is told that it is there. There is none through less than two.
pub(crate) fn line(values: &[usize]) -> Html {
    let (Some(least), Some(most)) = (values.iter().min(), values.iter().max()) else {
        return Html::default();
    };
    if values.len() < 2 {
        return Html::default();
    }
    // All of them are the same: a straight line, and not a division by nothing.
    let span = (most - least).max(1);
    let last = values.len() - 1;
    // Everything is counted in tenths, so that a long line has no steps in it.
    let points = values.iter().enumerate().map(|(place, value)| {
        let across = WIDTH * 10 * place / last;
        let up = (HEIGHT - 2 * EDGE) * 10 * (value - least) / span;
        let down = (HEIGHT - EDGE) * 10 - up;
        format!(
            "{}.{},{}.{}",
            across / 10,
            across % 10,
            down / 10,
            down % 10
        )
    });
    let points: Vec<_> = points.collect();
    html! {
        svg class="or-sparkline" width=(WIDTH) height=(HEIGHT) viewBox={ "0 0 " (WIDTH) " " (HEIGHT) }
            aria-hidden="true" focusable="false" {
            polyline points=(points.join(" ")) fill="none" stroke-width="1.75" stroke-linejoin="round" {}
        }
    }
}

/// Which way a line goes, from its first number to its last.
pub(crate) fn trend(values: &[usize]) -> Message {
    match values.first().cmp(&values.last()) {
        std::cmp::Ordering::Less => message!("reports.trend.rising"),
        std::cmp::Ordering::Greater => message!("reports.trend.falling"),
        std::cmp::Ordering::Equal => message!("reports.trend.steady"),
    }
}

/// One of several numbers that are compared.
#[derive(Default)]
pub(crate) struct Bar {
    /// What it is the number of.
    pub label: &'static str,
    /// The number. The longest bar is the one with the largest.
    pub value: i64,
    /// The number as somebody reads it.
    pub words: String,
    /// More about it, below the bar.
    pub detail: String,
    /// Whether somebody has to do something about it. `detail` says so as well.
    pub is_urgent: bool,
}

/// Several numbers below each other. `label` is what a screen reader calls the list.
pub(crate) fn bars(label: &str, bars: &[Bar]) -> Html {
    let longest = bars.iter().map(|bar| bar.value).max().unwrap_or_default();
    let width = |value: i64| {
        // A number that is small beside the others is still there, so its bar can be seen.
        let part = (value.max(0) * 1000 / longest.max(1)).max(10);
        format!("{}.{}%", part / 10, part % 10)
    };
    html! {
        ul class="or-meter" aria-label=(label) {
            @for bar in bars {
                li class={ "or-meter__row" @if bar.is_urgent { " or-meter__row--urgent" } } {
                    span class="or-small or-meter__label" { (bar.label) }
                    " "
                    svg class="or-meter__track" aria-hidden="true" focusable="false" {
                        rect class="or-meter__fill" height="100%" rx="4" width=(width(bar.value)) {}
                    }
                    span class="or-meter__value or-mono" { (bar.words) }
                    @if !bar.detail.is_empty() {
                        " "
                        span class="or-caption or-meter__detail" { (bar.detail) }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use openrunic_i18n::Language;

    use super::*;

    /// Where the points of a line are.
    fn points(values: &[usize]) -> String {
        let drawn = line(values).into_string();
        let (_, points) = drawn.split_once("points=\"").unwrap();
        points.split_once('"').unwrap().0.to_owned()
    }

    #[test]
    fn there_is_no_line_through_less_than_two_numbers() {
        assert_eq!(line(&[]).into_string(), "");
        assert_eq!(line(&[5]).into_string(), "");
    }

    #[test]
    fn a_line_has_a_point_for_every_number_and_rises_with_them() {
        assert_eq!(points(&[0, 5, 10]), "0.0,30.0 48.0,16.0 96.0,2.0");
        assert_eq!(points(&[10, 7, 0]), "0.0,2.0 48.0,10.4 96.0,30.0");
        assert_eq!(
            points(&[3, 4, 3, 4]),
            "0.0,30.0 32.0,2.0 64.0,30.0 96.0,2.0"
        );
    }

    #[test]
    fn numbers_that_are_all_the_same_are_a_straight_line() {
        assert_eq!(points(&[7, 7, 7]), "0.0,30.0 48.0,30.0 96.0,30.0");
    }

    #[test]
    fn nobody_is_read_a_line_or_comes_to_it_with_the_keyboard() {
        let drawn = line(&[1, 2]).into_string();
        assert!(drawn.contains(r#"aria-hidden="true""#), "{drawn}");
        assert!(drawn.contains(r#"focusable="false""#), "{drawn}");
        assert!(drawn.contains(r#"viewBox="0 0 96 32""#), "{drawn}");
    }

    #[test]
    fn a_trend_goes_from_the_first_number_to_the_last() {
        for (values, expected) in [
            (vec![1, 9, 2], "rising"),
            (vec![2, 0, 1], "falling"),
            (vec![4, 0, 4], "steady"),
            (Vec::new(), "steady"),
        ] {
            assert_eq!(Language::En.text(trend(&values)), expected, "{values:?}");
        }
    }

    #[test]
    fn a_bar_is_as_long_as_its_number_beside_the_longest() {
        let widths = |values: &[i64]| {
            let all = values.iter().map(|value| Bar {
                value: *value,
                ..Bar::default()
            });
            let drawn = bars("Bars", &all.collect::<Vec<_>>()).into_string();
            let widths = drawn.split(" width=\"").skip(1);
            let widths = widths.map(|rest| rest.split('"').next().unwrap().to_owned());
            widths.collect::<Vec<_>>()
        };
        assert_eq!(widths(&[8, 4, 1]), ["100.0%", "50.0%", "12.5%"]);
        // The smallest one can still be seen, and nobody owes less than nothing in a drawing.
        assert_eq!(
            widths(&[1000, 1, 0, -50]),
            ["100.0%", "1.0%", "1.0%", "1.0%"]
        );
        assert_eq!(widths(&[0, 0]), ["1.0%", "1.0%"]);
    }
}
