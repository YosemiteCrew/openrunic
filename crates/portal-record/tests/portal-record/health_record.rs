//! What the practice has written down about a patient.

use axum::http::Request;
use openrunic_api_portal::path::HEALTH_RECORD;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::clinical::Condition;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{portal, stand_in, with_record};

/// A record in which somebody at the practice has explained everything.
fn record() -> Value {
    let id = |number| Uuid::from_u128(number);
    json!({
        "problems": [
            {
                "id": id(1),
                "term": "Hypothyroidism",
                "code": "E03.9",
                "plain": "Underactive thyroid",
                "recordedOn": "2023-11-04T00:00:00Z",
                "status": "active",
                "isConfirmed": true,
            },
            {
                "id": id(2),
                "term": "Iron deficiency anaemia",
                "code": "D50.9",
                "plain": "Low iron, which can leave you tired",
                "recordedOn": "2022-01-27T00:00:00Z",
                "status": "resolved",
                "isConfirmed": true,
            },
        ],
        "medications": [
            {
                "id": id(3),
                "name": "Levothyroxine",
                "plain": "Replaces the thyroid hormone your body makes too little of",
                "strength": 75,
                "unit": "micrograms",
                "instruction": "Take one tablet each morning, before food.",
                "prescribedBy": "Dr. Okafor",
                "startedOn": "2023-11-08T00:00:00Z",
                "status": "active",
                "endsOn": null,
            },
            {
                "id": id(4),
                "name": "Amlodipine",
                "plain": "Relaxes blood vessels to lower blood pressure",
                "strength": 5,
                "unit": "milligrams",
                "instruction": "Take one tablet each evening.",
                "prescribedBy": "Exampla Testperson",
                "startedOn": "2024-05-19T00:00:00Z",
                "status": "active",
                "endsOn": null,
            },
        ],
        "allergies": [
            {
                "id": id(5),
                "substance": "Penicillin",
                "isCurrent": true,
                "plain": "A common antibiotic",
                "reaction": "Rash and swelling",
                "severity": "severe",
                "recordedOn": "2016-08-02T00:00:00Z",
            },
            {
                "id": id(6),
                "substance": "Pollen",
                "isCurrent": true,
                "plain": "Grass and tree pollen in spring and summer",
                "reaction": "Sneezing and itchy eyes",
                "severity": "mild",
                "recordedOn": "2015-04-30T00:00:00Z",
            },
        ],
        "immunisations": [
            {
                "id": id(7),
                "vaccine": "Influenza",
                "plain": "Seasonal flu",
                "givenOn": "2025-10-09T00:00:00Z",
                "doseQuantity": 0.5,
                "doseUnit": "millilitres",
            },
            {
                "id": id(8),
                "vaccine": "Tetanus, diphtheria and polio",
                "plain": "Three-in-one booster",
                "givenOn": "2019-02-14T00:00:00Z",
                "doseQuantity": 1,
                "doseUnit": "dose",
            },
        ],
        "documents": [
            {
                "id": id(9),
                "title": "Endocrinology clinic letter",
                "plain": "A summary of your thyroid appointment, written for your GP",
                "addedOn": "2026-06-13T00:00:00Z",
                "contentType": "application/pdf",
                "byteSize": 184_320,
            },
        ],
        "results": [
            {
                "id": id(10),
                "name": "Thyroid stimulating hormone",
                "plain": "How hard your body is asking the thyroid to work",
                "value": 6.8,
                "unit": "mIU/L",
                "referenceRange": "0.4 to 4.0 mIU/L",
                "range": "out-of-range",
                "takenOn": "2026-06-09T00:00:00Z",
            },
            {
                "id": id(11),
                "name": "Haemoglobin",
                "plain": "The protein that carries oxygen in your blood",
                "value": 131,
                "unit": "g/L",
                "referenceRange": "120 to 150 g/L",
                "range": "in-range",
                "takenOn": "2026-06-09T00:00:00Z",
            },
            {
                "id": id(12),
                "name": "Vitamin D",
                "plain": "Helps your body use calcium for bone strength",
                "value": 58,
                "unit": "nmol/L",
                "referenceRange": "",
                "range": "unknown",
                "takenOn": "2026-06-09T00:00:00Z",
            },
        ],
    })
}

