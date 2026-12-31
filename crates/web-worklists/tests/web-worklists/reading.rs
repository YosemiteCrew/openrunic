//! The report beside the queue: its values, who has to do with it, and when it cannot be signed.

use openrunic_api_orders::path::{analytes, order, result};
use openrunic_api_platform::path::user;
use openrunic_app_core::testing::{Element, Role, StandIn, Visitor};
use serde_json::{Value, json};

use crate::support::{
    MYSELF, analyte, clinic, colleague, id, lists, page, problem, queries, report, stand_in,
    waiting, with,
};

/// The report of these tests, with as many values as a test says it has.
fn panel(count: usize) -> Value {
    report(10, "Metabolic panel", json!({ "analyteCount": count }))
}

/// Tells the API that this report waits, and that these are its values.
fn waits_with(api: &StandIn, report: &Value, values: &[Value]) {
    waiting(api, std::slice::from_ref(report));
    lists(api, &analytes(id(10)), values);
}

/// The cells of the table, row by row, without its head.
fn cells(visitor: &Visitor) -> Vec<Vec<String>> {
    visitor.find(Role::Table).rows()
}

#[tokio::test]
async fn every_value_stands_beside_what_is_normal_and_what_it_was() {
    let clinic = clinic().await;
    let visitor = clinic.doctor("/results").await;

    let table = visitor.find(
        Role::Table.named("Comprehensive metabolic panel, values against their reference ranges"),
    );
    let expected = [
        [
            "Potassium 2823-3",
            "6.2 mmol/L",
            "3.5 to 5.1 mmol/L",
            "Above range Critical value",
            "5.4 on 14 Jun, 5 on 11 Mar",
        ],
        [
            "Creatinine 2160-0",
            "168 umol/L",
            "60 to 110 umol/L",
            "Above range",
            "1.3 mg/dL on 5 Aug, 141 on 14 Jun, 132 on 11 Mar",
        ],
        [
            "Sodium 2951-2",
            "138 mmol/L",
            "135 to 145 mmol/L",
            "In range",
            "No prior value",
        ],
        [
            "eGFR 48642-3",
            "38 mL/min/1.73 m2",
            "At least 60 mL/min/1.73 m2",
            "Below range",
            "No prior value",
        ],
        [
            "Glucose 2345-7",
            "9.8 mmol/L",
            "4 to 7.8 mmol/L",
            "Above range",
            "No prior value",
        ],
    ];
    assert_eq!(cells(&visitor), expected);
    let head: Vec<_> = table
        .all(Role::ColumnHeader)
        .iter()
        .map(Element::text)
        .collect();
    assert_eq!(
        head,
        [
            "Analyte",
            "Result",
            "Reference range",
            "Range state",
            "Previous"
        ]
    );
    let pane = visitor.find(Role::Region.named("Comprehensive metabolic panel"));
    pane.says("Exampla Testperson OR-100517, born 2 Nov 1962");
    pane.says(
        "Critical value Collected 12 Aug, 07:05, reported 12 Aug, 09:40 by Cedar Reference Lab",
    );
    pane.says("Ordered by Adaeze Okafor, MD. Today is 12 Aug 2026.");
    // The next page would ask again whom it is for, and somebody else is one line away in that list.
    let follow_up = visitor.find(Role::Link.named("Order follow-up"));
    let patient = clinic
        .report("Comprehensive metabolic panel")
        .await
        .patient_id;
    let composer = format!("/orders/new?patient={patient}");
    assert_eq!(follow_up.attribute("href"), Some(&*composer));
}

