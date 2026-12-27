//! The addresses that people know, and who gets past them.

use openrunic_app_core::testing::Role;

use crate::support::app;

#[tokio::test]
async fn whoever_works_here_goes_from_the_front_page_to_work() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/").await;
    assert_eq!(visitor.address(), "/schedule");
}

#[tokio::test]
async fn everybody_else_goes_to_the_public_page_in_their_language() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.visitor();
    for (reads, from, to) in [
        ("en-GB", "/", "/en"),
        ("es-ES,es;q=0.9", "/", "/es"),
        ("de,sv", "/", "/en"),
        ("es", "/for/hospitals", "/es/for/hospitals"),
        (
            "en",
            "/for/developers?from=talk&a=b%20c",
            "/en/for/developers?from=talk&a=b%20c",
        ),
        ("en", "/for/patients", "/en/for/patients"),
        (
            "es",
            "/for/patients/?from=talk",
            "/es/for/patients?from=talk",
        ),
    ] {
        visitor.reads(reads);
        visitor.open(from).await;
        assert_eq!(visitor.address(), to);
    }
    visitor.reads("en");
    visitor.plant("or_locale", "es");
    visitor.open("/for/patients").await;
    assert_eq!(visitor.address(), "/es/for/patients");
}

#[tokio::test]
async fn a_browser_is_told_that_the_language_can_change() {
    let (server, _) = app(&[]).await;
    let request = axum::http::Request::get("/for/patients")
        .body(String::new())
        .unwrap();
    let answer = server.visitor().send(request).await;
    assert_eq!(answer.status(), 307);
    assert_eq!(answer.headers()["cache-control"], "no-store");
}

#[tokio::test]
async fn the_public_pages_are_open_and_nothing_that_only_looks_like_them() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.visitor();
    for address in [
        "/en",
        "/es",
        "/en/for/developers",
        "/es/for/hospitals",
        "/en/for/patients",
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.address(), address);
    }
    for address in [
        "/en/patients",
        "/en/for",
        "/for",
        "/fr",
        "/en/for/patients/1",
        "/EN",
    ] {
        visitor.open(address).await;
        assert!(
            visitor.address().starts_with("/sign-in?next="),
            "{address}: {}",
            visitor.address()
        );
    }
}

#[tokio::test]
async fn a_stranger_can_follow_every_link_of_the_public_pages() {
    let (server, api) = app(&[]).await;
    let mut visitor = server.visitor();
    let mut known = vec!["/en".to_owned(), "/es".to_owned()];
    let mut read = 0;
    while let Some(address) = known.get(read).cloned() {
        visitor.open(&address).await;
        assert_eq!(
            (visitor.status(), visitor.address()),
            (200, address.as_str())
        );
        for link in visitor.all(Role::Link) {
            let to = link.attribute("href").unwrap().to_owned();
            if to.starts_with('/') && !known.contains(&to) {
                known.push(to);
            }
        }
        visitor.open(&format!("{address}/")).await;
        assert_eq!(visitor.address(), address, "a slash at the end");
        read += 1;
    }
    // Four pages in two languages.
    assert_eq!(known.len(), 8, "{known:?}");
    assert_eq!(api.asked().len(), 0);
}

#[tokio::test]
async fn whoever_works_here_can_read_the_public_pages_without_the_frame_of_the_app() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/es/for/patients").await;
    assert_eq!(visitor.address(), "/es/for/patients");
    let names: Vec<_> = visitor
        .all(Role::Navigation)
        .iter()
        .map(|navigation| navigation.name())
        .collect();
    assert_eq!(names, ["Sitio", "Proyecto", "Contribuir", "Gobernanza"]);
}

#[tokio::test]
async fn a_program_is_told_that_what_it_asks_for_by_itself_is_not_there() {
    let (server, api) = app(&[]).await;
    let mut visitor = server.visitor();
    for (language, title) in [("en", "Not found"), ("es", "No se encontró")] {
        visitor.reads(language);
        for address in ["/favicon.ico", "/robots.txt", "/sitemap.xml"] {
            visitor.open(address).await;
            assert_eq!((visitor.status(), visitor.address()), (404, address));
            visitor.find(Role::Heading.named(title));
        }
    }
    assert_eq!(api.asked().len(), 0);
}

#[tokio::test]
async fn no_screen_is_there_for_somebody_who_has_not_signed_in() {
    let (server, api) = app(&[]).await;
    let mut known = server.signed_in("clinician");
    known.open("/palette").await;
    let places: Vec<_> = known.find(Role::Listbox.named("Results")).all(Role::Option);
    let places: Vec<_> = places
        .iter()
        .filter_map(|place| place.attribute("href"))
        .map(str::to_owned)
        .collect();
    assert_eq!(places.len(), 22);
    let asked = api.asked().len();
    let mut visitor = server.visitor();
    for address in
        places
            .iter()
            .map(String::as_str)
            .chain(["/palette", "/patients/1", "/no-such-page"])
    {
        visitor.open(address).await;
        assert!(
            visitor.address().starts_with("/sign-in?next=%2F"),
            "{address}: {}",
            visitor.address()
        );
    }
    assert_eq!(
        api.asked().len(),
        asked,
        "the API was asked for somebody nobody knows"
    );
}
