//! What is on each page, and how it is built up.

use openrunic_app_core::testing::{Element, Role};

use crate::support::{EVERY_PAGE, at, html, server};

#[tokio::test]
async fn every_page_is_there_in_every_language() {
    for (address, title, tab) in [
        (
            "/en",
            "Open-source operating system for human health",
            "openrunic - open-source operating system for human health",
        ),
        (
            "/en/for/hospitals",
            "Run the clinical day on software you control",
            "For hospitals and clinics - openrunic",
        ),
        (
            "/en/for/patients",
            "Your record, in a format that can leave",
            "For patients - openrunic",
        ),
        (
            "/en/for/developers",
            "An open platform with the boundary written down",
            "For developers - openrunic",
        ),
        (
            "/es",
            "Sistema operativo de código abierto para la salud humana",
            "openrunic - sistema operativo de código abierto para la salud humana",
        ),
        (
            "/es/for/hospitals",
            "Opere el día clínico sobre software que usted controla",
            "Para hospitales y clínicas - openrunic",
        ),
        (
            "/es/for/patients",
            "Su expediente, en un formato que puede salir",
            "Para pacientes - openrunic",
        ),
        (
            "/es/for/developers",
            "Una plataforma abierta con la frontera escrita",
            "Para desarrolladores - openrunic",
        ),
    ] {
        let visitor = at(address).await;
        assert_eq!((visitor.address(), visitor.status()), (address, 200));
        visitor.find(Role::Heading.named(title));
        assert_eq!(visitor.tab(), tab);
    }
}

#[tokio::test]
async fn a_page_has_one_first_heading_and_no_level_is_left_out() {
    let server = server(&[]);
    for address in EVERY_PAGE {
        let page = html(&server, address).await;
        let levels: Vec<u32> = page
            .split("<h")
            .skip(1)
            .filter_map(|rest| rest.chars().next()?.to_digit(10))
            .collect();
        assert_eq!(levels.first(), Some(&1), "{address}");
        assert_eq!(
            levels.iter().filter(|level| **level == 1).count(),
            1,
            "{address}"
        );
        for two in levels.windows(2) {
            assert!(two[1] <= two[0] + 1, "{address}: {levels:?}");
        }
    }
}

#[tokio::test]
async fn a_page_offers_two_things_to_do_and_leads_with_the_first() {
    const PROJECT: &str = "https://github.com/YosemiteCrew/openrunic";
    for (address, first, second) in [
        (
            "/en",
            ("Read the source", ""),
            ("Getting started", "/wiki/Getting-Started"),
        ),
        (
            "/en/for/hospitals",
            ("Read the source", ""),
            ("How self-hosting will work", "/wiki/Self-Hosting"),
        ),
        (
            "/en/for/patients",
            ("How the portal works", "/wiki/Patient-Portal"),
            ("Read the source", ""),
        ),
        (
            "/en/for/developers",
            ("Read the source", ""),
            ("API design", "/wiki/API-Design"),
        ),
    ] {
        let visitor = at(address).await;
        let links = visitor.find(Role::Main).all(Role::Link);
        for (place, look, (name, path)) in [
            (0, "or-btn or-btn--primary or-btn--lg", first),
            (1, "or-btn or-btn--secondary or-btn--lg", second),
        ] {
            assert_eq!(links[place].name(), name, "{address}");
            assert_eq!(
                links[place].attribute("href"),
                Some(format!("{PROJECT}{path}").as_str())
            );
            assert_eq!(links[place].attribute("class"), Some(look), "{address}");
        }
    }
}

#[tokio::test]
async fn a_page_says_where_the_project_is_before_it_claims_anything() {
    for (address, title, says) in [
        (
            "/en",
            "Where the project is",
            "Do not put real patient data into it.",
        ),
        (
            "/en/for/hospitals",
            "What you can run today",
            "Not a clinic, honestly.",
        ),
        (
            "/en/for/patients",
            "What this means today",
            "There is nothing here to sign up for.",
        ),
        (
            "/en/for/developers",
            "Stability",
            "Early, and the version numbers say so.",
        ),
        (
            "/es",
            "En qué punto está el proyecto",
            "No cargue datos reales de pacientes.",
        ),
    ] {
        let visitor = at(address).await;
        let main = visitor.find(Role::Main);
        let page = main.text();
        let first_band = main.all(Role::Region)[0].name();
        let opening = page.split(&first_band).next().unwrap();
        assert!(opening.contains(title), "{address}: {opening}");
        assert!(opening.contains(says), "{address}: {opening}");
    }
}

