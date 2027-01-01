//! What is written down about whoever has read or changed something.

use openrunic_api_orders::{
    imaging::StudyAnswer, orders::OrderAnswer, path, results::ReportAnswer,
    specimens::SpecimenAnswer,
};
use openrunic_database::tables::{
    clinical::Immunization,
    inbox::Task,
    orders::{DiagnosticReport, ImagingStudy, ResultObservation, ServiceRequest, Specimen},
    records::AuditEvent,
};
use openrunic_hl7v2::AcknowledgementCode;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Chart, Clinic, answer_about, just, message_about, told, with};

/// What is written down while something is done.
struct Reader<'a> {
    clinic: &'a Clinic,
    read: usize,
}

impl<'a> Reader<'a> {
    async fn of(clinic: &'a Clinic) -> Self {
        let read = clinic.demo.trail().await.unwrap().len();
        Self { clinic, read }
    }

    /// The new entries, all of which are about something the doctor did.
    async fn new_entries(&mut self) -> Vec<AuditEvent> {
        let trail = self.clinic.demo.trail().await.unwrap();
        let new = trail[self.read..].to_vec();
        self.read = trail.len();
        for entry in &new {
            assert_eq!(entry.actor_id, self.clinic.doctor().user.to_string());
            assert_eq!(entry.outcome, "success");
        }
        new
    }

    /// The new entries about changes. Those about reading are left out.
    async fn changes(&mut self) -> Vec<Value> {
        let reads = ["chart.access", "phi.read"];
        let entries = self.new_entries().await.into_iter();
        entries
            .filter(|entry| !reads.contains(&entry.action.as_str()))
            .map(|entry| said(&entry))
            .collect()
    }
}

/// What an entry says apart from when it was written, by whom, and during which request. The names of the
/// fields are in the order of the alphabet.
fn said(entry: &AuditEvent) -> Value {
    let mut metadata = entry.metadata.clone().unwrap();
    for name in ["method", "path", "requestId"] {
        metadata.as_object_mut().unwrap().remove(name);
    }
    if let Some(fields) = metadata.get_mut("fields").and_then(Value::as_array_mut) {
        fields.sort_by_key(|field| field.as_str().map(str::to_owned));
    }
    json!({
        "action": entry.action,
        "target": entry.target_type,
        "id": entry.target_id,
        "patient": entry.patient_id,
        "visit": entry.encounter_id,
        "metadata": metadata,
    })
}

/// Every column that a new row was given a value for, by whoever added it or by the table. Those that say
/// which row it is and when it was written are not among them.
fn columns(row: &impl Serialize) -> Vec<String> {
    let row = json!(row);
    let names = row.as_object().unwrap().keys().cloned();
    let mut names: Vec<_> = names
        .filter(|name| !["id", "tenantId", "createdAt", "updatedAt"].contains(&name.as_str()))
        .collect();
    names.sort_unstable();
    names
}

/// An entry about a row in this chart.
fn about(chart: Chart, action: &str, target: &str, id: Uuid, metadata: Value) -> Value {
    json!({
        "action": action,
        "target": target,
        "id": id,
        "patient": chart.patient,
        "visit": null,
        "metadata": metadata,
    })
}

#[tokio::test]
async fn whoever_adds_something_leaves_an_entry_that_says_what_was_entered() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let mut reader = Reader::of(&clinic).await;

    let seen = json!({ "encounterId": testina.visit });
    let new = with(testina.new_order(), seen);
    let order: OrderAnswer = told(&doctor.post(path::ORDERS, &new).await, 201);
    let fields = columns(&clinic.row::<ServiceRequest>(order.id).await);
    let noted = json!({ "fields": fields, "status": "DRAFT", "code": "58410-2" });
    let entry = about(testina, "order.created", "ServiceRequest", order.id, noted);
    let entry = with(entry, json!({ "visit": testina.visit }));
    assert_eq!(reader.changes().await, [entry]);

    let new = testina.new_specimen();
    let specimen: SpecimenAnswer = told(&doctor.post(path::SPECIMENS, &new).await, 201);
    let fields = columns(&clinic.row::<Specimen>(specimen.id).await);
    let noted = json!({ "fields": fields, "status": "AVAILABLE" });
    let entry = about(testina, "specimen.created", "Specimen", specimen.id, noted);
    assert_eq!(reader.changes().await, [entry]);

    // What was measured belongs to the report, and has no entry of its own.
    let analyte = json!({
        "sequence": 0,
        "code": "718-7",
        "display": "Haemoglobin",
        "effectiveAt": "2026-08-12T08:00:00.000Z",
    });
    let more = json!({ "abnormalFlag": "CRITICAL", "results": [analyte] });
    let new = with(testina.new_report(), more);
    let report: ReportAnswer = told(&doctor.post(path::RESULTS, &new).await, 201);
    let fields = columns(&clinic.row::<DiagnosticReport>(report.id).await);
    let noted = json!({ "fields": fields, "status": "FINAL", "abnormalFlag": "CRITICAL" });
    let entry = about(
        testina,
        "result.created",
        "DiagnosticReport",
        report.id,
        noted,
    );
    // Whoever has just sent it has not been shown anything they did not know.
    let entries = reader.new_entries().await;
    assert_eq!(entries.iter().map(said).collect::<Vec<_>>(), [entry]);

    let new = testina.new_study("1.2.840.99999.1");
    let study: StudyAnswer = told(&doctor.post(path::IMAGING_STUDIES, &new).await, 201);
    let noted = json!({ "fields": columns(&clinic.row::<ImagingStudy>(study.id).await) });
    let entry = about(testina, "result.created", "ImagingStudy", study.id, noted);
    assert_eq!(reader.changes().await, [entry]);
}

