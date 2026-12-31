use openrunic_hl7v2::{Acknowledgement, AcknowledgementCode, Error};

use crate::support::{MSH, adt, edit, error_of, header, message, some};

fn accepted() -> Acknowledgement {
    Acknowledgement {
        header: header(),
        event: "V04".into(),
        code: AcknowledgementCode::Accepted,
        control_id: "MSG00001".into(),
        text: some("Filed"),
    }
}

fn answer(raw: &str) -> Acknowledgement {
    let text = some("Could not parse");
    Acknowledgement::answering(raw, header(), AcknowledgementCode::Rejected, text)
}

#[test]
fn round_trips_each_answer() {
    for (code, text) in [
        (AcknowledgementCode::Accepted, "AA"),
        (AcknowledgementCode::Error, "AE"),
        (AcknowledgementCode::Rejected, "AR"),
    ] {
        let ack = Acknowledgement { code, ..accepted() };
        let raw = ack.encode();
        assert!(
            raw.contains(&format!("\rMSA|{text}|MSG00001|Filed")),
            "{raw}"
        );
        assert!(raw.contains("||ACK^V04^ACK|MSG00001|P|2.5.1\r"), "{raw}");
        assert_eq!(Acknowledgement::decode(&raw), Ok(ack));
    }
    let silent = Acknowledgement {
        text: None,
        ..accepted()
    };
    assert_eq!(Acknowledgement::decode(&silent.encode()), Ok(silent));
}

#[test]
fn quotes_back_the_message_it_answers() {
    let ack = Acknowledgement::answering(
        &adt().encode(),
        header(),
        AcknowledgementCode::Accepted,
        None,
    );
    assert_eq!(ack.control_id, "MSG00001");
    assert_eq!(ack.event, "A01");
    assert_eq!(ack.code, AcknowledgementCode::Accepted);
    assert_eq!(ack.header, header());
    assert_eq!(ack.text, None);

    let other = format!("{MSH}SIU^S12^SIU_S12|SCHED-9|P|2.5.1");
    assert_eq!(answer(&other).control_id, "SCHED-9");
    assert_eq!(answer(&other).event, "S12");
}

/// The message nobody could read is the one whose sender most needs to know which it was.
#[test]
fn answers_a_message_that_could_not_be_read() {
    let broken = message(&[&format!("\u{feff}\r{MSH}ADT^A01|C7|P|2.5.1"), "PI"]);
    assert_eq!(answer(&broken).control_id, "C7");
    assert_eq!(answer(&broken).event, "A01");

    for raw in ["not a message at all", ""] {
        let ack = answer(raw);
        assert_eq!(ack.control_id, "");
        assert_eq!(ack.event, "");
        assert_eq!(ack.text, some("Could not parse"));
        assert_eq!(Acknowledgement::decode(&ack.encode()), Ok(ack));
    }
}

/// A registry gives its reasons in segments of their own, because its layout has no text in MSA.
#[test]
fn says_why_a_registry_did_not_take_it() {
    let raw = message(&[
        &format!("{MSH}ACK^V04^ACK|C9|P|2.5.1"),
        "MSA|AE|MSG00001",
        "ERR||PID^1^5|101^Required field missing^HL70357|E||||The patient has no name",
        "ERR||RXA^1^9|101^Required field missing^HL70357|E",
        "ERR||PID^1^8|103|E",
        "ERR||PID^1^2||W",
    ]);
    let read = Acknowledgement::decode(&raw).unwrap();
    assert_eq!(read.code, AcknowledgementCode::Error);
    assert_eq!(
        read.text,
        some("The patient has no name\nRequired field missing\n103")
    );

    let raw = edit(&raw, "|MSG00001", "|MSG00001|Not filed");
    assert_eq!(
        Acknowledgement::decode(&raw).unwrap().text,
        some("Not filed\nThe patient has no name\nRequired field missing\n103")
    );
}

#[test]
fn refuses_what_does_not_say_what_became_of_a_message() {
    let raw = accepted().encode();
    for (code, says) in [
        ("ZZ", "MSA-1 is ZZ, which is not an acknowledgement code."),
        ("", "MSA-1 is empty, which is not an acknowledgement code."),
    ] {
        let raw = edit(&raw, "MSA|AA", &format!("MSA|{code}"));
        assert_eq!(error_of(Acknowledgement::decode(&raw)), says);
    }
    assert_eq!(
        error_of(Acknowledgement::decode(&adt().encode())),
        "This message has no MSA segment."
    );
    assert_eq!(Acknowledgement::decode("MSA|AA"), Err(Error::NotMsh));
    let raw = edit(&raw, "20260814093000+0000", "soon");
    let refused = Err(Error::NotATime("soon".into()));
    assert_eq!(Acknowledgement::decode(&raw), refused);
}
