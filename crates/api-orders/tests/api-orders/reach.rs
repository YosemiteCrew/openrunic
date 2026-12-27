//! Whose records somebody gets at, on every route that leads to any.

use openrunic_api_core::{
    Method, Page, Principal,
    testing::{Answered, Person},
};
use openrunic_api_orders::{path, registry::PendingDoses, results::AnalyteAnswer, routes};
use openrunic_database::{
    Practice,
    tables::{
        Table,
        clinical::Immunization,
        orders::{DiagnosticReport, ImagingStudy, ResultObservation, ServiceRequest, Specimen},
        registration::Patient,
    },
    testing,
};
use openrunic_hl7v2::AcknowledgementCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Chart, Clinic, NOBODY, answer_about, just, message_about, records, refused, told, with, wrong,
};

/// Something somebody wants, and what they are told when they cannot have it.
struct Wish {
    method: Method,
    address: String,
    body: Value,
    /// What is said to somebody who has nothing to do with the patient.
    refusal: &'static str,
    /// The status when there is no such thing at all. A list that names nobody is empty then, and nothing is
    /// reported.
    without: u16,
}

impl Wish {
    async fn of(&self, person: &Person<'_>) -> Answered {
        match self.method {
            Method::GET => person.get(&self.address).await,
            Method::PATCH => person.patch(&self.address, &self.body).await,
            _ => person.post(&self.address, &self.body).await,
        }
    }

    fn named(&self) -> String {
        format!("{} {}", self.method, self.address)
    }
}

const NO_PATIENT: &str = "No such patient.";

/// Somebody who is expected at the annex, and has not been to any site yet.
async fn guest(clinic: &Clinic) -> Chart {
    let number = clinic.demo.id_of::<Patient>("mrn", "OR-100483");
    Chart {
        patient: number.await.unwrap(),
        ..clinic.testina
    }
}

/// Everything that can be done with what is in this chart, once each. What has to be there for it is
/// added first.
async fn wishes(practice: Practice, chart: Chart) -> Vec<Wish> {
    async fn add<T: Table>(practice: &Practice, new: Value, more: Value) -> T {
        practice.insert(&with(new, more)).await.unwrap()
    }
    let wish = |method, address, body, refusal, without| Wish {
        method,
        address,
        body,
        refusal,
        without,
    };
    let list = |of: &str| {
        let address = format!("{of}?patientId={}", chart.patient);
        wish(Method::GET, address, json!({}), NO_PATIENT, 404)
    };
    let read = |address, refusal| wish(Method::GET, address, json!({}), refusal, 404);
    let change = |address, body, refusal| wish(Method::PATCH, address, body, refusal, 404);
    let step = |address, body, refusal| wish(Method::POST, address, body, refusal, 404);
    let nothing = json!({});

    let order = async |status: &str| {
        let status = json!({ "status": status });
        let order: ServiceRequest = add(&practice, chart.new_order(), status).await;
        order.id
    };
    let (draft, signed, pended) = (
        order("DRAFT").await,
        order("SIGNED").await,
        order("PENDED").await,
    );
    let taken = json!({ "collectedAt": "2026-08-12T08:00:00.000Z" });
    let specimen: Specimen = add(&practice, chart.new_specimen(), taken).await;
    let report: DiagnosticReport = add(&practice, chart.new_report(), json!({})).await;
    let analyte = json!({
        "diagnosticReportId": report.id,
        "patientId": chart.patient,
        "sequence": 0,
        "code": "718-7",
        "display": "Haemoglobin",
        "effectiveAt": "2026-08-12T08:00:00.000Z",
    });
    add::<ResultObservation>(&practice, analyte, json!({})).await;
    let uid = format!("1.2.{}", report.id.as_u128());
    let study: ImagingStudy = add(&practice, chart.new_study(&uid), json!({})).await;
    let given = json!({ "administeredAt": "2020-01-05T09:00:00.000Z" });
    let dose: Immunization = add(&practice, chart.new_dose(), given).await;
    practice.commit().await.unwrap();

    let (no_order, no_specimen) = ("No such order.", "No such specimen.");
    let (no_report, no_study) = ("No such result report.", "No such imaging study.");
    let reason = json!({ "rejectionReason": "Mine" });
    let taken = answer_about(&[dose.id], AcknowledgementCode::Accepted, None);
    // Nothing in the demo practice is as old as this dose, so it is the only one.
    let old = format!("{}?to=2020-02-01T00:00:00.000Z", path::PENDING_DOSES);
    vec![
        list(path::ORDERS),
        read(path::order(draft), no_order),
        change(path::order(draft), json!({ "note": "Mine" }), no_order),
        step(path::sign_order(draft), nothing.clone(), no_order),
        step(path::transmit_order(signed), nothing.clone(), no_order),
        step(path::cancel_order(pended), nothing.clone(), no_order),
        list(path::SPECIMENS),
        read(path::specimen(specimen.id), no_specimen),
        change(
            path::specimen(specimen.id),
            json!({ "note": "Mine" }),
            no_specimen,
        ),
        step(
            path::receive_specimen(specimen.id),
            nothing.clone(),
            no_specimen,
        ),
        step(path::reject_specimen(specimen.id), reason, no_specimen),
        list(path::RESULTS),
        read(path::result(report.id), no_report),
        read(path::analytes(report.id), no_report),
        change(
            path::result(report.id),
            json!({ "narrative": "Mine" }),
            no_report,
        ),
        step(path::review_result(report.id), nothing, no_report),
        list(path::IMAGING_STUDIES),
        read(path::imaging_study(study.id), no_study),
        change(
            path::imaging_study(study.id),
            json!({ "description": "Mine" }),
            no_study,
        ),
        wish(Method::GET, old, json!({}), NO_PATIENT, 200),
        step(
            path::REGISTRY_MESSAGE.to_owned(),
            message_about(&[dose.id]),
            NO_PATIENT,
        ),
        wish(
            Method::POST,
            path::REGISTRY_ACKNOWLEDGEMENT.to_owned(),
            taken,
            NO_PATIENT,
            200,
        ),
    ]
}

