use super::pointer;

#[test]
fn diagnoses_have_the_letters_of_a_claim_form() {
    let letters: Vec<_> = (0..12).map(pointer).collect();
    assert_eq!(letters.concat(), "ABCDEFGHIJKL");
}
