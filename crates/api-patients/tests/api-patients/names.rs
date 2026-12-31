//! What a patient is called, wherever a name stands.

use openrunic_api_patients::patients::PatientName;

fn name(given: &str, family: &str) -> PatientName {
    PatientName {
        given: given.to_owned(),
        middle: Some("Exampla".to_owned()),
        family: family.to_owned(),
        prefix: None,
        suffix: None,
        preferred: None,
    }
}

/// Somebody with everything a name can have.
fn everything() -> PatientName {
    PatientName {
        prefix: Some("Dr.".to_owned()),
        suffix: Some("Jr.".to_owned()),
        preferred: Some("Tess".to_owned()),
        ..name("Testina", "Patientsson")
    }
}

#[test]
fn everybody_is_called_what_they_want_to_be_called() {
    let tess = everything();
    assert_eq!(tess.full(), "Dr. Tess Patientsson Jr.");
    assert_eq!(tess.listing(), "Patientsson, Tess");
    assert_eq!(tess.short(), "T. Patientsson");
    assert_eq!(tess.initials(), "TP");
}

#[test]
fn whoever_has_not_said_so_is_called_by_the_given_name() {
    let boris = name("Boris", "Testperson");
    assert_eq!(boris.full(), "Boris Testperson");
    assert_eq!(boris.listing(), "Testperson, Boris");
    assert_eq!(boris.short(), "B. Testperson");
    assert_eq!(boris.initials(), "BT");
    // Something that was left empty is not what somebody wants to be called.
    let empty = PatientName {
        preferred: Some(String::new()),
        suffix: Some(String::new()),
        ..boris
    };
    assert_eq!(empty.full(), "Boris Testperson");
    assert_eq!(empty.listing(), "Testperson, Boris");
}

#[test]
fn the_first_letter_is_one_in_every_alphabet() {
    assert_eq!(name("Øystein", "Åsen").short(), "Ø. Åsen");
    assert_eq!(name("élodie", "ümit").initials(), "ÉÜ");
    // This one consists of two halves for a program that counts in pieces of sixteen bits.
    assert_eq!(name("𐐷exampla", "Testperson").short(), "𐐷. Testperson");
}
