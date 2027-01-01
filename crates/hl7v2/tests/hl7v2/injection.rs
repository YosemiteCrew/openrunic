//! Values with a line break in them.
//!
//! A raw carriage return ends the segment it is in, so a name with one in it would not spoil one
//! message: it would add a result to it, and the receiver would file that under the patient and the
//! order the real segments named. Two things are asserted for each value. The message has exactly the
//! segments it was built with, and the value comes back out unchanged - which is what stops the
//! answer being to strip the character, and quietly rewrite clinical text.

use openrunic_hl7v2::{
    Acknowledgement, AcknowledgementCode, AdtMessage, CodedValue, Completion, Immunisation,
    MessageHeader, OruMessage, Patient, Provider, VxuMessage,
};

use crate::support::{MSH, adt, at, coded, header, ids, message, patient, some};

const BREAKS: [&str; 3] = ["\r", "\n", "\r\n"];

fn vxu(header: MessageHeader, lot_number: &str) -> VxuMessage {
    VxuMessage {
        header,
        patient: patient(),
        immunisations: vec![Immunisation {
            id: some("DOSE-1"),
            vaccine: coded("08", "Hep B", ""),
            administered_at: at("2026-08-14T09:00:00Z"),
            amount: None,
            units: None,
            lot_number: some(lot_number),
            lot_expires: None,
            manufacturer: None,
            route: None,
            site: None,
            completion: Completion::Complete,
            refusal: None,
            withdrawn: false,
            administering_provider: Provider::default(),
        }],
    }
}

#[test]
fn a_control_id_or_a_lot_number_stays_in_its_field() {
    for ending in BREAKS {
        let vxu = vxu(
            MessageHeader {
                control_id: format!("C1{ending}PID|1||OTHER^^^^MR|"),
                ..header()
            },
            &format!("LOT{ending}RXA|0|1|20260814||99^Other||||||||||||||CP"),
        );
        let raw = vxu.encode();
        assert_eq!(ids(&raw), ["MSH", "PID", "ORC", "RXA"]);
        assert_eq!(VxuMessage::decode(&raw), Ok(vxu));
    }
}

#[test]
fn a_name_stays_in_its_field() {
    for ending in BREAKS {
        let adt = AdtMessage {
            patient: Patient {
                family_name: format!("O'Brien & Sons{ending}PID|1||OTHER^^^^MR|"),
                ..patient()
            },
            ..adt()
        };
        let raw = adt.encode();
        assert_eq!(ids(&raw), ["MSH", "EVN", "PID", "PV1"]);
        assert_eq!(AdtMessage::decode(&raw), Ok(adt));
    }
}

#[test]
fn an_answer_quotes_a_control_id_as_one_value() {
    for ending in BREAKS {
        let ack = Acknowledgement {
            header: header(),
            event: "V04".into(),
            code: AcknowledgementCode::Accepted,
            control_id: format!("C1{ending}MSA|AE|OTHER|Rejected"),
            text: None,
        };
        let raw = ack.encode();
        assert_eq!(ids(&raw), ["MSH", "MSA"]);
        assert_eq!(Acknowledgement::decode(&raw), Ok(ack));
    }
}

/// The format lets a sender write a carriage return as an escape, and reading it has to give back the
/// real character. Passing the message on must not turn that into a segment.
#[test]
fn a_value_that_arrived_escaped_leaves_escaped() {
    let raw = message(&[
        &format!("{MSH}ORU^R01|C1|P|2.5.1"),
        "PID|1||OR-1^^^^MR||Patientsson^Testina",
        "OBR|1|ORD-1||1234-5^Glucose",
        "OBX|1|NM|1234-5^Glucose||5.4\\X0D\\OBX|2|NM|9999-9^Other||99",
        "OBX|2|NM|1234-5^Glucose||5.4\\X0D\\OBX\\F\\2\\F\\NM||||||F",
    ]);
    let arrived = OruMessage::decode(&raw).unwrap();
    let results = &arrived.orders[0].results;
    assert_eq!(results[0].value, "5.4\rOBX");
    assert_eq!(results[1].value, "5.4\rOBX|2|NM");

    let passed_on = arrived.encode();
    assert_eq!(ids(&passed_on), ["MSH", "PID", "OBR", "OBX", "OBX"]);
    assert_eq!(OruMessage::decode(&passed_on), Ok(arrived));
}

/// Every delimiter, in every part of a coded value.
#[test]
fn a_delimiter_in_a_code_does_not_move_the_rest_of_it() {
    let awkward = "a|b^c~d\\e&f";
    let mut vxu = vxu(header(), "LOT");
    vxu.immunisations[0].vaccine = CodedValue {
        code: awkward.into(),
        display: some(awkward),
        system: some(awkward),
    };
    assert_eq!(VxuMessage::decode(&vxu.encode()), Ok(vxu));
}
