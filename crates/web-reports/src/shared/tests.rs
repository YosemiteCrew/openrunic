use super::*;

fn way(page: (&str, &str), within: Option<&str>) -> Vec<(String, String)> {
    let way = breadcrumb(Language::En, page, within);
    way.into_iter()
        .map(|link| (link.label, link.address))
        .collect()
}

fn step(label: &str, address: &str) -> (String, String) {
    (label.to_owned(), address.to_owned())
}

#[test]
fn the_way_to_a_page_begins_at_the_administration_and_ends_at_what_is_open() {
    let page = ("Form builder", "/admin/forms");
    let expected = [step("Admin", "/admin"), step("Form builder", "")];
    assert_eq!(way(page, None), expected);
    let expected = [
        step("Admin", "/admin"),
        step("Form builder", "/admin/forms"),
        step("Adult intake v3", ""),
    ];
    assert_eq!(way(page, Some("Adult intake v3")), expected);
}

#[test]
fn only_what_somebody_may_not_see_is_passed_over() {
    use openrunic_app_core::Failure;
    assert!(matches!(known(Ok(1)), Ok(Some(1))));
    let answer = |kind| known::<u8>(Err(Failure::new(kind)));
    assert!(matches!(answer(FailureKind::Forbidden), Ok(None)));
    for kind in [
        FailureKind::Broken,
        FailureKind::NotBuilt,
        FailureKind::NotFound,
        FailureKind::SignedOut,
        FailureKind::Unreachable,
        FailureKind::Unreadable,
    ] {
        let failure = answer(kind).unwrap_err();
        assert_eq!(failure.kind, kind);
    }
}
