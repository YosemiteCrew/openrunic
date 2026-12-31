//! What was handed out.

use openrunic_api_core::testing::Demo;
use openrunic_api_medications::{fills::PrescriptionFillAnswer, path, routes};
use serde_json::json;
use uuid::Uuid;

use crate::support::{detail, entries, handed_out, listed, patient_of, prescribed};

type Answer = PrescriptionFillAnswer;

#[tokio::test]
async fn what_was_handed_out_is_found_by_patient_and_by_prescription() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let somebody_else = patient_of(&demo, &clinician).await;
    let one = prescribed(&demo, patient, json!({ "refills": 2 })).await;
    let another = prescribed(&demo, patient, json!({})).await;
    let theirs = prescribed(&demo, somebody_else, json!({})).await;
    // They were not recorded in the order in which they were handed out.
    let last = Answer::from(handed_out(&demo, &one, "2026-05-02").await);
    let first = Answer::from(handed_out(&demo, &one, "2026-04-02").await);
    let between = Answer::from(handed_out(&demo, &another, "2026-04-20").await);
    let other = Answer::from(handed_out(&demo, &theirs, "2026-04-21").await);

    for (query, expected) in [
        (
            format!("patientId={patient}"),
            vec![&first, &between, &last],
        ),
        (
            format!("patientId={patient}&order=desc"),
            vec![&last, &between, &first],
        ),
        (
            format!("patientId={patient}&sort=filledOn"),
            vec![&first, &between, &last],
        ),
        (
            format!("patientId={patient}&sort=createdAt"),
            vec![&last, &first, &between],
        ),
        (
            format!("patientId={patient}&page=2&pageSize=2"),
            vec![&last],
        ),
        (format!("prescriptionId={}", one.id), vec![&first, &last]),
        (
            format!("patientId={patient}&prescriptionId={}", another.id),
            vec![&between],
        ),
        (
            format!("patientId={patient}&prescriptionId={}", theirs.id),
            vec![],
        ),
        (format!("patientId={somebody_else}"), vec![&other]),
        (format!("prescriptionId={}", Uuid::now_v7()), vec![]),
    ] {
        let page = listed::<Answer>(&clinician, &format!("{}?{query}", path::FILLS)).await;
        assert_eq!(page.data.iter().collect::<Vec<_>>(), expected, "{query}");
    }
    let address = format!("{}?patientId={patient}&pageSize=2", path::FILLS);
    let page = listed::<Answer>(&clinician, &address).await;
    assert_eq!((page.page.total, page.page.total_pages), (3, 2));

    let answer = clinician.get(&path::fill(first.id)).await;
    assert_eq!(answer.json::<Answer>().unwrap(), first);
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    assert!(
        read.metadata
            .unwrap()
            .to_string()
            .contains(&first.id.to_string())
    );

    let answer = clinician.get(&path::fill(Uuid::now_v7())).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such prescription fill.")
    );
    for query in [
        "patinetId=1",
        "sort=writtenAt",
        "prescriptionId=one",
        "status=ACTIVE",
    ] {
        let answer = clinician.get(&format!("{}?{query}", path::FILLS)).await;
        assert_eq!(answer.status, 400, "{query}: {answer}");
    }
}
