//! Whom a message is about. All four types say it the same way, and before anything else about them.

use openrunic_hl7v2::{AdtMessage, Error, OrmMessage, OruMessage, Patient, VxuMessage};

use crate::support::{MSH, PID, error_of, message};

type Read = Result<Patient, Error>;

/// The patient in these segments, in a message of each type.
fn patients(segments: &[&str]) -> [Read; 4] {
    let raw = |kind: &str| {
        let msh = format!("{MSH}{kind}|C1|P|2.5.1");
        message(&[&[msh.as_str()], segments].concat())
    };
    [
        AdtMessage::decode(&raw("ADT^A04^ADT_A01")).map(|read| read.patient),
        OruMessage::decode(&raw("ORU^R01^ORU_R01")).map(|read| read.patient),
        OrmMessage::decode(&raw("ORM^O01^ORM_O01")).map(|read| read.patient),
        VxuMessage::decode(&raw("VXU^V04^VXU_V04")).map(|read| read.patient),
    ]
}

/// The same of all four types.
fn each(read: &Read) -> [Read; 4] {
    std::array::from_fn(|_| read.clone())
}

fn named(mrn: &str, family_name: &str, given_name: &str) -> Patient {
    Patient {
        mrn: mrn.into(),
        family_name: family_name.into(),
        given_name: given_name.into(),
        ..Patient::default()
    }
}

/// Whoever files it would have to guess, and a chart with nobody's name on it is found by nobody.
#[test]
fn refuses_a_message_that_does_not_say_whom_it_is_about() {
    let no_patient = each(&Err(Error::NoPatient));
    for segments in [
        &[][..],
        &["PID|1"],
        &["PID|1", "PID|2"],
        &["PID|1||^^^^MR||^^Q"],
        // Some senders fill what they do not know with blanks.
        &["PID|1|| || ^ "],
        // Many people were born on that day.
        &["PID|1||||||19500302"],
    ] {
        assert_eq!(patients(segments), no_patient, "{segments:?}");
    }
    let [read, ..] = patients(&[]);
    assert_eq!(
        error_of(read),
        "This message does not say which patient it is about, or says it too late."
    );
}

/// A visit, an order, a result or a dose that comes before the patient can be somebody else's.
#[test]
fn refuses_what_is_said_before_the_patient_is_named() {
    let no_patient = each(&Err(Error::NoPatient));
    let theirs = each(&Ok(named("MRN123", "Nullsson", "Placeholder")));
    for first in [
        "PV1|1|I|WARD-1",
        "ORC|RE|ORD-1",
        "OBR|1|ORD-1||A",
        "OBX|1|NM|A1||1",
        "RXA|0|1|20251012||150",
    ] {
        assert_eq!(patients(&[first, PID]), no_patient, "{first}");
        assert_eq!(
            patients(&["PID|1", first, PID]),
            each(&Err(Error::SecondPatient)),
            "{first}"
        );
        assert_eq!(patients(&[PID, first]), theirs, "{first}");
    }
}

/// To find the chart is the work of whoever files the message, and a name can be enough for that.
#[test]
fn reads_a_patient_with_only_a_name_or_only_a_number() {
    for (pid, patient) in [
        ("PID|1||||Nullsson", named("", "Nullsson", "")),
        ("PID|1||||^Placeholder", named("", "", "Placeholder")),
        ("PID|1||MRN123", named("MRN123", "", "")),
    ] {
        assert_eq!(patients(&[pid]), each(&Ok(patient)), "{pid}");
    }
}

/// Neither has a number, and the results of the son would be read as those of his father.
#[test]
fn tells_two_people_of_one_name_apart_by_the_day_they_were_born() {
    let father = "PID|1||||Nullsson^Placeholder||19500302";
    let son = "PID|2||||Nullsson^Placeholder||19800302";
    assert_eq!(
        patients(&[father, "OBR|1|ORD-1||A", son, "OBR|2|ORD-2||A"]),
        each(&Err(Error::SecondPatient))
    );
    // A time after it makes it no other day.
    for again in [father, &format!("{father}0815")] {
        let read = patients(&[father, "OBR|1|ORD-1||A", again, "OBR|2|ORD-2||A"]);
        assert!(read.iter().all(Result::is_ok), "{read:?}");
    }
}

/// A number says who it is. Without one, whoever has no date can be the other of the two.
#[test]
fn a_date_of_birth_that_is_left_out_makes_nobody_a_second_patient_when_there_is_a_number() {
    let [father, son, dateless] = ["19500302", "19800302", ""]
        .map(|born| ["PID|1||", "||Nullsson^Placeholder||", born].concat());
    let of = |number: &str, people: &[&String]| {
        let people: Vec<_> = people
            .iter()
            .map(|pid| pid.replacen("||||", &format!("||{number}||"), 1))
            .collect();
        let segments: Vec<_> = people.iter().map(String::as_str).collect();
        patients(&segments)
    };
    for repeated in [[&father, &dateless], [&dateless, &father]] {
        let read = of("OR-1", &repeated);
        assert!(read.iter().all(Result::is_ok), "{read:?}");
        assert_eq!(of("", &repeated), each(&Err(Error::SecondPatient)));
    }
    // One in between does not hide that there are two.
    let two = of("OR-1", &[&father, &dateless, &son]);
    assert_eq!(two, each(&Err(Error::SecondPatient)));
}

/// The same field can carry a social security number or a driving licence, and in any order.
#[test]
fn of_several_numbers_the_one_that_is_marked_as_a_medical_record_number_is_read() {
    for (numbers, mrn) in [
        ("111^^^^SS~OR-1^^^LAB^MR", "OR-1"),
        ("OR-1^^^^MR~111^^^^SS", "OR-1"),
        ("OR-1^^^^MR~OR-2^^^^MR", "OR-1"),
        // A number of another kind is no better than none.
        ("111^^^^SS~^^^^MR", ""),
        ("111^^^^SS~222^^^^DL", "111"),
        ("111~OR-1", "111"),
    ] {
        let read = patients(&[&format!("PID|1||{numbers}||Nullsson^Placeholder")]);
        let patient = named(mrn, "Nullsson", "Placeholder");
        assert_eq!(read, each(&Ok(patient)), "{numbers}");
    }
}

#[test]
fn tells_patients_apart_by_the_number_that_is_read() {
    let first = "PID|1||111^^^^SS~OR-1^^^^MR||Nullsson^Placeholder";
    for (second, outcome) in [
        (
            "PID|2||111^^^^SS~OR-2^^^^MR||Nullsson^Placeholder",
            Err(Error::SecondPatient),
        ),
        (
            "PID|2||OR-1^^^^MR||Nullsson^Placeholder",
            Ok(named("OR-1", "Nullsson", "Placeholder")),
        ),
    ] {
        assert_eq!(patients(&[first, second]), each(&outcome), "{second}");
    }
}