/// A record with nothing in it but this.
fn only(part: &str, rows: Value) -> Value {
    let mut record = json!({
        "problems": [],
        "medications": [],
        "allergies": [],
        "immunisations": [],
        "documents": [],
        "results": [],
    });
    record[part] = rows;
    record
}

/// The first row of a part of the record, with this said differently.
fn first(part: &str, changes: Value) -> Value {
    let mut row = record()[part][0].clone();
    for (key, value) in changes.as_object().unwrap() {
        row[key] = value.clone();
    }
    only(part, json!([row]))
}

#[tokio::test]
async fn a_plain_explanation_stands_beside_every_term() {
    let patient = with_record(&record()).await;
    patient.sees("Hypothyroidism, E03.9 Underactive thyroid");
    patient.sees("Levothyroxine Replaces the thyroid hormone your body makes too little of");
    patient.sees("Penicillin A common antibiotic");
    patient.sees("Influenza Seasonal flu");
    patient.sees(
        "Endocrinology clinic letter A summary of your thyroid appointment, written for your GP",
    );
    patient.sees("Vitamin D Helps your body use calcium for bone strength");
}

#[tokio::test]
async fn a_term_that_nobody_has_explained_stands_alone() {
    let patient = with_record(&first("problems", json!({ "plain": null }))).await;
    patient.sees("Hypothyroidism, E03.9 Active");
    patient.does_not_see("Underactive thyroid");
}

#[tokio::test]
async fn a_value_stands_with_its_unit_what_is_usual_and_whether_it_is() {
    let patient = with_record(&record()).await;
    let results = patient.find(Role::Region.named("Recent test results"));
    let results: Vec<_> = results.all(Role::ListItem);
    let expected = [
        "Outside the recorded range 6.8 mIU/L Usual range: 0.4 to 4.0 mIU/L",
        "Within the recorded range 131 g/L Usual range: 120 to 150 g/L",
        "Range status not recorded 58 nmol/L No usual range was recorded for this test.",
    ];
    assert_eq!(results.len(), expected.len());
    for (result, expected) in results.iter().zip(expected) {
        result.says(expected);
        result.says("Taken on June 9, 2026");
    }
}

#[tokio::test]
async fn every_digit_of_a_value_is_there() {
    let digits = json!({ "value": 0.0004, "referenceRange": "", "range": "unknown" });
    let mut patient = with_record(&first("results", digits)).await;
    patient.sees("0.0004 mIU/L");
    patient.reads("es");
    patient.reload().await;
    patient.sees("0,0004 mIU/L");

    let below = json!({ "value": 20, "written": "<20" });
    let patient = with_record(&first("results", below)).await;
    patient.sees("20 (<20) mIU/L");
    // Nobody can tell whether it is within what is usual, and what is usual is known all the same.
    let open = json!({ "value": 3, "written": ">3", "range": "unknown" });
    let patient = with_record(&first("results", open)).await;
    patient.sees("Range status not recorded 3 (>3) mIU/L Usual range: 0.4 to 4.0 mIU/L");

    let strength = json!({ "strength": 0.0625, "unit": "milligrams" });
    let patient = with_record(&first("medications", strength)).await;
    patient.sees("0.0625 milligrams");
}

/// The page as it is sent, for what nobody reads.
async fn source(patient: &mut Visitor, address: &str) -> String {
    let request = Request::get(address).body("").unwrap();
    String::from_utf8(patient.send(request).await.into_body()).unwrap()
}

#[tokio::test]
async fn only_the_number_of_a_value_has_to_stay_whole() {
    let mut patient = with_record(&record()).await;
    let page = source(&mut patient, "/health-record").await;
    for (number, unit) in [("6.8", "mIU/L"), ("131", "g/L"), ("75", "micrograms")] {
        let value = format!("<span class=\"portal-record__number\">{number}</span> {unit}</span>");
        assert!(page.contains(&value), "{value}");
    }
}