#[tokio::test]
async fn whoever_changes_something_leaves_an_entry_that_says_what_and_from_where_to_where() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let order: ServiceRequest = clinic.add(testina.new_order(), json!({})).await;
    let taken = json!({ "collectedAt": "2026-08-12T08:00:00.000Z" });
    let specimen: Specimen = clinic.add(testina.new_specimen(), taken).await;
    let study = told::<StudyAnswer>(
        &doctor
            .post(path::IMAGING_STUDIES, &testina.new_study("1.2.3"))
            .await,
        201,
    );
    let mut reader = Reader::of(&clinic).await;

    let of_the_order = |noted: Value| {
        let noted = with(json!({ "code": "58410-2" }), noted);
        about(testina, "order.updated", "ServiceRequest", order.id, noted)
    };
    let of_the_specimen =
        |noted| about(testina, "specimen.updated", "Specimen", specimen.id, noted);
    let (order, specimen) = (order.id, specimen.id);

    let answer = doctor
        .patch(&path::order(order), &json!({ "priority": "STAT" }))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(
        reader.changes().await,
        [of_the_order(json!({ "fields": ["priority"] }))]
    );

    for (step, from, to, fields) in [
        (
            path::sign_order(order),
            "DRAFT",
            "SIGNED",
            json!(["status"]),
        ),
        (
            path::transmit_order(order),
            "SIGNED",
            "TRANSMITTED",
            json!(["status", "transmittedAt"]),
        ),
        (
            path::cancel_order(order),
            "TRANSMITTED",
            "CANCELLED",
            json!(["status"]),
        ),
    ] {
        assert_eq!(just(&doctor, &step).await.status, 200);
        let noted = json!({ "fields": fields, "statusFrom": from, "statusTo": to });
        assert_eq!(reader.changes().await, [of_the_order(noted)]);
    }

    assert_eq!(
        just(&doctor, &path::receive_specimen(specimen))
            .await
            .status,
        200
    );
    let noted = json!({ "fields": ["receivedAt"] });
    assert_eq!(reader.changes().await, [of_the_specimen(noted)]);

    let reason = json!({ "rejectionReason": "Haemolysed on arrival." });
    let answer = doctor.post(&path::reject_specimen(specimen), &reason).await;
    assert_eq!(answer.status, 200, "{answer}");
    let noted = json!({
        "fields": ["rejectionReason", "status"],
        "statusFrom": "AVAILABLE",
        "statusTo": "UNSATISFACTORY",
    });
    assert_eq!(reader.changes().await, [of_the_specimen(noted)]);

    let change = json!({ "numberOfSeries": 4 });
    let answer = doctor.patch(&path::imaging_study(study.id), &change).await;
    assert_eq!(answer.status, 200, "{answer}");
    let noted = json!({ "fields": ["numberOfSeries"] });
    let entry = about(testina, "result.updated", "ImagingStudy", study.id, noted);
    assert_eq!(reader.changes().await, [entry]);
}

#[tokio::test]
async fn signing_a_report_off_is_written_down_with_every_task_that_ended() {
    let clinic = Clinic::open().await;
    let testina = clinic.testina;
    let critical = json!({ "abnormalFlag": "CRITICAL" });
    let report: DiagnosticReport = clinic.add(testina.new_report(), critical).await;
    let new = testina.new_task(report.id);
    let one: Task = clinic.add(new.clone(), json!({})).await;
    let two: Task = clinic.add(new, json!({ "status": "ON_HOLD" })).await;
    let mut reader = Reader::of(&clinic).await;

    let note = json!({ "reviewNote": "Called the patient." });
    let step = path::review_result(report.id);
    assert_eq!(clinic.doctor().post(&step, &note).await.status, 200);
    let fields = ["reviewNote", "reviewedAt", "reviewedById"];
    let noted = json!({ "fields": fields, "abnormalFlag": "CRITICAL" });
    let signed = about(
        testina,
        "result.updated",
        "DiagnosticReport",
        report.id,
        noted,
    );
    let ended = |task: &Task, from: &str| {
        let noted = json!({
            "type": "RESULT",
            "fields": ["completedAt", "completedById", "outcome", "status"],
            "statusFrom": from,
            "statusTo": "DONE",
        });
        about(testina, "task.updated", "Task", task.id, noted)
    };
    let expected = [signed, ended(&one, "OPEN"), ended(&two, "ON_HOLD")];
    assert_eq!(reader.changes().await, expected);
}

