//! One value at a time.

use std::{collections::BTreeMap, fmt};

use openrunic_schema::{Day, Instant, Reader, has_format, read};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, json};

use crate::support::problems;

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Sized(#[schemars(length(min = 2, max = 4))] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Country(#[schemars(length(min = 2, max = 2))] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Link(#[schemars(url)] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Mail(#[schemars(email)] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Id(#[schemars(extend("format" = "uuid"))] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Lower(#[schemars(regex(pattern = "^[a-z]+$"))] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct TenDigits(#[schemars(regex(pattern = r"^\d{10}$"))] String);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct PageSize(#[schemars(range(min = 1, max = 100))] u32);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Share(#[schemars(range(max = 0.5), extend("exclusiveMinimum" = 0))] f64);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Percent(#[schemars(range(min = 0.0, max = 100.0))] f64);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct FromThere(#[schemars(range(min = 9_007_199_254_740_993_i64))] i64);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct AfterThere(#[schemars(extend("exclusiveMinimum" = 9_007_199_254_740_992_i64))] i64);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct UpToThere(#[schemars(range(max = 9_007_199_254_740_992_i64))] i64);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Vast(#[schemars(range(max = 1e40))] f64);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Few(#[schemars(length(min = 1, max = 2))] Vec<bool>);

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Pair(#[schemars(length(min = 2, max = 2))] Vec<bool>);

const TEXT: &str = "Invalid input: expected string, received ";

#[test]
fn text_has_to_be_text() {
    for (value, received) in [
        (json!(1), "number"),
        (json!(null), "null"),
        (json!(true), "boolean"),
        (json!([]), "array"),
        (json!({}), "object"),
    ] {
        assert_eq!(problems::<String>(value), [format!("{TEXT}{received}")]);
    }
    assert_eq!(read::<String>(json!("")), Ok(String::new()));
    // Only for a day is the form worth naming when what was sent is not even text.
    assert_eq!(problems::<Id>(json!(7)), [format!("{TEXT}number")]);
    assert_eq!(problems::<Mail>(json!(null)), [format!("{TEXT}null")]);
}

#[test]
fn text_is_measured_in_characters() {
    assert_eq!(read(json!("éé")), Ok(Sized("éé".to_owned())));
    assert_eq!(read(json!("éééé")), Ok(Sized("éééé".to_owned())));
    assert_eq!(
        problems::<Sized>(json!("é")),
        ["Too small: expected string to have >=2 characters"]
    );
    assert_eq!(
        problems::<Sized>(json!("ééééé")),
        ["Too big: expected string to have <=4 characters"]
    );
    assert_eq!(
        problems::<Country>(json!("G")),
        ["Too small: expected string to have exactly 2 characters"]
    );
    assert_eq!(
        problems::<Country>(json!("GBR")),
        ["Too big: expected string to have exactly 2 characters"]
    );
}

#[test]
fn a_null_character_is_refused_wherever_it_hides() {
    #[derive(Deserialize, JsonSchema)]
    #[expect(dead_code, reason = "only whether it can be read is of interest")]
    struct Kept {
        name: String,
        answers: BTreeMap<String, Value>,
        anything: Value,
    }
    let refused = |value| problems::<Kept>(value);
    let fine = json!({ "name": "a", "answers": { "b": ["c", 1, null] }, "anything": { "d": "e" } });
    assert_eq!(refused(fine), [""; 0]);

    let message = "Invalid string: must not contain a null character";
    assert_eq!(
        refused(json!({ "name": "a\0", "answers": { "b": "\0c" }, "anything": [["\0"]] })),
        ["name", "answers.b", "anything"].map(|path| format!("{path}: {message}")),
    );
    assert_eq!(
        refused(json!({ "name": "a", "answers": { "b\0": 1 }, "anything": { "c": { "\0": 1 } } })),
        ["answers", "anything"].map(|path| format!("{path}: {message}")),
    );
}

#[test]
fn a_day_has_to_exist() {
    for day in ["2024-02-29", "2000-02-29", "2026-12-31", "1994-04-30"] {
        assert_eq!(
            read::<Day>(json!(day)).map(|day| day.to_string()),
            Ok(day.to_owned())
        );
    }
    for day in [
        "2026-02-29",
        "1900-02-29",
        "2026-04-31",
        "2026-13-01",
        "2026-00-01",
        "2026-01-00",
        "2026-1-1",
        "26-01-01",
        "17/04/1991",
        "yesterday",
        "2026-01-01T00:00:00Z",
        " 2026-01-01",
        "",
    ] {
        assert_eq!(
            problems::<Day>(json!(day)),
            ["expected YYYY-MM-DD"],
            "{day}"
        );
    }
    assert_eq!(problems::<Day>(json!(20_260_101)), ["expected YYYY-MM-DD"]);
}

#[test]
fn an_instant_needs_its_seconds_and_its_zone() {
    for instant in [
        "2026-08-13T09:00:00Z",
        "2026-08-13T09:00:00.123456789Z",
        "2026-08-13T23:59:59+05:30",
        "2024-02-29T00:00:00-11:00",
        "2000-02-29T00:00:00Z",
        "0000-02-29T00:00:00Z",
    ] {
        assert!(read::<Instant>(json!(instant)).is_ok(), "{instant}");
    }
    for instant in [
        "2026-08-13",
        "2026-08-13T09:00Z",
        "2026-08-13T09:00:00",
        "2026-08-13T24:00:00Z",
        "2026-08-13T09:60:00Z",
        "2026-08-13T09:00:60Z",
        "2026-08-13 09:00:00Z",
        "2026-02-30T09:00:00Z",
        "1900-02-29T09:00:00Z",
        "2026-13-01T09:00:00Z",
        "2026-08-13T09:00:00+0530",
        "2026-08-13T09:00:00+25:00",
        "09:00:00Z",
        "last Tuesday",
        "",
    ] {
        assert_eq!(
            problems::<Instant>(json!(instant)),
            ["Invalid ISO datetime"],
            "{instant}"
        );
    }
}

#[test]
fn an_identifier_is_written_in_full() {
    for id in [
        "018f2b6e-0000-7000-8000-000000000001",
        "018F2B6E-0000-4000-B000-00000000000A",
        "123e4567-e89b-12d3-a456-426614174000",
        "00000000-0000-0000-0000-000000000000",
        "ffffffff-ffff-ffff-ffff-ffffffffffff",
    ] {
        assert_eq!(problems::<Id>(json!(id)), [""; 0], "{id}");
    }
    for id in [
        "018f2b6e0000700080000000000000001",
        "{018f2b6e-0000-7000-8000-000000000001}",
        "018f2b6e-0000-9000-8000-000000000001",
        "018f2b6e-0000-0000-8000-000000000001",
        "018f2b6e-0000-7000-c000-000000000001",
        "018f2b6e-0000-7000-0000-000000000001",
        "018f2b6e-0000-7000-8000-0000000000011",
        " 018f2b6e-0000-7000-8000-000000000001",
        "",
    ] {
        assert_eq!(problems::<Id>(json!(id)), ["Invalid UUID"], "{id}");
    }
}

#[test]
fn an_email_address_looks_like_one() {
    for mail in [
        "ada@example.org",
        "a.b+c'd@mail.example.com",
        "x_@a-b.example",
    ] {
        assert_eq!(problems::<Mail>(json!(mail)), [""; 0], "{mail}");
    }
    for mail in [
        "ada",
        "ada@example",
        ".ada@example.org",
        "a..b@example.org",
        "ada.@example.org",
        "ada@-a.example",
        "a b@example.org",
    ] {
        assert_eq!(
            problems::<Mail>(json!(mail)),
            ["Invalid email address"],
            "{mail}"
        );
    }
}

#[test]
fn an_email_address_ends_in_two_letters_or_more() {
    let ending = |letters| json!(format!("ada@example.{}", "x".repeat(letters)));
    assert_eq!(problems::<Mail>(ending(1)), ["Invalid email address"]);
    assert_eq!(problems::<Mail>(ending(2)), [""; 0]);
}

#[test]
fn a_url_is_kept_as_written_without_the_space_around_it() {
    for url in [
        "http://example.invalid",
        "urn:oid:1.2.3",
        "https://example.org/a?b=c#d",
    ] {
        assert_eq!(read(json!(url)), Ok(Link(url.to_owned())));
        assert_eq!(read(json!(format!(" {url}\n"))), Ok(Link(url.to_owned())));
        let broken = format!("{}\r\n\t{}", &url[..6], &url[6..]);
        assert_eq!(read(json!(broken)), Ok(Link(url.to_owned())));
    }
    for url in ["demo-codes", "", "//example.org", "http://"] {
        assert_eq!(problems::<Link>(json!(url)), ["Invalid URL"], "{url}");
    }
}

#[test]
fn a_format_can_be_asked_for_by_name() {
    for (name, right, wrong) in [
        ("date", "2024-02-29", "2026-02-29"),
        ("date-time", "2026-08-13T09:00:00Z", "2026-08-13T09:00:00"),
        ("uuid", "018f2b6e-0000-7000-8000-000000000001", "018f2b6e"),
        ("email", "ada@example.org", "ada@example"),
        ("uri", "https://example.org/a", "example.org"),
    ] {
        assert!(has_format(name, right), "{name}");
        assert!(!has_format(name, wrong), "{name}");
    }
    assert!(!has_format("day", "2024-02-29"));
}

#[test]
fn text_can_be_held_to_a_pattern() {
    assert_eq!(read(json!("abc")), Ok(Lower("abc".to_owned())));
    assert_eq!(
        problems::<Lower>(json!("ABC")),
        ["Invalid string: must match pattern /^[a-z]+$/"]
    );
}

/// In the published description `\d` is one of ten characters. Most scripts have digits of their own.
#[test]
fn a_digit_in_a_pattern_is_one_of_ten() {
    let digits = "1234567893";
    assert_eq!(read(json!(digits)), Ok(TenDigits(digits.to_owned())));
    for others in ["١٢٣٤٥٦٧٨٩٣", "１２３４５６７８９３"] {
        assert_eq!(
            problems::<TenDigits>(json!(others)),
            [r"Invalid string: must match pattern /^\d{10}$/"]
        );
    }
}

#[test]
fn a_whole_number_may_be_written_with_a_point() {
    assert_eq!(read(json!(2)), Ok(PageSize(2)));
    assert_eq!(read(json!(2.0)), Ok(PageSize(2)));
    assert_eq!(read(json!(1e2)), Ok(PageSize(100)));
    assert_eq!(read(json!(-3.0)), Ok(-3_i64));
    // Whether it is a whole number comes before how large it may be.
    for number in [2.5, 0.5, 100.5] {
        assert_eq!(
            problems::<PageSize>(json!(number)),
            ["Invalid input: expected int, received number"]
        );
    }
    assert_eq!(
        problems::<PageSize>(json!("2")),
        ["Invalid input: expected number, received string"]
    );
}

#[test]
fn a_number_stays_inside_its_limits() {
    assert_eq!(read(json!(1)), Ok(PageSize(1)));
    assert_eq!(read(json!(100)), Ok(PageSize(100)));
    assert_eq!(
        problems::<PageSize>(json!(-1)),
        ["Too small: expected number to be >=1"]
    );
    assert_eq!(
        problems::<PageSize>(json!(101)),
        ["Too big: expected number to be <=100"]
    );
    assert_eq!(read(json!(0.5)), Ok(Share(0.5)));
    assert_eq!(
        problems::<Share>(json!(0)),
        ["Too small: expected number to be >0"]
    );
    assert_eq!(
        problems::<Share>(json!(0.6)),
        ["Too big: expected number to be <=0.5"]
    );
    assert_eq!(
        problems::<Percent>(json!(100.5)),
        ["Too big: expected number to be <=100"]
    );
}

/// Two whole numbers of this size that follow each other are one and the same in floating point.
#[test]
fn a_whole_number_is_held_against_its_limits_exactly_however_large_it_is() {
    let (one, next) = (9_007_199_254_740_992_i64, 9_007_199_254_740_993_i64);
    assert_eq!(read(json!(next)), Ok(FromThere(next)));
    assert_eq!(read(json!(next)), Ok(AfterThere(next)));
    assert_eq!(read(json!(one)), Ok(UpToThere(one)));
    assert_eq!(
        problems::<FromThere>(json!(one)),
        ["Too small: expected number to be >=9007199254740993"]
    );
    assert_eq!(
        problems::<AfterThere>(json!(one)),
        ["Too small: expected number to be >9007199254740992"]
    );
    assert_eq!(
        problems::<UpToThere>(json!(next)),
        ["Too big: expected number to be <=9007199254740992"]
    );
    // No type for whole numbers has room for these, and they are still told apart.
    assert_eq!(read(json!(1e40)), Ok(Vast(1e40)));
    assert_eq!(
        problems::<Vast>(json!(1e50)),
        ["Too big: expected number to be <=1e+40"]
    );
}

#[test]
fn a_whole_number_has_to_fit_the_type_that_keeps_it() {
    let small = "Too small: expected number to be >=";
    let big = "Too big: expected number to be <=";
    assert_eq!(
        problems::<i32>(json!(i64::from(i32::MAX) + 1)),
        [format!("{big}2147483647")]
    );
    assert_eq!(
        problems::<i32>(json!(i64::from(i32::MIN) - 1)),
        [format!("{small}-2147483648")]
    );
    assert_eq!(problems::<u8>(json!(256)), [format!("{big}255")]);
    assert_eq!(problems::<u16>(json!(65_536)), [format!("{big}65535")]);
    assert_eq!(
        problems::<u32>(json!(4_294_967_296_u64)),
        [format!("{big}4294967295")]
    );
    assert_eq!(
        problems::<u64>(json!(1e20)),
        [format!("{big}18446744073709551615")]
    );
    assert_eq!(
        problems::<usize>(json!(1e20)),
        [format!("{big}18446744073709551615")]
    );
    assert_eq!(
        problems::<i64>(json!(u64::MAX)),
        [format!("{big}9223372036854775807")]
    );
    for least in [json!(i32::MIN), json!(i32::MAX)] {
        assert_eq!(problems::<i32>(least), [""; 0]);
    }
    assert_eq!(read(json!(u64::MAX)), Ok(u64::MAX));
    assert_eq!(read(json!(i64::MIN)), Ok(i64::MIN));
}

#[test]
fn a_flag_and_a_list_are_what_they_say() {
    assert_eq!(read(json!([true, false])), Ok(Few(vec![true, false])));
    assert_eq!(
        problems::<Few>(json!([1, null])),
        [
            "0: Invalid input: expected boolean, received number",
            "1: Invalid input: expected boolean, received null",
        ]
    );
    assert_eq!(
        problems::<Few>(json!([1, true, null])),
        ["Too big: expected array to have <=2 items"]
    );
    assert_eq!(
        problems::<Few>(json!([])),
        ["Too small: expected array to have >=1 items"]
    );
    assert_eq!(
        problems::<Pair>(json!([1])),
        [
            "0: Invalid input: expected boolean, received number",
            "Too small: expected array to have exactly 2 items",
        ]
    );
    assert_eq!(
        problems::<Few>(json!({})),
        ["Invalid input: expected array, received object"]
    );
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Status {
    Open,
    InReview,
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Order {
    /// Smallest first.
    Asc,
    /// Largest first.
    Desc,
}

#[test]
fn a_choice_names_what_it_could_have_been() {
    assert_eq!(read(json!("IN_REVIEW")), Ok(Status::InReview));
    assert_eq!(read(json!("desc")), Ok(Order::Desc));
    let expected = "Invalid option: expected one of ";
    assert_eq!(
        problems::<Status>(json!("SHUT")),
        [format!("{expected}\"OPEN\"|\"IN_REVIEW\"")]
    );
    assert_eq!(
        problems::<Order>(json!(1)),
        [format!("{expected}\"asc\"|\"desc\"")]
    );
}

/// A quantity that refuses to be read with more than one decimal.
#[derive(Debug, PartialEq)]
struct Tenths(f64);

#[derive(Debug)]
struct TooFine;

impl fmt::Display for TooFine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("must have at most one decimal")
    }
}

impl<'de> Deserialize<'de> for Tenths {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = f64::deserialize(deserializer)?;
        if (number * 10.0).fract() == 0.0 {
            Ok(Self(number))
        } else {
            Err(de::Error::custom(TooFine))
        }
    }
}

impl JsonSchema for Tenths {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Tenths".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "number" })
    }
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Lines {
    lines: Vec<Line>,
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Line {
    quantity: Tenths,
}

#[test]
fn a_type_with_a_rule_of_its_own_is_reported_where_it_is() {
    let lines = |second: f64| json!({ "lines": [{ "quantity": 0.5 }, { "quantity": second }] });
    assert_eq!(
        read::<Lines>(lines(1.5)).map(|read| read.lines.len()),
        Ok(2)
    );
    assert_eq!(
        problems::<Lines>(lines(0.25)),
        ["lines.1.quantity: must have at most one decimal"]
    );
    assert_eq!(
        problems::<Tenths>(json!(0.25)),
        ["must have at most one decimal"]
    );
}

#[test]
fn an_enum_without_a_tag_says_itself_what_it_takes() {
    #[derive(Debug, Deserialize, JsonSchema)]
    #[serde(untagged, expecting = "must be a quantity or a word")]
    #[expect(
        dead_code,
        reason = "only whether it can be read is asked, and never what is in it"
    )]
    enum Amount {
        Measured(Tenths),
        Said(String),
    }
    assert_eq!(
        problems::<Vec<Amount>>(json!([0.5, "some", 0.25])),
        ["2: must be a quantity or a word"]
    );
}