#[tokio::test]
async fn a_strength_is_never_shown_without_its_unit() {
    let patient = with_record(&record()).await;
    patient.sees("75 micrograms");
    patient.sees("5 milligrams");

    for (strength, unit) in [(json!(75), Value::Null), (Value::Null, json!("micrograms"))] {
        let half = first("medications", json!({ "strength": strength, "unit": unit }));
        let patient = with_record(&half).await;
        patient.sees("Levothyroxine");
        patient.does_not_see("75");
        patient.does_not_see("micrograms");
    }
}

#[tokio::test]
async fn a_dose_is_said_in_one_sentence_or_not_at_all() {
    let patient = with_record(&record()).await;
    patient.sees("Dose given: 0.5 millilitres");
    patient.sees("Dose given: 1 dose");
    patient.sees("Given on October 9, 2025");

    for (quantity, unit) in [
        (json!(0.5), Value::Null),
        (Value::Null, json!("millilitres")),
    ] {
        let half = json!({ "doseQuantity": quantity, "doseUnit": unit });
        let patient = with_record(&first("immunisations", half)).await;
        patient.sees("Influenza");
        patient.does_not_see("Dose given");
        patient.does_not_see("millilitres");
    }
}

#[tokio::test]
async fn a_medicine_says_how_to_take_it_who_prescribed_it_and_since_when() {
    let patient = with_record(&record()).await;
    patient.sees(
        "Take one tablet each morning, before food. Prescribed by Dr. Okafor, started November 8, 2023",
    );
}

/// Somebody who reads only how to take it takes it. So that is left out when it is over.
#[tokio::test]
async fn a_medicine_says_whether_it_is_still_to_be_taken() {
    for (status, english, spanish, is_told_how) in [
        ("active", "To be taken", "En uso", true),
        ("finished", "Finished", "Terminado", false),
        ("stopped", "Stopped", "Suspendido", false),
        ("on-hold", "Paused", "En pausa", false),
        (
            "unknown",
            "Ask your practice whether to take it",
            "Pregunte en su consulta si debe tomarlo",
            true,
        ),
    ] {
        // The last day of one that they are still told how to take is to come.
        let year = if is_told_how { 2027 } else { 2026 };
        let last = format!("{year}-03-04");
        let medicine = json!({ "status": status, "plain": null, "endsOn": last });
        let mut patient = with_record(&first("medications", medicine)).await;
        patient.sees(&format!("Levothyroxine 75 micrograms {english} "));
        patient.sees(&format!("November 8, 2023 Last day: March 4, {year}"));
        let how = "Take one tablet each morning, before food.";
        assert_eq!(patient.text().contains(how), is_told_how, "{status}");
        patient.reads("es");
        patient.reload().await;
        patient.sees(&format!("Levothyroxine 75 micrograms {spanish} "));
        patient.sees(&format!("Último día: 4 de marzo de {year}"));
    }
    let patient = with_record(&record()).await;
    patient.does_not_see("Last day");
}

#[tokio::test]
async fn what_is_only_suspected_says_so() {
    let mut patient = with_record(&first("problems", json!({ "isConfirmed": false }))).await;
    patient.sees(
        "Hypothyroidism, E03.9 Underactive thyroid Active Suspected, not confirmed Recorded on",
    );
    patient.reads("es");
    patient.reload().await;
    patient.sees("Activo Sospecha sin confirmar");
    let patient = with_record(&record()).await;
    patient.does_not_see("not confirmed");
}

#[tokio::test]
async fn what_nobody_has_recorded_is_left_out() {
    let nothing = json!({
        "strength": null, "unit": null, "instruction": null, "prescribedBy": null, "plain": null,
    });
    let patient = with_record(&first("medications", nothing)).await;
    patient.sees("Levothyroxine To be taken Started November 8, 2023");
    patient.does_not_see("Prescribed by");

    let nothing = json!({ "plain": null, "reaction": null, "severity": null });
    let patient = with_record(&first("allergies", nothing)).await;
    patient.sees("Penicillin Recorded on August 2, 2016");
    patient.does_not_see("What happened");
}

