//! What a search engine and the preview of a link read.

use crate::support::{EVERY_PAGE, html, server};

const HIDDEN: &str = r#"<meta name="robots" content="noindex, nofollow">"#;

#[tokio::test]
async fn every_page_asks_to_be_found() {
    let server = server(&[]);
    for address in EVERY_PAGE {
        let page = html(&server, address).await;
        assert!(!page.contains(r#"name="robots""#), "{address}");
    }
}

#[tokio::test]
async fn no_page_of_a_demonstration_can_be_found() {
    let server = server(&[("OPENRUNIC_DEMO_MODE", "true")]);
    for address in EVERY_PAGE {
        let page = html(&server, address).await;
        assert!(page.contains(HIDDEN), "{address}");
    }
}

#[tokio::test]
async fn a_page_describes_itself_in_its_own_language() {
    let server = server(&[]);
    for (address, language, begins) in [
        (
            "/en",
            "en",
            "openrunic is an open-source operating system for human health",
        ),
        (
            "/en/for/hospitals",
            "en",
            "The openrunic staff application covers scheduling",
        ),
        (
            "/en/for/patients",
            "en",
            "openrunic speaks FHIR R4, an open standard",
        ),
        ("/en/for/developers", "en", "One Cargo workspace in Rust"),
        (
            "/es",
            "es",
            "openrunic es un sistema operativo de código abierto",
        ),
        (
            "/es/for/hospitals",
            "es",
            "La aplicación de personal de openrunic cubre la agenda",
        ),
        (
            "/es/for/patients",
            "es",
            "openrunic habla FHIR R4, un estándar abierto",
        ),
        (
            "/es/for/developers",
            "es",
            "Un solo espacio de trabajo de Cargo en Rust",
        ),
    ] {
        let page = html(&server, address).await;
        assert!(
            page.contains(&format!(r#"<html lang="{language}">"#)),
            "{address}"
        );
        assert!(
            page.contains(&format!(r#"<meta name="description" content="{begins}"#)),
            "{address}"
        );
    }
}

#[tokio::test]
async fn a_page_names_itself_and_the_same_page_in_every_language() {
    let server = server(&[]);
    for address in EVERY_PAGE {
        let page = html(&server, address).await;
        let behind_the_language = &address[3..];
        let links: Vec<_> = page
            .split(r#"<link rel=""#)
            .skip(1)
            .filter_map(|rest| rest.split('>').next())
            .filter(|link| link.starts_with("canonical") || link.starts_with("alternate"))
            .collect();
        assert_eq!(
            links,
            [
                format!(r#"canonical" href="{address}""#),
                format!(r#"alternate" hreflang="en" href="/en{behind_the_language}""#),
                format!(r#"alternate" hreflang="es" href="/es{behind_the_language}""#),
            ],
            "{address}"
        );
    }
}