/// Every way to add something to this chart.
fn additions(chart: Chart) -> [(&'static str, Value); 4] {
    [
        (path::ORDERS, chart.new_order()),
        (path::SPECIMENS, chart.new_specimen()),
        (path::RESULTS, chart.new_report()),
        (path::IMAGING_STUDIES, chart.new_study("1.2.840.99999.9")),
    ]
}

/// Makes sure that there is nothing for this person where there is something for others.
async fn finds_nothing(person: &Person<'_>, wishes: &[Wish]) {
    for wish in wishes {
        let answer = wish.of(person).await;
        assert_eq!(answer.status, wish.without, "{}: {answer}", wish.named());
        if wish.without == 200 {
            let said: Value = answer.json().unwrap();
            let rows = ["data", "items", "reported"].map(|name| &said[name]);
            let rows = rows.into_iter().find_map(Value::as_array);
            assert_eq!(rows, Some(&Vec::new()), "{}: {answer}", wish.named());
        }
    }
}

#[tokio::test]
async fn nobody_gets_at_the_records_of_a_patient_they_have_nothing_to_do_with() {
    let clinic = Clinic::open().await;
    let wishes = wishes(clinic.demo.open().await.unwrap(), clinic.testina).await;
    // These, and what adds something, are all the routes there are.
    assert_eq!(
        wishes.len() + additions(clinic.testina).len(),
        routes().len()
    );

    let stranger = clinic.colleague_at("RIV").await;
    let before = clinic.records().await;
    for wish in &wishes {
        let answer = wish.of(&stranger).await;
        assert_eq!(
            refused(&answer, 404).detail,
            wish.refusal,
            "{}",
            wish.named()
        );
        let entry = clinic.demo.trail().await.unwrap().pop().unwrap();
        assert_eq!(entry.action, "chart.access.denied", "{}", wish.named());
        assert_eq!(
            entry.patient_id,
            Some(clinic.testina.patient),
            "{}",
            wish.named()
        );
        assert_eq!(
            entry.actor_id,
            stranger.user.to_string(),
            "{}",
            wish.named()
        );
    }
    assert_eq!(clinic.records().await, before);

    // At the site where she has been, the same person gets all of it.
    let colleague = clinic.colleague_at("SPR").await;
    assert_eq!(colleague.user, stranger.user);
    for wish in &wishes {
        let answer = wish.of(&colleague).await;
        assert_eq!(answer.status, 200, "{}: {answer}", wish.named());
    }
}

#[tokio::test]
async fn nothing_of_another_practice_is_there() {
    let clinic = Clinic::open().await;
    let other = testing::demo(&clinic.demo.database).await.unwrap();
    let open = async || clinic.demo.database.practice(other).await.unwrap();
    let theirs = Chart::numbered(&open().await, "OR-100482").await;
    let wishes = wishes(open().await, theirs).await;
    let before = records(&open().await).await;
    finds_nothing(&clinic.doctor(), &wishes).await;
    assert_eq!(records(&open().await).await, before);
}

#[tokio::test]
async fn whoever_is_confined_to_one_chart_reaches_no_other() {
    let clinic = Clinic::open().await;
    let mut wishes = wishes(clinic.demo.open().await.unwrap(), clinic.testina).await;
    let confined = clinic.confined_to(clinic.dummonde);
    let before = clinic.records().await;
    // Whoever is only there for themselves cannot sign anything off, wherever it is.
    let review = |wish: &mut Wish| wish.address.ends_with("/review");
    let review = wishes.extract_if(.., review).collect::<Vec<_>>();
    let [review] = &review[..] else {
        panic!("there is one way to sign a report off");
    };
    let answer = review.of(&confined).await;
    assert_eq!(
        refused(&answer, 403).detail,
        "This has to be done by a member of staff."
    );

    finds_nothing(&confined, &wishes).await;
    for (address, new) in additions(clinic.testina) {
        let answer = confined.post(address, &new).await;
        assert_eq!(refused(&answer, 404).detail, NO_PATIENT, "{address}");
    }
    assert_eq!(clinic.records().await, before);
}

#[tokio::test]
async fn a_patient_sees_their_own_results_pictures_and_doses() {
    let clinic = Clinic::open().await;
    let testina = clinic.demo.signed_in_as("patient-portal");
    assert_eq!(testina.user, clinic.testina.patient);
    let theirs = |wishes: Vec<Wish>| {
        let shown = [path::RESULTS, path::IMAGING_STUDIES, path::PENDING_DOSES];
        let is_shown = |wish: &Wish| {
            let reads = wish.method == Method::GET;
            reads && shown.iter().any(|path| wish.address.starts_with(path))
        };
        let wishes: Vec<_> = wishes
            .into_iter()
            .filter(|wish| is_shown(wish) || wish.address == path::REGISTRY_MESSAGE)
            .collect();
        assert_eq!(wishes.len(), 7);
        wishes
    };
    let own = wishes(clinic.demo.open().await.unwrap(), clinic.testina).await;
    let other = wishes(clinic.demo.open().await.unwrap(), clinic.dummonde).await;
    for wish in theirs(own) {
        let answer = wish.of(&testina).await;
        assert_eq!(answer.status, 200, "{}: {answer}", wish.named());
    }
    // They were given more than one dose, and see no other.
    let doses: PendingDoses = told(&testina.get(path::PENDING_DOSES).await, 200);
    let whose: Vec<_> = doses.items.iter().map(|dose| dose.patient_id).collect();
    assert_eq!(whose, [testina.user; 2]);

    let mut others = theirs(other);
    others.retain(|wish| wish.address.split('?').next() != Some(path::PENDING_DOSES));
    finds_nothing(&testina, &others).await;
}

#[tokio::test]
async fn a_list_that_would_show_a_stranger_shows_nothing() {
    let clinic = Clinic::open().await;
    clinic
        .add::<ImagingStudy>(clinic.testina.new_study("1.2.3"), json!({}))
        .await;
    let stranger = clinic.colleague_at("RIV").await;
    let guest = guest(&clinic).await.patient;
    for list in [
        path::ORDERS,
        path::SPECIMENS,
        path::RESULTS,
        path::IMAGING_STUDIES,
        path::PENDING_DOSES,
    ] {
        assert_eq!(
            refused(&stranger.get(list).await, 404).detail,
            NO_PATIENT,
            "{list}"
        );
        if list != path::PENDING_DOSES {
            // Those they have to do with are there as soon as they ask for them.
            let answer = stranger.get(&format!("{list}?patientId={guest}")).await;
            assert_eq!(answer.status, 200, "{answer}");
        }
    }
}

#[tokio::test]
async fn one_dose_out_of_reach_keeps_the_whole_answer_of_the_registry_back() {
    let clinic = Clinic::open().await;
    let stranger = clinic.colleague_at("RIV").await;
    let guest = guest(&clinic).await;
    let theirs: Immunization = clinic.add(guest.new_dose(), json!({})).await;
    let hers: Immunization = clinic.add(clinic.testina.new_dose(), json!({})).await;

    let both = answer_about(&[theirs.id, hers.id], AcknowledgementCode::Accepted, None);
    let before = clinic.records().await;
    let answer = stranger.post(path::REGISTRY_ACKNOWLEDGEMENT, &both).await;
    assert_eq!(refused(&answer, 404).detail, NO_PATIENT);
    assert_eq!(clinic.records().await, before);

    let one = answer_about(&[theirs.id], AcknowledgementCode::Accepted, None);
    let answer = stranger.post(path::REGISTRY_ACKNOWLEDGEMENT, &one).await;
    assert_eq!(answer.status, 200, "{answer}");
    let theirs: Immunization = clinic.row(theirs.id).await;
    assert!(theirs.reported_to_registry_at.is_some());
}

#[tokio::test]
async fn something_can_be_recorded_about_somebody_nobody_has_seen_yet() {
    // A laboratory and an archive send what they have about any patient of the practice, and whoever
    // enters it does not have to look after them.
    let clinic = Clinic::open().await;
    let stranger = clinic.colleague_at("RIV").await;
    for (address, new) in additions(clinic.testina) {
        let answer = stranger.post(address, &new).await;
        assert_eq!(answer.status, 201, "{address}: {answer}");
    }
}

#[tokio::test]
async fn everything_that_a_record_names_has_to_be_there() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let other = testing::demo(&clinic.demo.database).await.unwrap();
    let practice = clinic.demo.database.practice(other).await.unwrap();
    let theirs = Chart::numbered(&practice, "OR-100482").await;
    let order: ServiceRequest = practice.insert(&theirs.new_order()).await.unwrap();
    let specimen: Specimen = practice.insert(&theirs.new_specimen()).await.unwrap();
    let report: DiagnosticReport = practice.insert(&theirs.new_report()).await.unwrap();
    practice.commit().await.unwrap();

    let named = |column: &str| match column {
        "patientId" => theirs.patient,
        "encounterId" => theirs.visit,
        "orderedById" => theirs.doctor,
        "serviceRequestId" => order.id,
        "specimenId" => specimen.id,
        _ => report.id,
    };
    let columns: [&[&str]; 4] = [
        &["patientId", "encounterId", "orderedById"],
        &["patientId", "serviceRequestId"],
        &["patientId", "encounterId", "serviceRequestId", "specimenId"],
        &["patientId", "encounterId", "serviceRequestId"],
    ];
    let study: ImagingStudy = clinic
        .add(clinic.testina.new_study("1.2.3"), json!({}))
        .await;
    let before = clinic.records().await;
    // It makes no difference whether nobody has it or another practice does.
    for id in [None, Some(())] {
        let named = |column: &str| id.map_or(NOBODY, |()| named(column));
        for ((address, new), columns) in additions(clinic.testina).into_iter().zip(columns) {
            for column in columns {
                let new = with(new.clone(), json!({ *column: named(column) }));
                refers_to_nothing(&doctor.post(address, &new).await, column);
            }
        }
        for column in ["encounterId", "serviceRequestId", "diagnosticReportId"] {
            let change = json!({ column: named(column) });
            refers_to_nothing(
                &doctor.patch(&path::imaging_study(study.id), &change).await,
                column,
            );
        }
    }
    assert_eq!(clinic.records().await, before);
}

