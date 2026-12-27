use openrunic_client::language::{main_language, speaks};

#[test]
fn a_voice_from_another_region_speaks_the_same_language() {
    assert!(speaks(["en-US", "es-MX"], "es-ES"));
    assert!(speaks(["en-US"], "en"));
    assert!(!speaks(["en-US", "de-DE"], "es"));
}

#[test]
fn it_does_not_matter_how_a_device_writes_its_tags() {
    assert!(speaks(["EN-us"], "en-GB"));
    assert_eq!(main_language("PT-br"), "pt");
}

#[test]
fn nothing_speaks_no_language() {
    assert!(!speaks([], "en"));
}
