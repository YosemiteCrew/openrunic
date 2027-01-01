use crate::plural::holds;

/// Whether a number takes the words for one, as it is written: "1.50" is not "1.5".
fn is_one(rule: &str, number: &str) -> bool {
    let (whole, decimals) = number.split_once('.').unwrap_or((number, ""));
    holds(rule, whole, decimals).unwrap()
}

/// Whoever writes `count == 1` has written a sentence that is broken in half of these languages.
#[test]
fn every_language_has_its_own_idea_of_one() {
    for (language, rule, one, other) in [
        ("English", "i = 1 and v = 0", "1", "0 2 11 21 0.5 1.0 1.5"),
        ("Spanish", "n = 1", "1 1.0 1.00", "0 2 21 0.1 1.5"),
        ("French", "i = 0,1", "0 1 0.5 1.9", "2 10 21 2.0"),
        (
            "Danish",
            "n = 1 or t != 0 and i = 0,1",
            "1 1.0 0.1 1.50",
            "0 2 0.0 2.5",
        ),
        (
            "Russian",
            "v = 0 and i % 10 = 1 and i % 100 != 11",
            "1 21 101",
            "0 5 11 111 1.0 1.5",
        ),
        (
            "Croatian",
            "v = 0 and i % 10 = 1 and i % 100 != 11 or f % 10 = 1 and f % 100 != 11",
            "1 21 0.1 3.21",
            "2 11 0.2 0.11 1.10",
        ),
        (
            "Icelandic",
            "t = 0 and i % 10 = 1 and i % 100 != 11 or t % 10 = 1 and t % 100 != 11",
            "1 21 0.1 1.0 2.10",
            "0 2 11 0.2 0.11 11.0",
        ),
        (
            "Lithuanian",
            "n % 10 = 1 and n % 100 != 11..19",
            "1 21 101 1.0",
            "0 11 19 111 0.1 1.5",
        ),
        ("Punjabi", "n = 0..1", "0 1 1.0", "2 0.5"),
        (
            "Filipino",
            "v = 0 and i = 1,2,3 or v = 0 and i % 10 != 4,6,9 or v != 0 and f % 10 != 4,6,9",
            "0 1 3 5 1.3",
            "4 6 19 0.4",
        ),
        ("Japanese", "never", "", "0 1 2 1.5"),
    ] {
        for number in one.split_whitespace() {
            assert!(is_one(rule, number), "{number} in {language}");
        }
        for number in other.split_whitespace() {
            assert!(!is_one(rule, number), "{number} in {language}");
        }
    }
}

#[test]
fn what_is_no_rule_is_refused_whatever_the_number() {
    for rule in [
        "",
        "one",
        "n",
        "n = ",
        "n = one",
        "n == 1",
        "n=1",
        "N = 1",
        "e = 1",
        "n is 1",
        "n % ten = 1",
        "n = 1..",
        "n = -1",
        "Never",
        // The first part is clear already, and the mistake after it is still one.
        "n = 1 or",
        "n = 1 or n = two",
        "n = 2 and n = two",
    ] {
        assert_eq!(holds(rule, "1", ""), None, "{rule}");
    }
}