#[tokio::test]
async fn a_value_in_words_stands_beside_the_words_of_the_laboratory() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(8);
    let words = |number, name: &str, different| {
        let nothing = json!({
            "display": name, "code": "600-7", "valueNumber": null, "unit": null,
            "referenceLow": null, "referenceHigh": null, "sequence": number,
        });
        analyte(number, &report, with(nothing, different))
    };
    let values = [
        words(
            11,
            "Blood culture",
            json!({ "valueText": "Staphylococcus aureus", "referenceRangeText": "No growth", "abnormalFlag": "CRITICAL" }),
        ),
        words(
            12,
            "Nitrite",
            json!({ "valueCode": "POS", "abnormalFlag": "ABNORMAL" }),
        ),
        words(
            13,
            "Glucose",
            json!({ "valueNumber": 5.2, "unit": "mmol/L", "referenceRangeText": "Fasting below 5.6" }),
        ),
        // The unit of a value that is not there says nothing.
        words(14, "Not measured", json!({ "unit": "mmol/L" })),
        // Without a flag nobody has said that it is normal, and the code of the laboratory does say how far from it it is.
        words(15, "Throat swab", json!({ "valueText": "See comment" })),
        words(
            16,
            "Urine culture",
            json!({ "valueText": "Growth", "interpretationCode": "A" }),
        ),
        words(
            17,
            "Stool culture",
            json!({ "valueText": "No growth", "interpretationCode": "N" }),
        ),
        words(
            18,
            "Ferritin",
            json!({ "valueNumber": 40, "unit": "ng/mL", "interpretationCode": "N" }),
        ),
        // Whoever reads "<5" beside a limit of 14 knows what it means, and nobody has said it.
        words(
            19,
            "Troponin T",
            json!({ "valueText": "<5", "unit": "ng/L", "referenceHigh": 14 }),
        ),
        // Here the laboratory has compared the two.
        words(
            20,
            "Insulin",
            json!({ "valueNumber": 6, "referenceRangeText": "Fasting below 25", "interpretationCode": "N" }),
        ),
    ];
    waits_with(&api, &report, &values);
    visitor.open("/results").await;

    let expected = [
        [
            "Blood culture 600-7",
            "Staphylococcus aureus",
            "No growth",
            "Critical value",
            "No prior value",
        ],
        [
            "Nitrite 600-7",
            "POS",
            "No range recorded",
            "Flagged by the laboratory",
            "No prior value",
        ],
        [
            "Glucose 600-7",
            "5.2 mmol/L",
            "Fasting below 5.6",
            "Not known to be in range",
            "No prior value",
        ],
        [
            "Not measured 600-7",
            "Not recorded",
            "No range recorded",
            "Not recorded",
            "No prior value",
        ],
        [
            "Throat swab 600-7",
            "See comment",
            "No range recorded",
            "No range recorded",
            "No prior value",
        ],
        [
            "Urine culture 600-7",
            "Growth",
            "No range recorded",
            "Flagged by the laboratory",
            "No prior value",
        ],
        [
            "Stool culture 600-7",
            "No growth",
            "No range recorded",
            "In range",
            "No prior value",
        ],
        [
            "Ferritin 600-7",
            "40 ng/mL",
            "No range recorded",
            "In range",
            "No prior value",
        ],
        [
            "Troponin T 600-7",
            "<5 ng/L",
            "Up to 14 ng/L",
            "Not known to be in range",
            "No prior value",
        ],
        [
            "Insulin 600-7",
            "6",
            "Fasting below 25",
            "In range",
            "No prior value",
        ],
    ];
    assert_eq!(cells(&visitor), expected);
}

#[tokio::test]
async fn what_the_laboratory_flags_is_said_also_when_the_limits_do_not_tell_it() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(6);
    let value = |number, value: f64, flag: &str| {
        analyte(
            number,
            &report,
            json!({ "valueNumber": value, "abnormalFlag": flag, "sequence": number }),
        )
    };
    let unlimited =
        json!({ "referenceLow": null, "referenceHigh": null, "abnormalFlag": "ABNORMAL" });
    let values = [
        value(11, 4.2, "NORMAL"),
        value(12, 4.2, "ABNORMAL"),
        value(13, 5.4, "ABNORMAL"),
        value(14, 5.4, "CRITICAL"),
        analyte(15, &report, unlimited),
        analyte(16, &report, json!({ "interpretationCode": "LL" })),
    ];
    waits_with(&api, &report, &values);
    visitor.open("/results").await;

    let states: Vec<String> = cells(&visitor)
        .into_iter()
        .map(|row| row[3].clone())
        .collect();
    let expected = [
        "In range",
        "In range Flagged by the laboratory",
        "Above range",
        "Above range Critical value",
        "No range recorded Flagged by the laboratory",
        "In range Critical value",
    ];
    assert_eq!(states, expected);
}