#[track_caller]
fn refers_to_nothing(answer: &Answered, column: &str) {
    if column == "patientId" {
        assert_eq!(refused(answer, 404).detail, NO_PATIENT);
    } else {
        assert_eq!(
            wrong(answer),
            [format!("{column}: there is no such record")]
        );
    }
}

#[tokio::test]
async fn whoever_looks_after_nobody_there_is_not_told_what_state_something_is_in() {
    let clinic = Clinic::open().await;
    let stranger = clinic.colleague_at("RIV").await;
    let status = json!({ "status": "COMPLETED" });
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), status).await;
    let answer = just(&stranger, &path::sign_order(order.id)).await;
    assert_eq!(refused(&answer, 404).detail, "No such order.");
}

#[tokio::test]
async fn the_analytes_of_a_report_are_as_far_away_as_the_report() {
    let clinic = Clinic::open().await;
    let report: DiagnosticReport = clinic.add(clinic.testina.new_report(), json!({})).await;
    let nowhere = Principal {
        facilities: Vec::new(),
        ..clinic.demo.principal("front-desk")
    };
    let nowhere = clinic.demo.signed_in(Principal {
        roles: vec!["clinician".to_owned()],
        ..nowhere
    });
    let address = path::analytes(report.id);
    assert_eq!(
        refused(&nowhere.get(&address).await, 404).detail,
        "No such result report."
    );
    let page: Page<AnalyteAnswer> = told(&clinic.doctor().get(&address).await, 200);
    assert_eq!(page.data, []);
    let nobodys = clinic.doctor().get(&path::analytes(Uuid::now_v7())).await;
    assert_eq!(refused(&nobodys, 404).detail, "No such result report.");
}