#[tokio::test]
async fn how_severe_an_allergy_is_and_what_it_does_is_said_in_words() {
    for (severity, words) in [
        ("mild", "Mild"),
        ("moderate", "Moderate"),
        ("severe", "Severe"),
    ] {
        let patient = with_record(&first("allergies", json!({ "severity": severity }))).await;
        patient.sees(&format!("Penicillin A common antibiotic {words}"));
        patient.sees("What happened: Rash and swelling");
    }
}

/// The list is called "What to avoid", and nobody has to avoid it for ever.
#[tokio::test]
async fn an_allergy_that_is_over_says_so() {
    let patient = with_record(&first("allergies", json!({}))).await;
    patient.does_not_see("No longer an allergy");
    let mut patient = with_record(&first("allergies", json!({ "isCurrent": false }))).await;
    patient.sees("Penicillin A common antibiotic No longer an allergy Severe");
    patient.reads("es");
    patient.reload().await;
    patient.sees("Penicillin A common antibiotic Ya no es una alergia Grave");
}

#[tokio::test]
async fn how_a_condition_stands_is_said_in_words() {
    let words = [
        ("active", "Active"),
        ("recurrence", "Returned"),
        ("relapse", "Relapsed"),
        ("inactive", "Inactive"),
        ("remission", "In remission"),
        ("resolved", "Resolved"),
    ];
    for (status, words) in words {
        let patient = with_record(&first("problems", json!({ "status": status }))).await;
        patient.sees(&format!(
            "Underactive thyroid {words} Recorded on November 4, 2023"
        ));
    }
}

#[tokio::test]
async fn a_file_says_what_it_is_and_how_large() {
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    let sheet = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    let kinds = [
        ("application/pdf", "PDF"),
        ("application/msword", "Document"),
        (word, "Document"),
        ("application/vnd.oasis.opendocument.text", "Document"),
        ("application/rtf", "Document"),
        ("application/vnd.ms-excel", "Spreadsheet"),
        (sheet, "Spreadsheet"),
        (
            "application/vnd.oasis.opendocument.spreadsheet",
            "Spreadsheet",
        ),
        ("image/jpeg", "Image"),
        ("text/plain", "Text"),
        ("TEXT/PLAIN; charset=utf-8", "Text"),
        (" application/PDF ; version=1.7", "PDF"),
        ("application/octet-stream", "File"),
        ("application/x-of-somebody", "File"),
        ("", "File"),
    ];
    for (content_type, words) in kinds {
        let patient =
            with_record(&first("documents", json!({ "contentType": content_type }))).await;
        patient.sees(&format!(
            "written for your GP {words} Added on June 13, 2026"
        ));
        patient.does_not_see("application/");
    }
    for (bytes, words) in [(184_320, "184.3 kB"), (900, "900 bytes"), (-1, "0 bytes")] {
        let patient = with_record(&first("documents", json!({ "byteSize": bytes }))).await;
        patient.sees(words);
    }
}

const ASK: &str = "Ask about this result";

/// Which of the results have open what to do about them.
fn open_ones(patient: &Visitor) -> Vec<bool> {
    let buttons = patient.all(Role::Button).into_iter();
    let buttons = buttons.filter(|button| button.name() == ASK);
    let state = buttons.map(|button| button.attribute("aria-expanded") == Some("true"));
    state.collect()
}

#[tokio::test]
async fn a_result_says_what_to_do_about_it_when_somebody_asks() {
    let mut patient = with_record(&first("results", json!({}))).await;
    assert_eq!(open_ones(&patient), [false]);
    patient.does_not_see("What to do about this number");

    patient.press(ASK).await;
    assert_eq!(open_ones(&patient), [true]);
    patient.sees("What to do about this number");
    patient.sees("A single result is one moment, not a diagnosis.");
    let way = patient.find("Message your care team");
    assert_eq!(way.attribute("href"), Some("/messages"));

    patient.press(ASK).await;
    assert_eq!(open_ones(&patient), [false]);
    patient.does_not_see("What to do about this number");
}

