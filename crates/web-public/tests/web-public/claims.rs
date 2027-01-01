//! What the pages say about openrunic, where being wrong would matter.

use openrunic_app_core::testing::Role;

use crate::support::at;

#[tokio::test]
async fn the_first_page_says_that_nothing_is_certified_and_who_has_to_comply() {
    for (address, band, sentences) in [
        (
            "/en",
            "What openrunic does not claim",
            [
                "openrunic is not certified for anything",
                "It is not a medical device, and it is not a certified EHR.",
                "compliance is a property of a deployment",
                "It gives no medical advice",
            ],
        ),
        (
            "/es",
            "Lo que openrunic no afirma",
            [
                "openrunic no está certificado para nada",
                "No es un dispositivo médico, y no es un expediente clínico certificado.",
                "el cumplimiento es una propiedad de un despliegue",
                "No da consejo médico",
            ],
        ),
    ] {
        let visitor = at(address).await;
        let position = visitor.find(Role::Region.named(band));
        for sentence in sentences {
            position.says(sentence);
        }
    }
}

#[tokio::test]
async fn the_pages_for_hospitals_and_for_patients_say_so_themselves() {
    for (address, band, sentences) in [
        (
            "/en/for/hospitals",
            "What running it yourself means",
            [
                "openrunic is not certified and cannot make a deployment compliant.",
                "you must offer its source to its users",
            ],
        ),
        (
            "/es/for/hospitals",
            "Qué significa administrarlo usted mismo",
            [
                "openrunic no está certificado y no puede hacer que un despliegue cumpla.",
                "debe ofrecer su código fuente a sus usuarios",
            ],
        ),
        (
            "/en/for/patients",
            "Why the format matters",
            [
                "openrunic is not a medical device and is not certified by any regulator.",
                "It is not intended to provide medical advice, diagnosis or treatment recommendations.",
            ],
        ),
        (
            "/es/for/patients",
            "Por qué importa el formato",
            [
                "openrunic no es un dispositivo médico y no está certificado por ningún regulador.",
                "No está destinado a dar consejo médico, diagnósticos ni recomendaciones de tratamiento.",
            ],
        ),
    ] {
        let visitor = at(address).await;
        let band = visitor.find(Role::Region.named(band));
        for sentence in sentences {
            band.says(sentence);
        }
    }
}

#[tokio::test]
async fn there_are_four_audiences_and_each_page_leads_to_the_others() {
    let hospitals = (
        "Hospitals and clinics",
        "openrunic for hospitals and clinics",
        "/en/for/hospitals",
    );
    let patients = ("Patients", "openrunic for patients", "/en/for/patients");
    let developers = (
        "Developers",
        "openrunic for developers",
        "/en/for/developers",
    );
    // There is no page for what is only planned, so only the first page has a card for it.
    let pharma = (
        "Pharma",
        "What is planned for pharma",
        "https://github.com/YosemiteCrew/openrunic/blob/dev/README.md#for-pharma-planned",
    );
    for (address, audiences) in [
        ("/en", [hospitals, patients, developers, pharma].as_slice()),
        ("/en/for/hospitals", &[patients, developers]),
        ("/en/for/patients", &[hospitals, developers]),
        ("/en/for/developers", &[hospitals, patients]),
    ] {
        let visitor = at(address).await;
        let cards = visitor.all(Role::Article);
        assert_eq!(cards.len(), audiences.len(), "{address}");
        for (card, (title, link, href)) in cards.iter().zip(audiences) {
            assert_eq!(card.all(Role::Heading)[0].name(), *title, "{address}");
            assert_eq!(card.all(Role::ListItem).len(), 3, "{address}: {title}");
            let links = card.all(Role::Link);
            assert_eq!(links.len(), 1, "{address}: {title}");
            // The arrow is for the eye, and no part of the name.
            assert_eq!(links[0].name(), *link, "{address}");
            assert_eq!(links[0].attribute("href"), Some(*href), "{address}");
        }
    }
}

