use super::*;

#[test]
fn without_a_claim_every_age_is_there_with_nothing_in_it() {
    let now = "2026-08-12T10:20:00Z".parse().unwrap();
    assert_eq!(by_age(&[], now), [(0, 0); 4]);
}