#[tokio::test]
async fn what_the_registry_was_told_and_what_it_answered_is_written_down() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let one: Immunization = clinic.add(testina.new_dose(), json!({})).await;
    let two: Immunization = clinic.add(testina.new_dose(), json!({})).await;
    // Naming one of them twice does not make a third of it.
    let doses = [one.id, two.id, one.id];
    let mut reader = Reader::of(&clinic).await;

    let asked = message_about(&doses);
    assert_eq!(
        doctor.post(path::REGISTRY_MESSAGE, &asked).await.status,
        200
    );
    let noted = json!({ "controlId": "MSG-000114", "doses": 3 });
    let built = about(
        testina,
        "registry.message.built",
        "Patient",
        testina.patient,
        noted,
    );
    assert_eq!(reader.changes().await, [built]);

    let answered = |action: &str, noted: Value| {
        json!({
            "action": action,
            "target": "RegistryMessage",
            "id": "MSG-000114",
            "patient": null,
            "visit": null,
            "metadata": noted,
        })
    };
    let pass_on = async |code, text| {
        let answer = answer_about(&doses, code, text);
        let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
        assert_eq!(answer.status, 200, "{answer}");
    };
    pass_on(AcknowledgementCode::Error, None).await;
    let noted = json!({ "code": "AE", "doses": 3 });
    assert_eq!(
        reader.changes().await,
        [answered("registry.rejected", noted)]
    );
    pass_on(AcknowledgementCode::Rejected, Some("Unknown facility")).await;
    let noted = json!({ "code": "AR", "doses": 3, "text": "Unknown facility" });
    assert_eq!(
        reader.changes().await,
        [answered("registry.rejected", noted)]
    );

    pass_on(AcknowledgementCode::Accepted, None).await;
    let at = "2026-08-15T10:00:00.000Z";
    let mark = |dose| {
        let noted = json!({ "fields": ["reportedToRegistryAt"] });
        about(testina, "immunisation.updated", "Immunization", dose, noted)
    };
    let noted = json!({ "code": "AA", "doses": 3, "reportedAt": at });
    let expected = [
        mark(one.id),
        mark(two.id),
        answered("registry.reported", noted),
    ];
    assert_eq!(reader.changes().await, expected);
}

/// What else there is about an order decides how far it has got. Nobody is shown it, so nobody is said to have read it.
#[tokio::test]
async fn what_an_order_still_waits_for_is_found_out_without_showing_any_report() {
    let clinic = Clinic::open().await;
    let testina = clinic.testina;
    let resulted = json!({ "status": "RESULTED" });
    let order: ServiceRequest = clinic.add(testina.new_order(), resulted).await;
    let about_it = json!({ "serviceRequestId": order.id, "status": "PRELIMINARY" });
    let other: DiagnosticReport = clinic.add(testina.new_report(), about_it).await;
    let about_it = json!({ "serviceRequestId": order.id });
    let wrong: DiagnosticReport = clinic.add(testina.new_report(), about_it).await;
    let mut reader = Reader::of(&clinic).await;

    let address = path::result(wrong.id);
    let taken_back = json!({ "status": "ENTERED_IN_ERROR" });
    told::<ReportAnswer>(&clinic.doctor().patch(&address, &taken_back).await, 200);
    let now: ServiceRequest = clinic.row(order.id).await;
    assert_eq!(json!(now.status), json!("IN_PROGRESS"));
    let entries = reader.new_entries().await;
    let done: Vec<_> = entries.iter().map(|entry| entry.action.as_str()).collect();
    assert!(done.contains(&"order.updated"), "{done:?}");
    for entry in &entries {
        let said = said(entry).to_string();
        assert!(!said.contains(&other.id.to_string()), "{said}");
    }
}

#[tokio::test]
async fn whoever_reads_a_chart_leaves_an_entry_that_says_what_they_saw() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let report: DiagnosticReport = clinic.add(testina.new_report(), json!({})).await;
    let analyte = json!({
        "diagnosticReportId": report.id,
        "patientId": testina.patient,
        "sequence": 0,
        "code": "718-7",
        "display": "Haemoglobin",
        "effectiveAt": "2026-08-12T08:00:00.000Z",
    });
    let analyte: ResultObservation = clinic.add(analyte, json!({})).await;
    let mut reader = Reader::of(&clinic).await;

    let target = |of: &str, id: Uuid| json!({ "type": of, "id": id, "patientId": testina.patient });
    // The report itself says how many analytes there are and which of them is the worst, so it is read with them.
    let targets = [
        target("DiagnosticReport", report.id),
        target("ResultObservation", analyte.id),
    ];
    for address in [path::analytes(report.id), path::result(report.id)] {
        assert_eq!(doctor.get(&address).await.status, 200);
        let entries = reader.new_entries().await;
        let [opened, read] = &entries[..] else {
            panic!("{entries:?}");
        };
        assert_eq!(opened.action, "chart.access");
        assert_eq!(opened.patient_id, Some(testina.patient));
        assert_eq!(read.action, "phi.read");
        assert_eq!(read.patient_id, Some(testina.patient));
        let noted = json!({ "targetCount": 2, "targets": targets });
        assert_eq!(said(read)["metadata"], noted);
    }
}