#[tokio::test]
async fn a_card_is_in_the_language_of_its_page() {
    let visitor = at("/es").await;
    let cards = visitor.all(Role::Article);
    let names: Vec<_> = cards
        .iter()
        .map(|card| {
            (
                card.all(Role::Heading)[0].name(),
                card.all(Role::Link)[0].name(),
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            (
                "Hospitales y clínicas",
                "openrunic para hospitales y clínicas"
            ),
            ("Pacientes", "openrunic para pacientes"),
            ("Desarrolladores", "openrunic para desarrolladores"),
            (
                "Industria farmacéutica",
                "Qué está planificado para la industria farmacéutica"
            ),
        ]
        .map(|(title, link)| (title.to_owned(), link.to_owned()))
    );
    cards[1].says("Un portal para citas, resultados, mensajes, formularios y cuentas");
}

/// Whoever reads of something that is not there yet learns it beside its name, and not after a click.
#[tokio::test]
async fn the_card_for_what_is_planned_says_so_and_no_other_does() {
    for (address, name, planned, band, sentence) in [
        (
            "/en",
            "Pharma",
            "Planned",
            "Four audiences",
            "the workspace for pharma is planned",
        ),
        (
            "/es",
            "Industria farmacéutica",
            "Planificado",
            "Cuatro públicos",
            "el espacio de trabajo para la industria farmacéutica está planificado",
        ),
    ] {
        let visitor = at(address).await;
        visitor.find(Role::Region.named(band)).says(sentence);
        let cards = visitor.all(Role::Article);
        let (pharma, others) = cards.split_last().unwrap();
        let text = pharma.text();
        assert!(text.starts_with(&format!("{name} {planned}")), "{text}");
        for card in others {
            assert!(!card.text().contains(planned), "{}", card.text());
        }
    }
}

/// A sentence that counts goes wrong when somebody adds to what it counts.
#[tokio::test]
async fn a_band_has_as_many_points_as_it_says() {
    for (address, band, says, points) in [
        ("/en", "Four audiences", "four groups of people", 4),
        ("/en", "How it is built", "Four decisions", 4),
        (
            "/en/for/hospitals",
            "What the application covers",
            "Five areas",
            5,
        ),
        (
            "/en/for/patients",
            "What the portal shows",
            "Three things",
            3,
        ),
        ("/es", "Cuatro públicos", "cuatro grupos de personas", 4),
        ("/es", "Cómo está construido", "Cuatro decisiones", 4),
        (
            "/es/for/hospitals",
            "Qué cubre la aplicación",
            "Cinco áreas",
            5,
        ),
        ("/es/for/patients", "Qué muestra el portal", "Tres cosas", 3),
    ] {
        let visitor = at(address).await;
        let band = visitor.find(Role::Region.named(band));
        band.says(says);
        // One of the headings is that of the band.
        assert_eq!(band.all(Role::Heading).len() - 1, points, "{address}");
    }
}

/// Whoever reads one of these looks for it in the app, or in the source.
#[tokio::test]
async fn a_page_says_what_is_there() {
    for (address, sentence) in [
        (
            "/en/for/hospitals",
            "saved views of the active, the inactive and the recently registered",
        ),
        (
            "/es/for/hospitals",
            "vistas guardadas de los activos, los inactivos y los registrados hace poco",
        ),
        (
            "/en",
            "openrunic speaks an open standard so that it can travel with you",
        ),
        (
            "/es",
            "openrunic habla un estándar abierto para que el expediente pueda acompañarlo",
        ),
        (
            "/en/for/patients",
            "openrunic speaks an open standard rather than a private format",
        ),
        (
            "/es/for/patients",
            "openrunic habla un estándar abierto en vez de un formato privado",
        ),
        (
            "/en/for/patients",
            "A record that leaves that way can be read by any other system",
        ),
        (
            "/es/for/patients",
            "Un expediente que sale así puede ser leído por cualquier otro sistema",
        ),
        ("/en/for/patients", "intake and consent forms to complete"),
        (
            "/es/for/patients",
            "formularios de ingreso y consentimiento por completar",
        ),
        (
            "/en/for/developers",
            "One Cargo workspace in Rust: an API that serves FHIR R4",
        ),
        (
            "/es/for/developers",
            "Un solo espacio de trabajo de Cargo en Rust: una API que sirve FHIR R4",
        ),
    ] {
        at(address).await.find(Role::Main).says(sentence);
    }
}
