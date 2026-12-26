use openrunic_hl7v2::{
    AdtEvent, AdtMessage, Death, Error, MessageHeader, Patient, ProcessingId, Provider, Sex, Visit,
};

use crate::support::{
    MSH, PID, adt, at, edit, error_of, header, message, patient, segment, some, sparse_patient,
    visit,
};

fn round_trips(adt: &AdtMessage) {
    assert_eq!(AdtMessage::decode(&adt.encode()).as_ref(), Ok(adt));
}

#[test]
fn round_trips_a_registration() {
    round_trips(&adt());
}

#[test]
fn round_trips_one_with_nothing_optional_in_it() {
    round_trips(&AdtMessage {
        patient: sparse_patient(),
        visit: None,
        ..adt()
    });
    round_trips(&AdtMessage {
        visit: Some(Visit {
            visit_number: "V-9".into(),
            patient_class: "I".into(),
            ..Visit::default()
        }),
        ..adt()
    });
}

#[test]
fn puts_everything_where_the_standard_says() {
    let raw = AdtMessage {
        patient: Patient {
            death: Some(Death {
                at: at("2026-08-15T01:02:03Z"),
            }),
            ..patient()
        },
        visit: Some(Visit {
            discharged_at: at("2026-08-15"),
            ..visit()
        }),
        ..adt()
    }
    .encode();
    assert_eq!(
        raw,
        message(&[
            "MSH|^~\\&|OPENRUNIC|EXAMPLE_PRACTICE|LABSYS|EXAMPLE_LAB|20260814093000+0000||ADT^A01^ADT_A01|MSG00001|P|2.5.1",
            "EVN|A01|20260814090000+0000",
            "PID|1||OR-100482^^^^MR||Patientsson^Testina^Q||19940302|F|||1 Example Street^^Testville^CA^90001^US||+15550100||||||||||||||||20260815010203+0000|Y",
            "PV1|1|O|CLINIC-A||||NPI-1234^Clinician||||||||||||V-0001|||||||||||||||||||||||||20260814090000+0000|20260815",
        ])
    );
}

/// A receiver that routes on the structure and does not find it has to guess from the event.
#[test]
fn says_which_event_it_is_and_which_structure_that_has() {
    for (event, code, structure) in [
        (AdtEvent::Admitted, "A01", "ADT_A01"),
        (AdtEvent::Discharged, "A03", "ADT_A03"),
        (AdtEvent::Registered, "A04", "ADT_A01"),
        (AdtEvent::Updated, "A08", "ADT_A01"),
    ] {
        let adt = AdtMessage { event, ..adt() };
        let raw = adt.encode();
        assert_eq!(
            segment(&raw, "MSH", 0).field(9),
            format!("ADT^{code}^{structure}")
        );
        assert_eq!(segment(&raw, "EVN", 0).field(1), code);
        round_trips(&adt);
    }
}

/// A registration entered at nine and transmitted at eleven is two hours that matter to anybody
/// reconciling a timeline.
#[test]
fn keeps_when_it_happened_apart_from_when_it_was_sent() {
    let raw = adt().encode();
    assert_eq!(segment(&raw, "EVN", 0).field(2), "20260814090000+0000");
    assert_eq!(segment(&raw, "MSH", 0).field(7), "20260814093000+0000");

    let silent = edit(&raw, "EVN|A01|20260814090000+0000", "EVN|A01|");
    let read = AdtMessage::decode(&silent).unwrap();
    assert_eq!(read.occurred_at, header().sent_at);

    let without = edit(&raw, "EVN|A01|20260814090000+0000\r", "");
    let read = AdtMessage::decode(&without).unwrap();
    assert_eq!(read.occurred_at, header().sent_at);
}

#[test]
fn does_not_make_up_a_time_nobody_sent() {
    let undated = AdtMessage {
        header: MessageHeader {
            sent_at: None,
            ..header()
        },
        occurred_at: None,
        ..adt()
    };
    round_trips(&undated);
    assert_eq!(segment(&undated.encode(), "MSH", 0).field(7), "");
}

#[test]
fn refuses_what_is_not_an_adt_it_handles() {
    let raw = adt().encode();
    for (kind, says) in [
        ("ORU^R01", "Expected an ADT message, received ORU."),
        ("", "Expected an ADT message, received no type."),
        (
            "ADT^A11^ADT_A09",
            "This codec handles ADT A01, A03, A04, A08; this message is A11.",
        ),
        (
            "ADT",
            "This codec handles ADT A01, A03, A04, A08; this message is untyped.",
        ),
    ] {
        let raw = edit(&raw, "ADT^A01^ADT_A01", kind);
        assert_eq!(error_of(AdtMessage::decode(&raw)), says);
    }
    assert_eq!(AdtMessage::decode(" "), Err(Error::Empty));
}

