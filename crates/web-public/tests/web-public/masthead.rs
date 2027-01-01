//! The band at the top of every page.

use openrunic_app_core::testing::Role;

use crate::support::{EVERY_PAGE, at};

#[tokio::test]
async fn it_leads_to_the_first_page_to_every_audience_and_to_the_source() {
    for (address, home, site, links) in [
        (
            "/en/for/patients",
            ("openrunic home", "/en"),
            "Site",
            [
                ("Hospitals", "/en/for/hospitals"),
                ("Patients", "/en/for/patients"),
                ("Developers", "/en/for/developers"),
                ("Source", "https://github.com/YosemiteCrew/openrunic"),
            ],
        ),
        (
            "/es/for/patients",
            ("Inicio de openrunic", "/es"),
            "Sitio",
            [
                ("Hospitales", "/es/for/hospitals"),
                ("Pacientes", "/es/for/patients"),
                ("Desarrolladores", "/es/for/developers"),
                ("Código fuente", "https://github.com/YosemiteCrew/openrunic"),
            ],
        ),
    ] {
        let visitor = at(address).await;
        let masthead = visitor.find(Role::Banner);
        let mark = &masthead.all(Role::Link)[0];
        assert_eq!(
            (mark.name().as_str(), mark.attribute("href")),
            (home.0, Some(home.1))
        );
        let found: Vec<_> = visitor
            .find(Role::Navigation.named(site))
            .all(Role::Link)
            .iter()
            .map(|link| (link.name(), link.attribute("href").unwrap().to_owned()))
            .collect();
        let expected = links.map(|(name, href)| (name.to_owned(), href.to_owned()));
        assert_eq!(found, expected);
    }
}

#[tokio::test]
async fn it_marks_the_page_that_is_open_and_no_other() {
    for address in EVERY_PAGE {
        let visitor = at(address).await;
        let links = visitor.find(Role::Banner).all(Role::Link);
        let marked: Vec<_> = links
            .iter()
            .filter(|link| link.attribute("aria-current").is_some())
            .collect();
        // The first page is behind the mark, and is none of the audiences.
        if !address.contains("/for/") {
            assert!(marked.is_empty(), "{address}");
            continue;
        }
        assert_eq!(marked.len(), 1, "{address}");
        assert_eq!(marked[0].attribute("aria-current"), Some("page"));
        assert_eq!(marked[0].attribute("href"), Some(address));
        assert_eq!(
            marked[0].attribute("class"),
            Some("or-mk-header__link or-mk-header__link--current")
        );
        let looks = links
            .iter()
            .filter(|link| link.attribute("class") == Some("or-mk-header__link"))
            .count();
        assert_eq!(looks, 3, "{address}");
    }
}

#[tokio::test]
async fn no_link_leaves_the_language_that_somebody_reads() {
    for address in EVERY_PAGE {
        let language = &address[..3];
        let visitor = at(address).await;
        for link in visitor.all(Role::Link) {
            let href = link.attribute("href").unwrap();
            if href.starts_with('/') {
                assert!(
                    EVERY_PAGE.contains(&href) && href.starts_with(language),
                    "{address}: {href}"
                );
            }
        }
    }
}

/// The program in the browser would leave the old address in the head, and that is the one that a phone shares.
#[tokio::test]
async fn the_browser_itself_loads_the_page_that_a_link_leads_to() {
    for address in EVERY_PAGE {
        let visitor = at(address).await;
        for link in visitor.all(Role::Link) {
            let href = link.attribute("href").unwrap();
            assert_eq!(
                link.attribute("data-plain").is_some(),
                href.starts_with('/'),
                "{address}: {href}"
            );
        }
    }
}