/// What was taken back is not far from normal, whatever it was. The queue does not count it either.
#[tokio::test]
async fn a_value_that_is_not_final_says_so() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(7);
    let states = [
        ("FINAL", "Above range Critical value"),
        ("REGISTERED", "Registered Above range Critical value"),
        ("PRELIMINARY", "Preliminary Above range Critical value"),
        ("AMENDED", "Amended Above range Critical value"),
        ("CORRECTED", "Corrected Above range Critical value"),
        ("CANCELLED", "Cancelled"),
        ("ENTERED_IN_ERROR", "Entered in error"),
    ];
    let values: Vec<Value> = (11..)
        .zip(&states)
        .map(|(number, (status, _))| {
            let critical =
                json!({ "valueNumber": 7.2, "abnormalFlag": "CRITICAL", "status": status });
            analyte(number, &report, critical)
        })
        .collect();
    waits_with(&api, &report, &values);
    visitor.open("/results").await;

    let said: Vec<String> = cells(&visitor).iter().map(|row| row[3].clone()).collect();
    assert_eq!(said, states.map(|(_, words)| words));
}

/// The number alone would be a normal value, and somebody would sign it.
#[tokio::test]
async fn a_value_is_called_what_the_words_beside_its_number_say() {
    let (api, mut visitor) = stand_in().await;
    let cases = [
        (json!({ "valueText": "5.1 mmol/L" }), "In range"),
        (json!({ "valueText": ">5.1 mmol/L" }), "Above range"),
        (json!({ "valueText": "<5.1" }), "Not known to be in range"),
        (
            json!({ "valueText": "haemolysed" }),
            "Not known to be in range",
        ),
        // What the laboratory says itself counts, also where nobody else can compare anything.
        (
            json!({ "valueText": "<5.1", "interpretationCode": "N" }),
            "In range",
        ),
        (
            json!({ "valueText": "<5.1", "interpretationCode": "L" }),
            "Not known to be in range Flagged by the laboratory",
        ),
        (
            json!({ "valueText": "<5.1", "abnormalFlag": "CRITICAL" }),
            "Not known to be in range Critical value",
        ),
        // Its code alone can say that the scale ends there, or that the test has failed.
        (json!({ "interpretationCode": ">" }), "Above range"),
        (
            json!({ "interpretationCode": "<" }),
            "Not known to be in range",
        ),
        (
            json!({ "interpretationCode": "QCF" }),
            "Not known to be in range",
        ),
        // What is normal from zero on can still be below it, unless somebody says otherwise.
        (
            json!({ "valueText": "<5.1", "referenceLow": 0 }),
            "Not known to be in range",
        ),
        (
            json!({ "valueText": "<5.1", "referenceLow": null }),
            "In range",
        ),
        (
            json!({ "valueText": "<5.1", "referenceLow": 0, "interpretationCode": "N" }),
            "In range",
        ),
    ];
    let report = panel(cases.len());
    let values = (11..).zip(&cases).map(|(number, (said, _))| {
        let value = json!({ "valueNumber": 5.1, "sequence": number });
        analyte(number, &report, with(value, said.clone()))
    });
    waits_with(&api, &report, &values.collect::<Vec<_>>());
    visitor.open("/results").await;
    let states: Vec<String> = cells(&visitor).iter().map(|row| row[3].clone()).collect();
    assert_eq!(states, cases.map(|(_, state)| state));
}

/// "8" and ">8.0" are not the same, and somebody chooses the next dose by it.
#[tokio::test]
async fn a_value_beyond_what_can_be_measured_says_so() {
    for (said, value) in [
        (json!({ "valueText": ">8.0" }), "8 (>8.0) mmol/L"),
        (json!({ "interpretationCode": ">" }), "8 (>8) mmol/L"),
    ] {
        let (api, mut visitor) = stand_in().await;
        let report = panel(1);
        let beyond = with(json!({ "valueNumber": 8 }), said);
        waits_with(&api, &report, &[analyte(11, &report, beyond)]);
        visitor.open("/results").await;
        let row = &cells(&visitor)[0];
        assert_eq!(row[1..4], [value, "3.5 to 5.1 mmol/L", "Above range"]);
    }
}

