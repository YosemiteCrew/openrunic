use openrunic_hl7v2::{CodedValue, Completion, Error, Immunisation, Provider, VxuMessage};

use crate::support::{
    MSH, PID, adt, at, coded, edit, error_of, header, ids, message, patient, segment, some,
    sparse_patient,
};

fn given() -> Immunisation {
    Immunisation {
        id: some("DOSE-1"),
        vaccine: coded("150", "Influenza, injectable", "CVX"),
        administered_at: at("2025-10-12T00:00:00Z"),
        amount: some("0.5"),
        units: some("mL"),
        lot_number: some("LOT-000A"),
        manufacturer: Some(coded("PMC", "Sanofi Pasteur", "MVX")),
        route: Some(coded("IM", "Intramuscular", "HL70162")),
        site: Some(coded("LD", "Left deltoid", "HL70163")),
        completion: Completion::Complete,
        administering_provider: Provider {
            id: some("NPI-1234"),
            name: None,
        },
    }
}

fn refused() -> Immunisation {
    Immunisation {
        vaccine: coded("207", "COVID-19 mRNA", "CVX"),
        administered_at: at("2026-01-05"),
        ..bare(Completion::Refused)
    }
}

fn bare(completion: Completion) -> Immunisation {
    Immunisation {
        id: None,
        vaccine: coded("150", "", ""),
        administered_at: at("2025-10-12T00:00:00Z"),
        amount: None,
        units: None,
        lot_number: None,
        manufacturer: None,
        route: None,
        site: None,
        completion,
        administering_provider: Provider::default(),
    }
}

fn vxu(immunisations: Vec<Immunisation>) -> VxuMessage {
    VxuMessage {
        header: header(),
        patient: patient(),
        immunisations,
    }
}

/// The doses in a message with this patient and these segments after them.
fn doses(segments: &[&str]) -> Result<Vec<Immunisation>, Error> {
    let msh = format!("{MSH}VXU^V04^VXU_V04|C1|P|2.5.1");
    let before = [msh.as_str(), PID];
    let all: Vec<_> = before.iter().chain(segments).copied().collect();
    VxuMessage::decode(&message(&all)).map(|read| read.immunisations)
}

#[test]
fn round_trips_a_dose_given_and_a_dose_refused() {
    let both = vxu(vec![given(), refused()]);
    assert_eq!(VxuMessage::decode(&both.encode()), Ok(both));

    let sparse = VxuMessage {
        patient: sparse_patient(),
        ..vxu(vec![bare(Completion::Complete)])
    };
    assert_eq!(VxuMessage::decode(&sparse.encode()), Ok(sparse));
}

/// The layout registries ask for. The route and the site have a segment of their own: in the two
/// fields of RXA they could be mistaken for, a registry reads where the record came from and which
/// clinic gave the dose.
#[test]
fn puts_everything_where_a_registry_looks_for_it() {
    let raw = vxu(vec![given(), refused()]).encode();
    let (_, doses) = raw.split_once("\rORC").unwrap();
    assert_eq!(
        format!("ORC{doses}"),
        message(&[
            "ORC|RE||DOSE-1",
            "RXA|0|1|20251012000000+0000||150^Influenza, injectable^CVX|0.5|mL|||NPI-1234|||||LOT-000A||PMC^Sanofi Pasteur^MVX|||CP",
            "RXR|IM^Intramuscular^HL70162|LD^Left deltoid^HL70163",
            "ORC|RE||9999",
            "RXA|0|1|20260105||207^COVID-19 mRNA^CVX|999||||||||||||||RE",
        ])
    );
    assert_eq!(segment(&raw, "MSH", 0).field(9), "VXU^V04^VXU_V04");
}

