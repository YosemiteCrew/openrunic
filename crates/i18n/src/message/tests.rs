use super::fill;

#[test]
fn a_brace_that_is_no_place_is_a_part_of_the_text() {
    for text in ["A { b } c", "{", "}{", "{}", "{1}", "{a-b}", "{a"] {
        assert_eq!(fill(text, |_| "?"), text);
    }
    assert_eq!(fill("{{a}} {b_1}{c}", |place| place), "{a} b_1c");
}
