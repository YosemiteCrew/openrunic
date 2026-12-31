//! A practice, a patient and a visit to put in a message, and shorthand for the values in them.

use openrunic_hl7v2::{
    Address, AdtEvent, AdtMessage, CodedValue, Message, MessageHeader, Patient, ProcessingId,
    Provider, Segment, Sex, Timestamp, Visit,
};

/// The first segment of a message written by somebody else, up to its type.
pub const MSH: &str = "MSH|^~\\&|S|F|R|F|20260814093000||";
/// The patient in one.
pub const PID: &str = "PID|1||MRN123||Nullsson^Placeholder";

pub fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

pub fn at(value: &str) -> Option<Timestamp> {
    // A time with an offset can be read as a day too, so the length has to tell.
    Some(if value.len() == "2026-08-14".len() {
        Timestamp::Date(value.parse().unwrap())
    } else {
        Timestamp::Instant(value.parse().unwrap())
    })
}

pub fn coded(code: &str, display: &str, system: &str) -> CodedValue {
    let part = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    CodedValue {
        code: code.to_owned(),
        display: part(display),
        system: part(system),
    }
}

pub fn provider(id: &str, name: &str) -> Provider {
    Provider {
        id: some(id),
        name: some(name),
    }
}

pub fn header() -> MessageHeader {
    MessageHeader {
        sending_application: "OPENRUNIC".into(),
        sending_facility: "EXAMPLE_PRACTICE".into(),
        receiving_application: "LABSYS".into(),
        receiving_facility: "EXAMPLE_LAB".into(),
        sent_at: at("2026-08-14T09:30:00Z"),
        control_id: "MSG00001".into(),
        processing_id: ProcessingId::Production,
        version: "2.5.1".into(),
    }
}

pub fn patient() -> Patient {
    Patient {
        mrn: "OR-100482".into(),
        family_name: "Patientsson".into(),
        given_name: "Testina".into(),
        middle_name: some("Q"),
        birth_date: Some("1994-03-02".parse().unwrap()),
        sex: Some(Sex::Female),
        address: Address {
            line1: some("1 Example Street"),
            city: some("Testville"),
            state: some("CA"),
            postal_code: some("90001"),
            country: some("US"),
        },
        phone: some("+15550100"),
        death: None,
    }
}

/// Most of a message is optional, and what handles an absent field is what tidy data never reaches.
pub fn sparse_patient() -> Patient {
    Patient {
        mrn: "OR-2".into(),
        family_name: "Nullsson".into(),
        given_name: "Placeholder".into(),
        ..Patient::default()
    }
}

pub fn visit() -> Visit {
    Visit {
        visit_number: "V-0001".into(),
        patient_class: "O".into(),
        location: some("CLINIC-A"),
        attending_provider: provider("NPI-1234", "Clinician"),
        admitted_at: at("2026-08-14T09:00:00Z"),
        discharged_at: None,
    }
}

pub fn adt() -> AdtMessage {
    AdtMessage {
        header: header(),
        event: AdtEvent::Admitted,
        occurred_at: at("2026-08-14T09:00:00Z"),
        patient: patient(),
        visit: Some(visit()),
    }
}

pub fn message(segments: &[&str]) -> String {
    segments.join("\r")
}

/// One segment of a message, by its place among those with the same identifier.
pub fn segment(raw: &str, id: &str, index: usize) -> Segment {
    let message = Message::parse(raw).unwrap();
    message.all(id).nth(index).unwrap().clone()
}

/// The identifiers of a message's segments, in order.
pub fn ids(raw: &str) -> Vec<String> {
    let message = Message::parse(raw).unwrap();
    let ids = message.segments().iter().map(|segment| segment.id().into());
    ids.collect()
}

/// Swaps one piece of a message for another, and fails the test when it is not there exactly once.
pub fn edit(raw: &str, from: &str, to: &str) -> String {
    assert_eq!(raw.matches(from).count(), 1, "{from} in {raw}");
    raw.replace(from, to)
}

pub fn error_of<T: std::fmt::Debug>(result: Result<T, openrunic_hl7v2::Error>) -> String {
    result.unwrap_err().to_string()
}
