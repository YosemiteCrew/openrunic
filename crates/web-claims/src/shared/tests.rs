use super::cents;

#[test]
fn an_amount_is_read_to_the_cent() {
    for (text, amount) in [
        ("38", 3_800),
        (" 38.5 ", 3_850),
        ("38.05", 3_805),
        ("38.", 3_800),
        (".5", 50),
        ("0", 0),
        ("4.35", 435),
        ("90071992547409.93", 9_007_199_254_740_993),
    ] {
        assert_eq!(cents(text), Some(amount), "{text}");
    }
}

#[test]
fn what_could_mean_something_else_is_no_amount() {
    for text in [
        "",
        " ",
        ".",
        "-5",
        "+5",
        "1,50",
        "1,000",
        "1.005",
        "1e3",
        "$5",
        "5 USD",
        "1.2.3",
        "99999999999999999999",
        "92233720368547758.08",
    ] {
        assert_eq!(cents(text), None, "{text}");
    }
}
