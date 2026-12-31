use super::inline;

#[test]
fn only_an_ordinary_word_gets_a_small_letter() {
    assert_eq!(inline("Blood pressure review"), "blood pressure review");
    assert_eq!(inline("Migraine, three days"), "migraine, three days");
    assert_eq!(inline("ECG and Holter"), "ECG and Holter");
    assert_eq!(inline("HbA1c check"), "HbA1c check");
    assert_eq!(inline("B12 injection"), "B12 injection");
    assert_eq!(inline("X-ray"), "x-ray");
    assert_eq!(inline("INR"), "INR");
    assert_eq!(inline("already small"), "already small");
    assert_eq!(inline("Überweisung"), "überweisung");
    assert_eq!(inline(""), "");
}