#[test]
fn refuses_a_date_it_cannot_read_wherever_it_is() {
    let raw = AdtMessage {
        patient: Patient {
            death: Some(Death {
                at: at("2026-08-15"),
            }),
            ..patient()
        },
        visit: Some(Visit {
            admitted_at: at("2026-08-16"),
            discharged_at: at("2026-08-17"),
            ..visit()
        }),
        ..adt()
    }
    .encode();
    for date in [
        "20260814093000+0000",
        "20260814090000+0000",
        "19940302",
        "20260815",
        "20260816",
        "20260817",
    ] {
        let raw = edit(&raw, &format!("|{date}"), "|soon");
        assert_eq!(
            AdtMessage::decode(&raw),
            Err(Error::NotATime("soon".into())),
            "{date}"
        );
    }
}

/// A date with no indicator would otherwise put a date of death on a living person's chart, and an
/// indicator with no date is still somebody saying that the patient has died.
#[test]
fn records_a_death_when_the_sender_says_so_and_not_before() {
    let dead = |at| AdtMessage {
        patient: Patient {
            death: Some(Death { at }),
            ..patient()
        },
        ..adt()
    };
    let dated = dead(at("2026-08-01T00:00:00Z"));
    round_trips(&dated);
    round_trips(&dead(None));

    for indicator in ["|", "|N"] {
        let raw = edit(&dated.encode(), "|Y", indicator);
        assert_eq!(segment(&raw, "PID", 0).field(29), "20260801000000+0000");
        assert_eq!(AdtMessage::decode(&raw).unwrap().patient.death, None);
    }
}

#[test]
fn reads_and_writes_each_sex_and_leaves_out_what_is_not_one() {
    let raw = adt().encode();
    for (sex, code) in [
        (Sex::Male, "M"),
        (Sex::Female, "F"),
        (Sex::Other, "O"),
        (Sex::Unknown, "U"),
    ] {
        assert_eq!(sex.code(), code);
        let read = AdtMessage::decode(&edit(&raw, "|F|", &format!("|{code}|"))).unwrap();
        assert_eq!(read.patient.sex, Some(sex));
    }
    let read = AdtMessage::decode(&edit(&raw, "|F|", "|X|")).unwrap();
    assert_eq!(read.patient.sex, None);
}

/// Treating real traffic as a test is the failure that loses a result silently.
#[test]
fn traffic_is_real_unless_the_sender_says_it_is_not() {
    let raw = adt().encode();
    for (code, id) in [
        ("P", ProcessingId::Production),
        ("T", ProcessingId::Training),
        ("D", ProcessingId::Debugging),
        ("", ProcessingId::Production),
        ("p", ProcessingId::Production),
        // The second part says whether it is a live message or one out of an archive.
        ("T^A", ProcessingId::Training),
        ("P^T", ProcessingId::Production),
    ] {
        let read = AdtMessage::decode(&edit(&raw, "|P|2.5.1", &format!("|{code}|2.5.1"))).unwrap();
        assert_eq!(read.header.processing_id, id, "{code}");
        round_trips(&read);
    }
}

#[test]
fn reads_as_much_of_a_patient_as_was_sent() {
    let read = |segments: &[&str]| {
        let msh = format!("{MSH}ADT^A04^ADT_A01|C1|P|2.5.1");
        let segments: Vec<_> = [msh.as_str()].iter().chain(segments).copied().collect();
        AdtMessage::decode(&message(&segments)).unwrap()
    };
    assert_eq!(read(&[]).patient, Patient::default());
    assert_eq!(
        read(&["PID|1||MRN||Nullsson"]).patient,
        Patient {
            mrn: "MRN".into(),
            family_name: "Nullsson".into(),
            ..Patient::default()
        }
    );

    let partial = read(&["PID|1||MRN||||||||^^^CA||"]).patient;
    assert_eq!(partial.address.state, some("CA"));
    assert_eq!(partial.address.line1, None);

    // Somebody who sends a name and no number has still said who it is.
    let read = read(&[PID, "PV1|1||||||^Clinician"]);
    let provider = Provider {
        id: None,
        name: some("Clinician"),
    };
    assert_eq!(read.visit.as_ref().unwrap().attending_provider, provider);
    round_trips(&read);
}

/// Some senders say of a visit that goes on that its end is erased. A date that cannot be read would
/// cost the whole admission.
#[test]
fn reads_what_a_sender_erased_as_not_there() {
    let raw = edit(&adt().encode(), "|+15550100", "|\"\"");
    let read = AdtMessage::decode(&format!("{raw}|\"\"")).unwrap();
    assert_eq!(read.patient.phone, None);
    assert_eq!(read.visit, adt().visit);
}
