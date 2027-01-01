use openrunic_client::service::Service;

const ENDPOINT: &str = "https://speech.example.org/v1/realtime";
const AGREEMENT: &str = "Agreement 2026-14, Example Practice";

#[test]
fn a_service_has_an_address_an_agreement_and_languages() {
    let service = Service::read(ENDPOINT, AGREEMENT, "en-GB, es").unwrap();
    assert_eq!(service.endpoint, ENDPOINT);
    assert_eq!(service.agreement, AGREEMENT);
    assert_eq!(service.languages, ["en-GB", "es"]);
}

#[test]
fn without_a_named_address_or_agreement_there_is_no_service() {
    for (endpoint, agreement) in [
        ("", AGREEMENT),
        ("  ", AGREEMENT),
        (ENDPOINT, ""),
        (ENDPOINT, "\t"),
    ] {
        assert_eq!(Service::read(endpoint, agreement, "en"), None);
    }
}

#[test]
fn empty_language_tags_are_left_out_and_none_at_all_is_no_service() {
    let service = Service::read(ENDPOINT, AGREEMENT, " ,es,, ").unwrap();
    assert_eq!(service.languages, ["es"]);
    assert_eq!(Service::read(ENDPOINT, AGREEMENT, ""), None);
    assert_eq!(Service::read(ENDPOINT, AGREEMENT, " , "), None);
}
