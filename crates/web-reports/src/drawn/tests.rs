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