/// A type whose description says something this crate does not know how to check.
macro_rules! described_as {
    ($name:ident, $schema:tt) => {
        #[derive(Debug, Deserialize)]
        struct $name(
            #[expect(dead_code, reason = "only what is published about it is looked at")] Value,
        );
        impl JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }
            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!($schema)
            }
        }
    };
}

described_as!(Multiple, { "type": "number", "multipleOf": 5 });
described_as!(Hostname, { "type": "string", "format": "hostname" });
described_as!(BadPattern, { "type": "string", "pattern": "(" });
described_as!(BadType, { "type": "date" });
described_as!(Unusual, { "type": "object", "properties": { "a": { "not": {} } } });
described_as!(Nothing, { "type": "array", "items": false });

#[test]
fn a_rule_that_cannot_be_checked_refuses_everything() {
    let unsupported = |word: &str| format!("Cannot be checked: \"{word}\" is not supported");
    assert_eq!(problems::<Multiple>(json!(5)), [unsupported("multipleOf")]);
    assert_eq!(
        problems::<Hostname>(json!("a")),
        [unsupported("format hostname")]
    );
    assert_eq!(problems::<BadPattern>(json!("(")), [unsupported("pattern")]);
    assert_eq!(problems::<BadType>(json!("a")), [unsupported("type date")]);
    assert_eq!(
        problems::<Unusual>(json!({ "a": 1 })),
        [format!("a: {}", unsupported("not"))]
    );
    assert_eq!(
        problems::<Nothing>(json!([1])),
        [format!("0: {}", unsupported("false"))]
    );
}

/// A length in letters is a slip, and so is one name where a list of names belongs. Either would be
/// published, and nobody would keep to it.
#[test]
fn a_word_that_says_what_it_cannot_mean_is_not_passed_over() {
    for (word, description) in [
        ("maxLength", json!({ "type": "string", "maxLength": "ten" })),
        ("pattern", json!({ "type": "string", "pattern": 7 })),
        ("format", json!({ "type": "string", "format": 7 })),
        ("minimum", json!({ "type": "integer", "minimum": "0" })),
        ("maxItems", json!({ "type": "array", "maxItems": -1 })),
        ("required", json!({ "type": "object", "required": "name" })),
        ("properties", json!({ "type": "object", "properties": [] })),
        ("enum", json!({ "enum": "a" })),
        ("anyOf", json!({ "anyOf": {} })),
        ("oneOf", json!({ "oneOf": {} })),
    ] {
        let issues = Reader::<Value>::of(&description).read(json!({}));
        let message = format!("Cannot be checked: \"{word}\" is not supported");
        assert_eq!(issues.unwrap_err()[0].message, message);
    }
}