#[tokio::test]
async fn every_result_opens_and_closes_by_itself() {
    let mut patient = with_record(&record()).await;
    assert_eq!(open_ones(&patient), [false, false, false]);
    let [tsh, haemoglobin, vitamin] = [10, 11, 12].map(Uuid::from_u128);
    let address = format!("/health-record?ask={tsh}&ask={haemoglobin}");
    patient.open(&address).await;
    assert_eq!(open_ones(&patient), [true, true, false]);

    let page = source(&mut patient, &address).await;
    let asks = |of: Uuid| {
        let (_, form) = page
            .split_once(&format!("action=\"/health-record#result-{of}\""))
            .unwrap();
        let (form, _) = form.split_once("</form>").unwrap();
        let is_asked = |result: &Uuid| form.contains(&format!("name=\"ask\" value=\"{result}\""));
        [tsh, haemoglobin, vitamin].map(|result| is_asked(&result))
    };
    assert_eq!(
        asks(tsh),
        [false, true, false],
        "it closes, and the other stays"
    );
    assert_eq!(
        asks(haemoglobin),
        [true, false, false],
        "the same from the other"
    );
    assert_eq!(asks(vitamin), [true, true, true], "it opens, and both stay");
}

#[tokio::test]
async fn a_part_without_anything_says_so() {
    let patient = with_record(&only("results", record()["results"].clone())).await;
    patient.sees("No conditions are recorded.");
    patient.sees("No medicines are recorded.");
    patient.sees("No allergies are recorded.");
    patient.sees("No vaccinations are recorded.");
    patient.sees("No documents have been added.");
    let patient = with_record(&only("problems", record()["problems"].clone())).await;
    patient.sees("There are no results here.");
}

#[tokio::test]
async fn every_part_has_a_name() {
    let patient = with_record(&record()).await;
    let documents = patient.find(Role::Region.named("Letters and reports"));
    documents.says("Endocrinology clinic letter");
    assert_eq!(patient.all(Role::Region).len(), 6);
}

#[tokio::test]
async fn a_record_with_nothing_in_it_says_so() {
    let patient = with_record(&only("results", json!([]))).await;
    patient.find(Role::Heading.named("Your record has nothing in it yet."));
    assert!(patient.all(Role::Region).is_empty());
}

#[tokio::test]
async fn a_record_that_did_not_come_does_not_look_empty() {
    let (api, mut patient) = stand_in().await;
    api.is_silent("GET", HEALTH_RECORD);
    patient.open("/health-record").await;
    assert_eq!(patient.status(), 503);
    patient.does_not_see("nothing in it yet");

    api.answers("GET", HEALTH_RECORD, &record());
    patient.reload().await;
    patient.sees("Hypothyroidism, E03.9");
}

#[tokio::test]
async fn testina_reads_everything_that_is_written_down_about_her_and_nothing_else() {
    let portal = portal().await;
    let row = json!({
        "patientId": portal.somebody_else().await,
        "code": "J45.909",
        "codeSystem": "http://hl7.org/fhir/sid/icd-10-cm",
        "display": "Asthma of somebody else",
        "recordedAt": "2026-01-05T09:00:00.000Z",
    });
    portal.demo.insert::<Condition>(&row).await.unwrap();

    let testina = portal.at("/health-record").await;
    testina.does_not_see("Asthma of somebody else");
    let parts = [
        (
            "Recent test results",
            11,
            "Thyroid stimulating hormone Outside the recorded range 6.8 mIU/L Usual range: 0.4 to 4 \
             Taken on June 9, 2026",
        ),
        (
            "Problems on your record",
            9,
            "Hypothyroidism, E03.9 Active Recorded on November 4, 2023",
        ),
        (
            "The medicines on your record",
            7,
            "Levothyroxine 75 microgram tablet To be taken Take one tablet each morning, before food. \
             Started November 8, 2023",
        ),
        (
            "What to avoid",
            3,
            "Penicillin Severe What happened: Hives and facial swelling Recorded on April 11, 2019",
        ),
        (
            "Immunisations you have had",
            2,
            "Tetanus, diphtheria and polio Dose given: 1 dose Given on February 14, 2019",
        ),
        (
            "Letters and reports",
            7,
            "Endocrinology clinic letter PDF Added on June 13, 2026, 184.3 kB",
        ),
    ];
    for (name, rows, row) in parts {
        let part = testina.find(Role::Region.named(name));
        assert_eq!(part.all(Role::ListItem).len(), rows, "{name}");
        part.says(row);
    }
}