#[tokio::test]
async fn an_earlier_value_in_another_unit_says_which() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(1);
    let earlier =
        |value: Value, at: &str| with(json!({ "effectiveAt": at, "unit": "mmol/L" }), value);
    let previous = json!({ "previous": [
        earlier(json!({ "valueNumber": 4.05 }), "2026-07-01T09:00:00.000Z"),
        earlier(json!({ "valueNumber": 16.4, "unit": "mg/dL" }), "2026-06-01T09:00:00.000Z"),
        earlier(json!({ "valueText": "haemolysed" }), "2026-05-01T09:00:00.000Z"),
        earlier(json!({ "valueNumber": 8, "valueText": ">8.0" }), "2026-04-02T09:00:00.000Z"),
        earlier(json!({ "valueNumber": 9, "interpretationCode": ">" }), "2026-04-01T09:00:00.000Z"),
        // The number and its unit once more in words are nothing new.
        earlier(json!({ "valueNumber": 7.9, "valueText": "7.9 mmol/L" }), "2026-03-02T09:00:00.000Z"),
        earlier(
            json!({ "valueNumber": 140, "valueText": "140 mg/dL", "unit": "mg/dL" }),
            "2026-02-02T09:00:00.000Z",
        ),
        // One from three years ago is not one of this summer.
        earlier(json!({ "valueNumber": 3.9 }), "2023-08-12T09:00:00.000Z"),
        earlier(json!({}), "2022-04-01T09:00:00.000Z"),
    ] });
    waits_with(&api, &report, &[analyte(11, &report, previous)]);
    visitor.open("/results").await;

    assert_eq!(
        cells(&visitor)[0][4],
        "4.05 on 1 Jul, 16.4 mg/dL on 1 Jun, haemolysed on 1 May, 8 (>8.0) on 2 Apr, 9 (>9) on 1 Apr, 7.9 on 2 Mar, \
         140 mg/dL on 2 Feb, 3.9 on 12 Aug 2023, Not recorded on 1 Apr 2022"
    );
}

#[tokio::test]
async fn a_report_of_which_not_every_value_is_there_cannot_be_signed() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(4);
    waits_with(&api, &report, &[analyte(11, &report, json!({}))]);
    visitor.open("/results").await;

    visitor.sees("3 more analytes were reported for this panel and are not in this table.");
    visitor.sees("This result cannot be signed here until every value can be shown.");
    assert!(visitor.find("Sign").is_disabled());
    assert!(visitor.find("Sign with note").is_disabled());
    visitor.finds_no(Role::Option.named("Sign the open result"));

    // Neither does the button of the row lead to a question that can be answered.
    visitor.press("Sign Metabolic panel").await;
    visitor.finds_no(Role::Dialog);
    visitor.sees("This result cannot be signed here until every value can be shown.");
}

#[tokio::test]
async fn a_report_whose_values_do_not_come_cannot_be_signed_until_they_do() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(1);
    waits_with(&api, &report, &[analyte(11, &report, json!({}))]);
    api.is_silent("GET", &analytes(id(10)));
    visitor.open("/results").await;

    visitor.sees("The values did not load. Sign-off waits until they are shown.");
    visitor.finds_no(Role::Table);
    assert!(visitor.find("Sign").is_disabled());

    lists(&api, &analytes(id(10)), &[analyte(11, &report, json!({}))]);
    visitor.press("Try again").await;
    visitor.does_not_see("The values did not load.");
    visitor.does_not_see("more analyte");
    visitor.find(Role::Table);
    visitor.press("Sign").await;
    visitor.find(Role::Dialog.named("Sign this result"));
}

#[tokio::test]
async fn all_values_of_a_long_report_are_read_page_by_page() {
    let (api, mut visitor) = stand_in().await;
    let report = panel(101);
    let values: Vec<Value> = (100..201)
        .map(|number| analyte(number, &report, json!({})))
        .collect();
    waits_with(&api, &report, &[]);
    visitor.open("/results").await;
    let path = analytes(id(10));
    let first = queries(&api, &path).remove(0);
    let second = first.replace("page=1&", "page=2&");
    assert_ne!(first, second);
    api.answers(
        "GET",
        &format!("{path}?{first}"),
        &page(&values[..100], 101),
    );
    api.answers(
        "GET",
        &format!("{path}?{second}"),
        &page(&values[100..], 101),
    );
    visitor.open("/results").await;

    assert_eq!(cells(&visitor).len(), 101);
    assert!(!visitor.find("Sign").is_disabled());
}