#[tokio::test]
async fn a_band_is_a_region_with_the_name_of_its_heading() {
    for (address, bands) in [
        (
            "/en",
            [
                "Three audiences",
                "How it is built",
                "What openrunic does not claim",
                "Read it, run it, change it",
            ]
            .as_slice(),
        ),
        (
            "/en/for/hospitals",
            &[
                "What the application covers",
                "What running it yourself means",
                "The other audiences",
            ],
        ),
        (
            "/en/for/patients",
            &[
                "What the portal shows",
                "Why the format matters",
                "The other audiences",
            ],
        ),
        (
            "/en/for/developers",
            &[
                "The service boundary",
                "The optional agentic layer",
                "The bar a change has to clear",
                "The other audiences",
            ],
        ),
    ] {
        let visitor = at(address).await;
        let regions = visitor.find(Role::Main).all(Role::Region);
        let names: Vec<_> = regions.iter().map(Element::name).collect();
        assert_eq!(names, bands, "{address}");
        // The paper changes from one band to the next, or two of them would look like one.
        for (place, region) in regions.iter().enumerate() {
            let paper = ["cream", "bone"][place % 2];
            assert_eq!(
                region.attribute("class"),
                Some(format!("or-mk-section or-mk-section--{paper}").as_str()),
                "{address}: {}",
                region.name()
            );
        }
    }
}

#[tokio::test]
async fn a_band_says_where_more_about_it_is() {
    for (address, band, links) in [
        (
            "/en",
            "How it is built",
            [(
                "Read the architecture decision records",
                "/tree/dev/docs/adr",
            )]
            .as_slice(),
        ),
        (
            "/en",
            "What openrunic does not claim",
            &[(
                "Read the full regulatory posture",
                "/blob/dev/docs/compliance.md",
            )],
        ),
        (
            "/en",
            "Read it, run it, change it",
            &[
                ("Contributing guide", "/blob/dev/CONTRIBUTING.md"),
                (
                    "Good first issues",
                    "/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22",
                ),
            ],
        ),
        ("/en/for/hospitals", "What the application covers", &[]),
        (
            "/en/for/hospitals",
            "What running it yourself means",
            &[(
                "Read the full regulatory posture",
                "/blob/dev/docs/compliance.md",
            )],
        ),
        ("/en/for/patients", "What the portal shows", &[]),
        (
            "/en/for/patients",
            "Why the format matters",
            &[(
                "Read the full regulatory posture",
                "/blob/dev/docs/compliance.md",
            )],
        ),
        (
            "/en/for/developers",
            "The service boundary",
            &[(
                "Read the architecture overview",
                "/wiki/Architecture-Overview",
            )],
        ),
        (
            "/en/for/developers",
            "The optional agentic layer",
            &[(
                "Read ADR-0004 and ADR-0005, which set and then narrowly amend these rules",
                "/tree/dev/docs/adr",
            )],
        ),
        (
            "/en/for/developers",
            "The bar a change has to clear",
            &[
                ("Contributing guide", "/blob/dev/CONTRIBUTING.md"),
                (
                    "Good first issues",
                    "/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22",
                ),
            ],
        ),
    ] {
        let visitor = at(address).await;
        let found: Vec<_> = visitor
            .find(Role::Region.named(band))
            .all(Role::Link)
            .iter()
            .map(|link| (link.name(), link.attribute("href").unwrap().to_owned()))
            .collect();
        let expected: Vec<_> = links
            .iter()
            .map(|(name, path)| {
                let address = format!("https://github.com/YosemiteCrew/openrunic{path}");
                ((*name).to_owned(), address)
            })
            .collect();
        assert_eq!(found, expected, "{address}: {band}");
    }
}

#[tokio::test]
async fn the_link_past_the_masthead_leads_into_the_page() {
    for address in EVERY_PAGE {
        let visitor = at(address).await;
        let main = visitor.find(Role::Main);
        assert_eq!(main.attribute("id"), Some("main-content"), "{address}");
        assert_eq!(main.attribute("tabindex"), Some("-1"), "{address}");
        let first = &visitor.all(Role::Link)[0];
        assert_eq!(first.attribute("href"), Some("#main-content"), "{address}");
        // The masthead and the closing band are outside of it.
        assert!(main.all(Role::Navigation).is_empty(), "{address}");
        visitor.find(Role::Banner);
        visitor.find(Role::ContentInfo);
    }
}
