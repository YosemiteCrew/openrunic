use openrunic_client::pieces::Pieces;

use crate::support::Numbers;

const FIRST: &str =
    r##"<template data-into="#a" data-how="append"><li>Bon après-midi 🩺</li></template>"##;
const SECOND: &str = r##"<template data-into="#b"><p>1 &lt; 2</p><template><i>in</i></template><b>out</b></template>"##;

#[test]
fn a_piece_is_handed_on_when_it_is_complete() {
    let mut pieces = Pieces::default();
    let (front, back) = FIRST.split_at(30);
    assert_eq!(pieces.take(front.as_bytes()), [""; 0]);
    assert_eq!(pieces.take(back.as_bytes()), [FIRST]);
}

#[test]
fn several_pieces_can_arrive_at_once() {
    let mut pieces = Pieces::default();
    let both = format!("{FIRST}\n{SECOND}");
    assert_eq!(
        pieces.take(both.as_bytes()),
        [FIRST, &format!("\n{SECOND}")]
    );
}

#[test]
fn a_template_inside_a_piece_does_not_end_it() {
    assert_eq!(Pieces::default().take(SECOND.as_bytes()), [SECOND]);
}

#[test]
fn it_does_not_matter_where_the_network_cuts() {
    let whole = format!("{FIRST}{SECOND}{FIRST}");
    for seed in 0..500 {
        let mut numbers = Numbers::from(seed);
        let mut pieces = Pieces::default();
        let mut found = Vec::new();
        let mut rest = whole.as_bytes();
        while !rest.is_empty() {
            let (now, later) = rest.split_at((numbers.below(20) + 1).min(rest.len()));
            found.extend(pieces.take(now));
            rest = later;
        }
        assert_eq!(found, [FIRST, SECOND, FIRST], "seed {seed}");
    }
}

#[test]
fn an_answer_that_stops_in_the_middle_leaves_its_last_piece_out() {
    let mut pieces = Pieces::default();
    let cut = SECOND.len() - 1;
    assert_eq!(pieces.take(&SECOND.as_bytes()[..cut]), [""; 0]);
    assert_eq!(pieces.take(b""), [""; 0]);
}
