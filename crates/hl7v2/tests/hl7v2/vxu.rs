use openrunic_hl7v2::{CodedValue, Completion, Error, Immunisation, Provider, VxuMessage};

use crate::support::{
    MSH, PID, adt, at, coded, edit, error_of, header, ids, message, patient, segment, some,
    sparse_patient,
};

fn given() -> Immunisation {
    Immunisation {
        id: some("DOSE-1"),
        vaccine: coded("150", "Influenza, injectable", "CVX"),
        administered_at: at("2025-10-12"),
        amount: some("0.5"),
        units: some("mL"),
        lot_number: some("LOT-000A"),
        lot_expires: Some("2026-06-30".parse().unwrap()),
        manufacturer: Some(coded("PMC", "Sanofi Pasteur", "MVX")),
        route: Some(coded("IM", "Intramuscular", "HL70162")),
        site: Some(coded("LD", "Left deltoid", "HL70163")),
        completion: Completion::Complete,
        refusal: None,
        withdrawn: false,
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
        refusal: Some(coded("00", "Parental decision", "NIP002")),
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
        lot_expires: None,
        manufacturer: None,
        route: None,
        site: None,
        completion,
        refusal: None,
        withdrawn: false,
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

/// The layout registries ask for. One that keeps to its guide throws a segment away when a field the
/// guide requires is empty, and the whole message with it when that segment is MSH or PID.
///
/// The route and the site have a segment of their own: in the two fields of RXA they could be mistaken
/// for, a registry reads where the record came from and which clinic gave the dose.
#[test]
fn puts_everything_where_a_registry_looks_for_it() {
    assert_eq!(
        vxu(vec![given(), refused()]).encode(),
        message(&[
            "MSH|^~\\&|OPENRUNIC|EXAMPLE_PRACTICE|LABSYS|EXAMPLE_LAB|20260814093000+0000||VXU^V04^VXU_V04|MSG00001|P|2.5.1|||ER|AL|||||Z22^CDCPHINVS",
            "PID|1||OR-100482^^^EXAMPLE_PRACTICE^MR||Patientsson^Testina^Q^^^^L||19940302|F|||1 Example Street^^Testville^CA^90001^US||+15550100",
            "ORC|RE||DOSE-1^EXAMPLE_PRACTICE",
            "RXA|0|1|20251012|20251012|150^Influenza, injectable^CVX|0.5|mL^^UCUM|||NPI-1234|||||LOT-000A|20260630|PMC^Sanofi Pasteur^MVX|||CP|A",
            "RXR|IM^Intramuscular^HL70162|LD^Left deltoid^HL70163",
            "ORC|RE||9999^EXAMPLE_PRACTICE",
            "RXA|0|1|20260105|20260105|207^COVID-19 mRNA^CVX|999||||||||||||00^Parental decision^NIP002||RE|A",
        ])
    );
}

/// A registry files a dose under this number, so it is the dose's own and not its place in the message,
/// and nothing is filed under the one that stands for a dose nobody was given.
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
        assert_eq!(segment(&raw, "ORC", 0).component(3, 1), number);
        assert_eq!(segment(&raw, "RXA", 0).field(20), completion.code());

        let read = VxuMessage::decode(&raw).unwrap().immunisations.remove(0);
        assert_eq!(read.completion, completion);
        assert_eq!(read.id, some(number).filter(|number| number != "9999"));
    }
}

/// A registry finds what it has to delete under the number it filed it under.
#[test]
fn takes_back_a_dose_under_the_number_it_was_sent_with() {
    for completion in [Completion::Complete, Completion::NotAdministered] {
        let dose = Immunisation {
            withdrawn: true,
            completion,
            ..given()
        };
        let both = vxu(vec![dose, given()]);
        let raw = both.encode();
        assert_eq!(segment(&raw, "ORC", 0).component(3, 1), "DOSE-1");
        assert_eq!(segment(&raw, "RXA", 0).field(21), "D");
        assert_eq!(segment(&raw, "RXA", 1).field(21), "A");
        assert_eq!(VxuMessage::decode(&raw), Ok(both));
    }
}

/// A guide that asks why somebody refused a dose does not allow a reason for one that nobody refused.
#[test]
fn gives_a_reason_only_for_a_dose_that_was_refused() {
    let reason = || Some(coded("00", "Parental decision", "NIP002"));
    for completion in [
        Completion::Complete,
        Completion::Partial,
        Completion::NotAdministered,
    ] {
        let dose = Immunisation {
            refusal: reason(),
            ..bare(completion)
        };
        assert_eq!(segment(&vxu(vec![dose]).encode(), "RXA", 0).field(18), "");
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

/// Nothing went in of a dose that was not given, however much had been drawn up, and an amount that is
/// not known has no unit.
#[test]
fn says_how_much_only_when_some_was_given() {
    for (completion, amount, units, written) in [
        (Completion::Complete, "0.5", "mL", ["0.5", "mL^^UCUM"]),
        (Completion::Partial, "0.2", "mL", ["0.2", "mL^^UCUM"]),
        (Completion::Complete, "0.5", "", ["0.5", ""]),
        (Completion::Complete, "", "mL", ["999", ""]),
        (Completion::Refused, "0.5", "mL", ["999", ""]),
        (Completion::NotAdministered, "0.5", "mL", ["999", ""]),
    ] {
        let known = |text| some(text).filter(|text| !text.is_empty());
        let dose = Immunisation {
            amount: known(amount),
            units: known(units),
            ..bare(completion)
        };
        let rxa = segment(&vxu(vec![dose]).encode(), "RXA", 0);
        assert_eq!([rxa.field(6), rxa.field(7)], written, "{completion:?}");
    }
}

/// The segment that both are in may not come without a route.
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
        (site_only, vec!["MSH", "PID", "ORC", "RXA"]),
        (neither, vec!["MSH", "PID", "ORC", "RXA"]),
    ] {
        let raw = vxu(vec![dose.clone()]).encode();
        assert_eq!(ids(&raw), segments);
        let site = dose.site.filter(|_| dose.route.is_some());
        let read = VxuMessage::decode(&raw);
        assert_eq!(read, Ok(vxu(vec![Immunisation { site, ..dose }])));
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
    let raw = edit(&vxu(vec![given()]).encode(), "|20251012|", "|20250230|");
    assert_eq!(
        VxuMessage::decode(&raw),
        Err(Error::ImpossibleTime("20250230".into()))
    );
}
