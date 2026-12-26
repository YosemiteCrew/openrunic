use openrunic_hl7v2::{CodedValue, Error, ObservationRequest, ObservationResult, OruMessage};

use crate::support::{
    MSH, PID, adt, at, coded, edit, error_of, header, message, patient, provider, segment, some,
    sparse_patient, visit,
};

fn oru() -> OruMessage {
    let glucose = ObservationResult {
        value_type: "NM".into(),
        identifier: coded("2345-7", "Glucose", "LN"),
        value: "6.2".into(),
        units: some("mmol/L"),
        reference_range: some("3.9-5.5"),
        abnormal_flag: some("H"),
        status: "F".into(),
        observed_at: at("2026-07-01T10:05:00Z"),
        notes: vec!["Haemolysed sample".into(), "Repeat advised".into()],
    };
    let ketones = ObservationResult {
        value_type: "ST".into(),
        identifier: coded("5811-5", "Ketones", "LN"),
        value: "negative".into(),
        status: "F".into(),
        ..ObservationResult::default()
    };
    let haemoglobin = ObservationResult {
        value_type: "NM".into(),
        identifier: coded("718-7", "Haemoglobin", "LN"),
        value: "13.4".into(),
        units: some("g/dL"),
        status: "P".into(),
        ..ObservationResult::default()
    };
    OruMessage {
        header: header(),
        patient: patient(),
        visit: Some(visit()),
        orders: vec![
            ObservationRequest {
                placer_order_number: "ORD-1".into(),
                filler_order_number: some("LAB-1"),
                service: coded("24323-8", "Comprehensive metabolic panel", "LN"),
                requested_at: at("2026-07-01T08:00:00Z"),
                observed_at: at("2026-07-01T10:00:00Z"),
                ordering_provider: provider("NPI-1234", "Clinician"),
                results: vec![glucose, ketones],
            },
            ObservationRequest {
                placer_order_number: "ORD-2".into(),
                service: coded("58410-2", "Complete blood count", "LN"),
                results: vec![haemoglobin],
                ..ObservationRequest::default()
            },
        ],
    }
}

/// The orders in a message with this patient and these segments after them.
fn orders(segments: &[&str]) -> Result<Vec<ObservationRequest>, Error> {
    let msh = format!("{MSH}ORU^R01^ORU_R01|C1|P|2.5.1");
    let before = [msh.as_str(), PID];
    let all: Vec<_> = before.iter().chain(segments).copied().collect();
    OruMessage::decode(&message(&all)).map(|read| read.orders)
}

/// The results of the only order in it.
fn results(segments: &[&str]) -> Vec<ObservationResult> {
    let mut orders = orders(segments).unwrap();
    assert_eq!(orders.len(), 1);
    orders.remove(0).results
}

#[test]
fn round_trips_orders_with_their_results_and_notes() {
    assert_eq!(OruMessage::decode(&oru().encode()), Ok(oru()));

    let sparse = OruMessage {
        patient: sparse_patient(),
        visit: None,
        orders: vec![ObservationRequest {
            placer_order_number: "ORD-1".into(),
            service: coded("X", "", ""),
            results: vec![ObservationResult {
                value_type: "NM".into(),
                identifier: coded("Y", "", ""),
                value: "1".into(),
                status: "F".into(),
                ..ObservationResult::default()
            }],
            ..ObservationRequest::default()
        }],
        ..oru()
    };
    assert_eq!(OruMessage::decode(&sparse.encode()), Ok(sparse));
}

#[test]
fn puts_everything_where_the_standard_says() {
    let raw = oru().encode();
    let (_, orders) = raw.split_once("\rOBR").unwrap();
    assert_eq!(
        format!("OBR{orders}"),
        message(&[
            "OBR|1|ORD-1|LAB-1|24323-8^Comprehensive metabolic panel^LN||20260701080000+0000|20260701100000+0000|||||||||NPI-1234^Clinician",
            "OBX|1|NM|2345-7^Glucose^LN||6.2|mmol/L|3.9-5.5|H|||F|||20260701100500+0000",
            "NTE|1||Haemolysed sample",
            "NTE|2||Repeat advised",
            "OBX|2|ST|5811-5^Ketones^LN||negative||||||F",
            "OBR|2|ORD-2||58410-2^Complete blood count^LN",
            "OBX|1|NM|718-7^Haemoglobin^LN||13.4|g/dL|||||P",
        ])
    );
    assert_eq!(segment(&raw, "MSH", 0).field(9), "ORU^R01^ORU_R01");
    // Only a registry asks whose number it is.
    assert_eq!(segment(&raw, "PID", 0).field(3), "OR-100482^^^^MR");
}

