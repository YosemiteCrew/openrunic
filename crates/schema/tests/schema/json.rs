use std::collections::BTreeMap;

use openrunic_schema::json;
use serde_json::json;

fn written(value: &serde_json::Value) -> String {
    String::from_utf8(json::write(value).unwrap()).unwrap()
}

/// Each pair is what `JSON.stringify` prints for the number.
#[test]
fn a_number_is_written_as_javascript_writes_it() {
    for (number, expected) in [
        (0.0, "0"),
        (-0.0, "0"),
        (30.0, "30"),
        (-30.0, "-30"),
        (0.1, "0.1"),
        (1.5, "1.5"),
        (0.1 + 0.2, "0.30000000000000004"),
        (0.000_001, "0.000001"),
        (0.000_000_9, "9e-7"),
        (-0.000_000_15, "-1.5e-7"),
        (1e20, "100000000000000000000"),
        (123_456_789_012_345_680_000.0, "123456789012345680000"),
        (1e21, "1e+21"),
        (-1.5e300, "-1.5e+300"),
        (5e-324, "5e-324"),
        (f64::MAX, "1.7976931348623157e+308"),
        (9_007_199_254_740_993.0, "9007199254740992"),
        // Exactly between two: the even digit is taken.
        (1_566_733_331_057_702.0 + 0.25, "1566733331057702.2"),
        (1_566_733_331_057_702.0 + 0.75, "1566733331057702.8"),
    ] {
        assert_eq!(written(&json!(number)), expected);
    }
}

#[test]
fn everything_else_is_written_as_usual() {
    let value = json!({ "b": [1, -2, true, null], "a": "\u{1}\n\"\\é\u{2028}", "c": {} });
    assert_eq!(
        written(&value),
        "{\"b\":[1,-2,true,null],\"a\":\"\\u0001\\n\\\"\\\\é\u{2028}\",\"c\":{}}"
    );
}

#[test]
fn a_map_without_names_is_an_error() {
    let unnamed = BTreeMap::from([([1, 2], 3)]);
    assert!(json::write(&unnamed).is_err());
}
