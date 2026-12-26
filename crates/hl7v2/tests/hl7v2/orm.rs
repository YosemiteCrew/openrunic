use openrunic_hl7v2::{Error, OrmMessage, OrmOrder};

use crate::support::{
    MSH, PID, adt, at, coded, edit, error_of, header, message, patient, provider, segment, some,
    sparse_patient, visit,
};

fn orm() -> OrmMessage {
    OrmMessage {
        header: header(),
        patient: patient(),
        visit: Some(visit()),
        orders: vec![
            OrmOrder {
                placer_order_number: "ORD-10".into(),
                filler_order_number: some("LAB-10"),
                order_control: "NW".into(),
                service: coded("24323-8", "Comprehensive metabolic panel", "LN"),
                requested_at: at("2026-08-14T09:05:00Z"),
                ordering_provider: provider("NPI-1234", "Clinician"),
                priority: some("S"),
                notes: vec!["Fasting".into(), "Left arm".into()],
            },
            OrmOrder {
                placer_order_number: "ORD-11".into(),
                order_control: "CA".into(),
                service: coded("58410-2", "Complete blood count", "LN"),
                ..OrmOrder::default()
            },
        ],
    }
}

fn orders(segments: &[&str]) -> Vec<OrmOrder> {
    let msh = format!("{MSH}ORM^O01^ORM_O01|C1|P|2.5.1");
    let before = [msh.as_str(), PID];
    let all: Vec<_> = before.iter().chain(segments).copied().collect();
    OrmMessage::decode(&message(&all)).unwrap().orders
}

#[test]
fn round_trips_a_new_order_and_a_cancelled_one() {
    assert_eq!(OrmMessage::decode(&orm().encode()), Ok(orm()));

    let sparse = OrmMessage {
        patient: sparse_patient(),
        visit: None,
        orders: vec![OrmOrder {
            placer_order_number: "ORD-1".into(),
            order_control: "NW".into(),
            service: coded("X", "", ""),
            ..OrmOrder::default()
        }],
        ..orm()
    };
    assert_eq!(OrmMessage::decode(&sparse.encode()), Ok(sparse));
}

/// The priority is the sixth part of its field. In the first a laboratory reads it as how many to
/// do, and an order wanted immediately waits its turn.
#[test]
fn puts_everything_where_the_standard_says() {
    let raw = orm().encode();
    let (_, orders) = raw.split_once("\rORC").unwrap();
    assert_eq!(
        format!("ORC{orders}"),
        message(&[
            "ORC|NW|ORD-10|LAB-10||||||20260814090500+0000|||NPI-1234^Clinician",
            "OBR|1|ORD-10|LAB-10|24323-8^Comprehensive metabolic panel^LN||20260814090500+0000||||||||||NPI-1234^Clinician|||||||||||^^^^^S",
            "NTE|1||Fasting",
            "NTE|2||Left arm",
            "ORC|CA|ORD-11",
            "OBR|2|ORD-11||58410-2^Complete blood count^LN",
        ])
    );
    assert_eq!(segment(&raw, "MSH", 0).field(9), "ORM^O01^ORM_O01");
    // Only a registry asks whose number it is.
    assert_eq!(segment(&raw, "PID", 0).field(3), "OR-100482^^^^MR");
}

#[test]
fn a_note_belongs_to_the_order_before_it() {
    let read = orders(&[
        "NTE|1||About nothing yet",
        "ORC|NW|ORD-1^PRACTICE|LAB-1^LAB",
        "OBR|1|ORD-1||A",
        "OBR|2|ORD-1||SECOND",
        "NTE|1||About A",
        "ORC|CA|ORD-2",
        "NTE|1||About an order with nothing in it",
    ]);
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].placer_order_number, "ORD-1");
    assert_eq!(read[0].filler_order_number, some("LAB-1"));
    assert_eq!(read[0].service, coded("A", "", ""));
    assert_eq!(read[0].notes, ["About A"]);
    assert_eq!(read[1].order_control, "CA");
    assert_eq!(read[1].service, coded("", "", ""));
    assert_eq!(read[1].notes, ["About an order with nothing in it"]);
}

#[test]
fn refuses_what_it_cannot_read() {
    assert_eq!(
        error_of(OrmMessage::decode(&adt().encode())),
        "Expected an ORM message, received ADT."
    );
    let raw = edit(
        &orm().encode(),
        "||||||20260814090500+0000|||",
        "||||||soon|||",
    );
    assert_eq!(
        OrmMessage::decode(&raw),
        Err(Error::NotATime("soon".into()))
    );
}