/// Filing a result under the previous order is a wrong value on the right patient.
#[test]
fn a_result_belongs_to_the_order_before_it() {
    let read = orders(&[
        "OBX|1|NM|ORPHAN||1||||||F",
        "NTE|1||About the orphan",
        "OBR|1|ORD-1||A",
        "NTE|1||About the order",
        "OBX|1|NM|A1||1||||||F",
        "ZZZ|1|local",
        "NTE|1||About A1",
        "OBR|2|ORD-2||B",
        "OBX|1|NM|B1||2||||||F",
        "OBX|2|NM|B2||3||||||F",
    ])
    .unwrap();
    let found: Vec<_> = read
        .iter()
        .flat_map(|order| {
            order.results.iter().map(|result| {
                let number = order.placer_order_number.as_str();
                (number, result.identifier.code.as_str(), result.notes.len())
            })
        })
        .collect();
    assert_eq!(
        found,
        [("ORD-1", "A1", 1), ("ORD-2", "B1", 0), ("ORD-2", "B2", 0)]
    );
    assert_eq!(read[0].results[0].notes, ["About A1"]);
}

/// A wrong value on the wrong patient, in a chart where nobody would look for it.
#[test]
fn refuses_the_results_of_a_second_patient() {
    let read = |patient: &str| {
        orders(&[
            "OBR|1|ORD-1||A",
            "OBX|1|NM|A1||1",
            patient,
            "OBR|2|ORD-2||B",
            "OBX|1|NM|B1||2",
        ])
    };
    for other in [
        "PID|1||MRN456||Nullsson^Placeholder",
        "PID|1||MRN123||Testdottir^Placeholder",
        "PID|1||MRN123||Nullsson^Ada",
        "PID|1",
    ] {
        assert_eq!(read(other), Err(Error::SecondPatient), "{other}");
    }
    assert_eq!(
        error_of(read("PID|1")),
        "This message is about more than one patient."
    );
    // Many a laboratory says who it is again before each order.
    assert_eq!(read(PID).unwrap().len(), 2);
}

/// What every real sender means by leaving it out.
#[test]
fn a_result_with_no_status_is_final() {
    let read = results(&["OBR|1|ORD-1||X", "OBX|1|NM|Y||5"]);
    assert_eq!(read[0].status, "F");
}

/// Plenty of laboratories have no code for a test of their own and send only what it is called.
#[test]
fn keeps_as_much_of_a_code_as_was_sent() {
    let order = |segment: &str| orders(&[segment]).unwrap().remove(0).service;
    assert_eq!(order("OBR|1|ORD-1||PANEL"), coded("PANEL", "", ""));
    assert_eq!(order("OBR|1|ORD-1||^Ferritin"), coded("", "Ferritin", ""));
    assert_eq!(order("OBR|1|ORD-1"), CodedValue::default());

    let read = results(&[
        "OBR|1|ORD-1||X",
        "OBX|1|NM|||6.2",
        "OBX|2|NM|^Ferritin^L||7",
    ]);
    assert_eq!(read[0].identifier, CodedValue::default());
    assert_eq!(read[1].identifier, coded("", "Ferritin", "L"));
}

#[test]
fn reads_the_unit_and_not_its_whole_description() {
    let read = results(&[
        "OBR|1|ORD-1^PRACTICE|LAB-1^LAB|X",
        "OBX|1|NM|Y||5|mg/dL^milligram per decilitre^UCUM",
        "OBX|2|NM|Y||5|^milligrams",
        "OBX|3|NM|Y||5|",
    ]);
    let units: Vec<_> = read.iter().map(|result| result.units.as_deref()).collect();
    assert_eq!(units, [Some("mg/dL"), Some("milligrams"), None]);
}

/// A number is matched on, so it is read without the name of the system that gave it.
#[test]
fn reads_both_order_numbers_the_same_way() {
    let order = orders(&["OBR|1|ORD-1^PRACTICE|LAB-1^LAB|X"])
        .unwrap()
        .remove(0);
    assert_eq!(order.placer_order_number, "ORD-1");
    assert_eq!(order.filler_order_number, some("LAB-1"));
}

#[test]
fn refuses_what_it_cannot_read() {
    assert_eq!(
        error_of(OruMessage::decode(&adt().encode())),
        "Expected an ORU message, received ADT."
    );
    let raw = oru().encode();
    for date in [
        "20260701080000+0000",
        "20260701100000+0000",
        "20260701100500+0000",
    ] {
        let raw = edit(&raw, date, "soon");
        assert_eq!(
            OruMessage::decode(&raw),
            Err(Error::NotATime("soon".into()))
        );
    }
}
