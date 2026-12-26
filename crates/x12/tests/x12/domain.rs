use openrunic_x12::{
    AdministrativeGender, ClaimFrequency, Gender, PayerResponsibility, SubscriberRelationship,
};

#[test]
fn narrows_administrative_gender_to_the_three_codes_5010_accepts() {
    let code = |gender| Gender::from(gender).code();

    assert_eq!(code(AdministrativeGender::Female), "F");
    assert_eq!(code(AdministrativeGender::Male), "M");
    assert_eq!(code(AdministrativeGender::Other), "U");
    assert_eq!(code(AdministrativeGender::Unknown), "U");
}

#[test]
fn maps_each_value_onto_its_code() {
    use PayerResponsibility::{Primary, Secondary, Tertiary};
    use SubscriberRelationship::{Child, Myself, Other, Spouse};

    assert_eq!(
        [Primary, Secondary, Tertiary].map(PayerResponsibility::code),
        ["P", "S", "T"]
    );
    assert_eq!(
        [Myself, Spouse, Child, Other].map(SubscriberRelationship::code),
        ["18", "01", "19", "G8"]
    );
    assert_eq!(
        [
            ClaimFrequency::Original,
            ClaimFrequency::Replacement,
            ClaimFrequency::Void
        ]
        .map(ClaimFrequency::code),
        ["1", "7", "8"]
    );
}

#[test]
fn pins_the_implementation_conventions_this_codec_speaks() {
    use openrunic_x12::{
        acknowledgement, authorisation, claim, claim_status, eligibility, remittance,
    };

    assert_eq!(
        [
            claim::IMPLEMENTATION,
            remittance::IMPLEMENTATION,
            claim_status::IMPLEMENTATION,
            acknowledgement::IMPLEMENTATION,
            eligibility::IMPLEMENTATION,
            authorisation::IMPLEMENTATION,
        ],
        [
            "005010X222A1",
            "005010X221A1",
            "005010X214",
            "005010X231A1",
            "005010X279A1",
            "005010X217",
        ]
    );
}