/// A registry files a dose under this number. When the doses of a message were numbered 1, 2, 3, the
/// first dose in every message had the same one.
#[test]
fn sends_the_practices_own_number_for_a_dose_that_was_given() {
    for (completion, number) in [
        (Completion::Complete, "DOSE-1"),
        (Completion::Partial, "DOSE-1"),
        (Completion::Refused, "9999"),
        (Completion::NotAdministered, "9999"),
    ] {
        let dose = Immunisation {
            completion,
            ..given()
        };
        let raw = vxu(vec![dose]).encode();
        assert_eq!(segment(&raw, "ORC", 0).field(3), number);
        assert_eq!(segment(&raw, "RXA", 0).field(20), completion.code());

        let read = VxuMessage::decode(&raw).unwrap().immunisations.remove(0);
        assert_eq!(read.completion, completion);
        assert_eq!(read.id, some(number).filter(|number| number != "9999"));
    }
}

#[test]
fn says_the_amount_was_not_recorded_rather_than_nothing() {
    let raw = vxu(vec![refused()]).encode();
    assert_eq!(segment(&raw, "RXA", 0).field(6), "999");
    assert_eq!(
        doses(&["RXA|0|1|20251012||150|999"]).unwrap()[0].amount,
        None
    );
    assert_eq!(doses(&["RXA|0|1|20251012||150|"]).unwrap()[0].amount, None);
    assert_eq!(
        doses(&["RXA|0|1|20251012||150|0"]).unwrap()[0].amount,
        some("0")
    );
}

#[test]
fn describes_only_what_is_known_about_how_it_was_given() {
    let route_only = Immunisation {
        site: None,
        ..given()
    };
    let site_only = Immunisation {
        route: None,
        ..given()
    };
    let neither = Immunisation {
        site: None,
        ..site_only.clone()
    };
    for (dose, segments) in [
        (route_only, vec!["MSH", "PID", "ORC", "RXA", "RXR"]),
        (site_only, vec!["MSH", "PID", "ORC", "RXA", "RXR"]),
        (neither, vec!["MSH", "PID", "ORC", "RXA"]),
    ] {
        let vxu = vxu(vec![dose]);
        assert_eq!(ids(&vxu.encode()), segments);
        assert_eq!(VxuMessage::decode(&vxu.encode()), Ok(vxu));
    }
}

/// The number comes before the dose and the route after it, and neither is another dose's.
#[test]
fn keeps_each_dose_with_its_own_number_and_route() {
    let read = doses(&[
        "RXR|SC|RA",
        "ORC|RE||A^PRACTICE",
        "TQ1|1",
        "RXA|0|1|20251012||1",
        "OBX|1|CE|64994-7||V01",
        "RXR|IM|LD",
        "RXA|0|1|20251013||2",
        "ORC|RE||C",
        "RXA|0|1|20251014||3||mL^millilitre^UCUM",
        "RXR||RT",
    ])
    .unwrap();
    let code = |value: &Option<CodedValue>| value.as_ref().map(|value| value.code.clone());
    let found: Vec<_> = read
        .iter()
        .map(|dose| {
            let vaccine = dose.vaccine.code.as_str();
            (
                vaccine,
                dose.id.clone(),
                code(&dose.route),
                code(&dose.site),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("1", some("A"), some("IM"), some("LD")),
            ("2", None, None, None),
            ("3", some("C"), None, some("RT")),
        ]
    );
    assert_eq!(read[2].units, some("mL"));
}

#[test]
fn a_dose_whose_outcome_nobody_gave_was_given() {
    let read = doses(&["RXA|0|1|20251012||150"]).unwrap();
    assert_eq!(read[0].completion, Completion::Complete);
    assert_eq!(read[0].administered_at, at("2025-10-12"));
}

#[test]
fn refuses_what_it_cannot_read() {
    assert_eq!(
        error_of(VxuMessage::decode(&adt().encode())),
        "Expected a VXU message, received ADT."
    );
    assert_eq!(
        error_of(doses(&["RXA|0|1|20251012||150|999||||||||||||||XX"])),
        "RXA-20 is XX, which does not say what became of the dose."
    );
    let raw = edit(
        &vxu(vec![given()]).encode(),
        "20251012000000+0000",
        "20250230",
    );
    assert_eq!(
        VxuMessage::decode(&raw),
        Err(Error::ImpossibleTime("20250230".into()))
    );
}