#[tokio::test]
async fn a_signed_report_names_who_has_signed_it_and_not_who_asked_for_it() {
    let (api, mut visitor) = stand_in().await;
    let signed = json!({
        "serviceRequestId": id(30),
        "reviewedAt": "2026-08-12T10:05:00.000Z",
        "reviewedById": id(31),
    });
    waiting(&api, &[report(10, "Metabolic panel", signed)]);
    let request = json!({
        "id": id(30), "patientId": id(2), "orderedById": MYSELF, "category": "LAB", "status": "COMPLETED",
        "intent": "ORDER", "priority": "ROUTINE", "code": "24321-2", "codeSystem": "http://loinc.org",
        "display": "Metabolic panel", "reasonCodes": [], "requestedAt": "2026-08-12T06:00:00.000Z",
        "createdAt": "2026-08-12T06:00:00.000Z", "updatedAt": "2026-08-12T06:00:00.000Z",
    });
    api.answers("GET", &order(id(30)), &request);
    api.answers(
        "GET",
        &user(id(31)),
        &colleague(id(31), "Ingrid", "Lindqvist"),
    );
    visitor.open("/results").await;

    visitor.sees("Ordered by Ada Ownself, MD.");
    visitor.sees("Signed 12 Aug, 10:05 by Ingrid Lindqvist, MD");
    for gone in ["Sign", "Sign with note", "Order follow-up"] {
        visitor.finds_no(gone);
    }

    // A name that does not come is not the same as nobody.
    api.is_silent("GET", &user(id(31)));
    api.is_silent("GET", &order(id(30)));
    visitor.reload().await;
    visitor.sees("Ordered by somebody whose name cannot be shown.");
    visitor.sees("Signed 12 Aug, 10:05 by somebody whose name cannot be shown");
}

/// The name stands under something that its owner has never seen then, and nobody is asked to look at it again. That is
/// so for a correction, and for the rest of a report that was signed when it was preliminary.
#[tokio::test]
async fn a_report_that_has_changed_after_the_signature_says_when() {
    let (api, mut visitor) = stand_in().await;
    for (status, changed, is_said) in [
        ("CORRECTED", "2026-08-12T10:06:00.000Z", true),
        ("AMENDED", "2026-08-12T10:06:00.000Z", true),
        // The signature is a change as well, and its time comes from another clock.
        ("CORRECTED", "2026-08-12T10:05:59.000Z", false),
        ("FINAL", "2026-08-12T10:06:00.000Z", true),
        ("FINAL", "2026-08-12T10:05:59.000Z", false),
    ] {
        let signed = json!({
            "status": status, "updatedAt": changed,
            "reviewedAt": "2026-08-12T10:05:00.000Z", "reviewedById": MYSELF,
        });
        waiting(&api, &[report(10, "Metabolic panel", signed)]);
        visitor.open("/results").await;
        visitor.sees("Signed 12 Aug, 10:05 by Ada Ownself, MD");
        if is_said {
            visitor.sees("Last changed 12 Aug, 10:06");
        } else {
            visitor.does_not_see("Last changed");
        }
    }
}

#[tokio::test]
async fn what_nobody_wrote_down_is_not_made_up() {
    let (api, mut visitor) = stand_in().await;
    let bare = json!({ "effectiveAt": null, "performingLabName": null, "narrative": "Lung fields clear.\n\nNo change." });
    waiting(&api, &[report(10, "Chest X-ray", bare)]);
    visitor.open("/results").await;

    let pane = visitor.find(Role::Region.named("Chest X-ray"));
    pane.says("Reported 12 Aug, 09:40 by Not recorded");
    pane.says("Ordered by Not recorded.");
    pane.says("Lung fields clear. No change.");
    visitor.does_not_see("Collected");
}

#[tokio::test]
async fn a_report_can_be_opened_that_is_not_in_the_queue() {
    let clinic = clinic().await;
    let team = clinic.report("Thyroid panel").await;
    let visitor = clinic.doctor(&format!("/results?report={}", team.id)).await;

    visitor.find(Role::Table.named("Thyroid panel, values against their reference ranges"));
    visitor.sees("5 results");
    let queue = visitor.find(Role::List.named("Results to review"));
    assert!(!queue.text().contains("Thyroid panel"));
}

#[tokio::test]
async fn a_report_that_does_not_come_says_why_and_leaves_the_queue_there() {
    let (api, mut visitor) = stand_in().await;
    waiting(&api, &[panel(0)]);
    let address = format!("/results?report={}", id(50));

    let none = problem(404, "Not Found", "There is no such result.");
    api.says("GET", &result(id(50)), 404, &none);
    visitor.open(&address).await;
    visitor.sees("openrunic could not find this result.");
    visitor.sees("1 result");

    let closed = problem(403, "Forbidden", "This chart is closed to you.");
    api.says("GET", &result(id(50)), 403, &closed);
    visitor.open(&address).await;
    visitor.sees("Your role does not include access to this result.");

    api.is_silent("GET", &result(id(50)));
    visitor.open(&address).await;
    visitor.sees("No connection to the server");
    visitor.find("Try again");
    visitor.finds_no("Sign");
    visitor.sees("1 result");
}
