//! The queue of results: what is in it, in which order, and what is said of the rest.

use openrunic_api_core::Principal;
use openrunic_api_inbox::path::TASKS;
use openrunic_api_orders::path::{RESULTS, result};
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_platform::path::ME;
use openrunic_app_core::testing::{Role, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::inbox::Task;
use openrunic_database::tables::orders::DiagnosticReport;
use openrunic_database::tables::practice::User;
use serde_json::{Value, json};

use crate::support::{
    PATIENT, about, clinic, id, item, lists, page, patient, problem, queries, report, rows,
    stand_in, there_are, waiting, with,
};

const QUEUE: &str = "Results to review";

/// The panels in the queue, from the first row to the last, each with who it is about.
fn panels(visitor: &Visitor) -> Vec<String> {
    let queue = visitor.find(Role::List.named(QUEUE));
    let rows = queue.all(Role::ListItem);
    let texts = rows.iter().map(|row| row.all(Role::Link)[0].text());
    texts.collect()
}

/// Lets the API answer each question about reports with those that are asked for, and says how many questions there were.
async fn gives_what_is_asked(api: &StandIn, visitor: &mut Visitor, reports: &[Value]) -> usize {
    let before = queries(api, RESULTS).len();
    lists(api, RESULTS, &[]);
    visitor.open("/results").await;
    let questions = queries(api, RESULTS).split_off(before);
    for question in &questions {
        let mut asked = reports.to_vec();
        asked.retain(|report| question.contains(report["id"].as_str().unwrap()));
        assert!(asked.len() <= 100);
        lists(api, &format!("{RESULTS}?{question}"), &asked);
    }
    questions.len()
}

#[tokio::test]
async fn what_is_furthest_from_normal_comes_first_and_says_why() {
    let clinic = clinic().await;
    let visitor = clinic.doctor("/results").await;

    let expected = [
        "Testperson, Exampla OR-100517 Comprehensive metabolic panel Potassium 6.2 mmol/L, above range \
         Reported 12 Aug, 09:40, Cedar Reference Lab Critical value Sign Comprehensive metabolic panel",
        "Notreal, Fictitia OR-100810 Full blood count with differential Haemoglobin 96 g/L, below range \
         Reported 11 Aug, 08:05, Cedar Reference Lab Above or below range Sign Full blood count with differential",
        "Patientsson, Tess OR-100482 Lipid panel LDL cholesterol 4.4 mmol/L, above range \
         Reported 6 Aug, 11:15, Cedar Reference Lab Above or below range Sign Lipid panel",
        "Mockford, Sampleton OR-100744 Basic metabolic panel 4 analytes, all in range \
         Reported 11 Aug, 15:40, Cedar Reference Lab In range Sign Basic metabolic panel",
        "Fixtureby, Demonstra OR-100608 Chest X-ray, two views Impression: clear lung fields with no focal \
         consolidation. Heart size is within normal limits for age. No pleural effusion. \
         Reported 7 Aug, 09:30, Birchwood Imaging Sign Chest X-ray, two views",
    ];
    assert_eq!(rows(&visitor, QUEUE), expected);
    visitor.sees("5 results");
    visitor.sees("5 waiting");
    visitor.does_not_see("cannot be shown here");
    // The first one is open beside it.
    visitor.find(
        Role::Table.named("Comprehensive metabolic panel, values against their reference ranges"),
    );
}

#[tokio::test]
async fn the_queue_is_ones_own_until_somebody_picks_another() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/results").await;
    let whose = visitor.find("Assignment");
    assert_eq!(whose.chosen(), "Mine");
    let options: Vec<_> = whose
        .all(Role::Option)
        .iter()
        .map(|option| option.text())
        .collect();
    assert_eq!(options, ["Mine", "Team pool", "Everyone"]);

    visitor.choose("Assignment", "Team pool");
    visitor.press("Show").await;
    assert_eq!(visitor.address(), "/results?assignment=team");
    assert_eq!(visitor.find("Assignment").chosen(), "Team pool");
    let pool = panels(&visitor);
    assert!(pool[0].contains("Thyroid panel"), "{pool:?}");
    assert!(pool[1].contains("Urinalysis"), "{pool:?}");
    assert_eq!(pool.len(), 2);

    visitor.choose("Assignment", "Everyone");
    visitor.press("Show").await;
    let all = clinic
        .demo
        .rows::<DiagnosticReport>(&Filter::default())
        .await
        .unwrap();
    assert_eq!(panels(&visitor).len(), all.len());
    visitor.sees(&format!("{} results", all.len()));
    visitor.sees("7 waiting");
}

#[tokio::test]
async fn the_palette_changes_the_queue_and_signs() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/results").await;
    let commands = |visitor: &Visitor| -> Vec<_> {
        let list = visitor.find(Role::Listbox.named("Commands"));
        let options = list.all(Role::Option);
        options.iter().map(|command| command.name()).collect()
    };
    let expected = [
        "Sign the open result",
        "Sign the open result with a note",
        "Sign every in-range result",
        "Show my results",
        "Show the team pool",
    ];
    assert_eq!(commands(&visitor), expected);

    visitor
        .press(Role::Option.named("Show the team pool"))
        .await;
    assert_eq!(visitor.find("Assignment").chosen(), "Team pool");
    visitor.press(Role::Option.named("Show my results")).await;
    assert_eq!(visitor.find("Assignment").chosen(), "Mine");

    // It is about the report that is open, not about the first of the list.
    let count = clinic.report("Full blood count with differential").await;
    visitor.open(&format!("/results?report={}", count.id)).await;
    visitor
        .press(Role::Option.named("Sign the open result"))
        .await;
    visitor
        .find(Role::Dialog.named("Sign this result"))
        .says("Signing Full blood count with differential for Fictitia Notreal");
}

#[tokio::test]
async fn an_empty_queue_says_so_and_offers_nothing_to_sign() {
    let (api, mut visitor) = stand_in().await;
    waiting(&api, &[]);
    visitor.open("/results").await;

    // Nobody has to make a task when a report comes. So this queue does not know that there is nothing to do.
    visitor.sees("Nobody has asked you to look at a result");
    visitor.sees("One that nobody was asked about waits under Everyone.");
    visitor.does_not_see("All results reviewed");
    let everyone = visitor.find(Role::Link.named("Show the results of everyone"));
    assert_eq!(
        everyone.attribute("href"),
        Some("/results?assignment=everyone")
    );
    let inbox = visitor.find(Role::Link.named("Go to the inbox"));
    assert_eq!(inbox.attribute("href"), Some("/inbox"));
    visitor.sees("0 waiting");
    assert!(visitor.find("No in-range results to batch").is_disabled());
    visitor.finds_no(Role::Option.named("Sign the open result"));
    visitor.finds_no(Role::Option.named("Sign every in-range result"));
    // Reports are never asked for without naming them. Without a name the answer is everybody's.
    assert!(queries(&api, RESULTS).is_empty());

    for ask in ["sign", "note", "batch", "seen"] {
        visitor.open(&format!("/results?ask={ask}")).await;
        visitor.finds_no(Role::Dialog);
    }

    visitor.open("/results?assignment=everyone").await;
    visitor.sees("All results reviewed");
    visitor.finds_no("Show the results of everyone");
    visitor.find(Role::Link.named("Go to the inbox"));
}

/// The one of a colleague who is away, or one that came without a task, is in no queue of anybody's own.
#[tokio::test]
async fn ones_own_queue_says_where_the_results_are_that_nobody_was_asked_about() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/results").await;
    let said = "A result that nobody was asked to look at is only under Everyone.";
    visitor.sees(said);
    visitor.open("/results?assignment=team").await;
    visitor.sees(said);
    visitor.open("/results?assignment=everyone").await;
    visitor.does_not_see(said);
}

#[tokio::test]
async fn a_queue_that_does_not_come_says_so_and_can_be_asked_for_again() {
    let (api, mut visitor) = stand_in().await;
    api.is_silent("GET", TASKS);
    visitor.open("/results").await;

    visitor.sees("No connection to the server");
    // Nobody knows how many there are, so no number is there, and least of all a zero.
    visitor.does_not_see("waiting");
    visitor.does_not_see("All results reviewed");
    visitor.finds_no("No in-range results to batch");

    waiting(&api, &[report(10, "Lipid panel", json!({}))]);
    visitor.press("Try again").await;
    visitor.sees("1 result");
}

#[tokio::test]
async fn whoever_does_not_work_here_has_an_empty_queue_and_not_everybodys() {
    let (api, mut visitor) = stand_in().await;
    api.answers(
        "GET",
        ME,
        &json!({ "roles": ["clinician"], "permissions": [], "userId": null }),
    );
    visitor.open("/results").await;
    visitor.sees("Nobody has asked you to look at a result");
    assert!(queries(&api, TASKS).is_empty());
    assert!(queries(&api, RESULTS).is_empty());

    // And when nobody can say who they are, that is what the page says.
    api.is_silent("GET", ME);
    visitor.open("/results").await;
    visitor.sees("No connection to the server");
    visitor.does_not_see("Nobody has asked you");
    assert!(queries(&api, TASKS).is_empty());
}

#[tokio::test]
async fn a_queue_is_made_of_the_tasks_that_ask_for_a_report() {
    let (api, mut visitor) = stand_in().await;
    let lipids = report(10, "Lipid panel", json!({}));
    let count = report(11, "Full blood count", json!({}));
    let tasks = [
        about(20, &lipids),
        about(21, &count),
        // Two of them can ask for the same report, and one can ask for none.
        about(22, &lipids),
        item(
            23,
            "RESULT",
            json!({ "subjectType": "MessageThread", "subjectId": id(99) }),
        ),
    ];
    there_are(&api, &[lipids, count]);
    lists(&api, TASKS, &tasks);
    visitor.open("/results").await;

    assert_eq!(panels(&visitor).len(), 2);
    visitor.sees("2 results");
    visitor.sees("1 assigned task is about a result that cannot be shown here.");
    let asked = queries(&api, TASKS);
    assert_eq!(asked.len(), 1);
    for part in [
        "type=RESULT".to_owned(),
        "assigneeType=USER".to_owned(),
        format!("inboxFor={}", crate::support::MYSELF),
        "open=true".to_owned(),
    ] {
        assert!(
            asked[0].split('&').any(|it| it == part),
            "{part}: {}",
            asked[0]
        );
    }
    let asked = queries(&api, RESULTS);
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].matches(&id(10).to_string()).count(),
        1,
        "{}",
        asked[0]
    );
    assert!(asked[0].contains(&id(11).to_string()), "{}", asked[0]);

    visitor.open("/results?assignment=team").await;
    let asked = queries(&api, TASKS);
    assert!(asked[1].contains("assigneeType=TEAM"), "{}", asked[1]);
}

#[tokio::test]
async fn a_critical_result_is_read_however_many_tasks_come_before_it() {
    let (api, mut visitor) = stand_in().await;
    let critical = report(10, "Metabolic panel", json!({ "abnormalFlag": "CRITICAL" }));
    let normal: Vec<Value> = (100..250)
        .map(|number| report(number, "Lipid panel", json!({})))
        .collect();
    let mut tasks: Vec<Value> = (1000..)
        .zip(&normal)
        .map(|(number, report)| about(number, report))
        .collect();
    tasks.push(about(999, &critical));
    // The task about it is the last of all, on the second page.
    api.answers("GET", TASKS, &page(&tasks[..100], tasks.len()));
    visitor.open("/results").await;
    let first = queries(&api, TASKS);
    let second = first[0].replace("page=1&", "page=2&");
    assert_ne!(first[0], second);
    api.answers(
        "GET",
        &format!("{TASKS}?{second}"),
        &page(&tasks[100..], tasks.len()),
    );

    let mut everything = normal;
    everything.push(critical);
    there_are(&api, &everything);
    // No question is longer than the API allows.
    let questions = gives_what_is_asked(&api, &mut visitor, &everything).await;
    assert_eq!(questions, 2);
    visitor.open("/results").await;
    assert!(panels(&visitor)[0].contains("Metabolic panel"));
    visitor.sees("100 of 151 results.");
}

#[tokio::test]
async fn no_critical_result_is_cut_off_by_a_limit() {
    let (api, mut visitor) = stand_in().await;
    let critical = json!({ "abnormalFlag": "CRITICAL" });
    let mut reports: Vec<Value> = (100..220)
        .map(|number| report(number, "Metabolic panel", critical.clone()))
        .collect();
    reports.push(report(10, "Lipid panel", json!({})));
    waiting(&api, &reports);
    gives_what_is_asked(&api, &mut visitor, &reports).await;
    visitor.open("/results").await;

    let listed = panels(&visitor);
    assert_eq!(listed.len(), 120);
    assert!(listed.iter().all(|row| row.contains("Metabolic panel")));
    visitor.sees("120 of 121 results.");
}

#[tokio::test]
async fn a_critical_result_of_the_practice_is_in_the_list_however_old_it_is() {
    let clinic = clinic().await;
    let old = clinic.report("Comprehensive metabolic panel").await;
    // Its laboratory has flagged the potassium in it and not the report.
    let laboratory = clinic.demo.signed_in_as("clinician");
    let unflagged = json!({ "abnormalFlag": "NORMAL" });
    let corrected = laboratory.patch(&result(old.id), &unflagged).await;
    assert_eq!(corrected.status, 200, "{}", corrected.text());
    // More reports than one page of the list has came in after the critical one.
    for number in 0..100 {
        let newer = json!({
            "patientId": old.patient_id,
            "category": "LAB",
            "status": "FINAL",
            "code": "24331-1",
            "codeSystem": "http://loinc.org",
            "display": format!("Newer panel {number}"),
            "abnormalFlag": "NORMAL",
            "issuedAt": "2026-08-12T10:00:00.000Z",
        });
        clinic
            .demo
            .insert::<DiagnosticReport>(&newer)
            .await
            .unwrap();
    }
    let all = clinic
        .demo
        .rows::<DiagnosticReport>(&Filter::default())
        .await
        .unwrap();

    let visitor = clinic.doctor("/results?assignment=everyone").await;
    let listed = panels(&visitor);
    assert!(
        listed[0].contains("Comprehensive metabolic panel"),
        "{}",
        listed[0]
    );
    // It takes the place of one that can wait.
    assert_eq!(listed.len(), 100);
    visitor.sees(&format!("100 of {} results.", all.len()));
    visitor.sees("107 waiting");
    // Everybody is named, although the names of more than a hundred rows are more than one question.
    assert!(
        !rows(&visitor, QUEUE)
            .iter()
            .any(|row| row.contains("Patient record"))
    );
}

#[tokio::test]
async fn a_report_that_is_flagged_only_in_its_values_is_not_among_the_normal_ones() {
    let (api, mut visitor) = stand_in().await;
    let hidden = json!({
        "analyteCount": 3,
        "mostAbnormal": {
            "display": "Potassium", "valueNumber": 6.2, "unit": "mmol/L",
            "referenceLow": 3.5, "referenceHigh": 5.1, "abnormalFlag": "CRITICAL",
        },
    });
    let words = json!({
        "abnormalFlag": "ABNORMAL",
        "analyteCount": 1,
        "mostAbnormal": {
            "display": "Blood culture", "valueText": "Staphylococcus aureus", "abnormalFlag": "ABNORMAL",
        },
    });
    let whole =
        json!({ "abnormalFlag": "ABNORMAL", "analyteCount": 2, "narrative": "See the comment." });
    let reports = [
        report(10, "Normal panel", json!({ "analyteCount": 1 })),
        report(11, "Flagged as a whole", whole),
        report(12, "Culture", words),
        report(13, "Metabolic panel", hidden),
    ];
    waiting(&api, &reports);
    visitor.open("/results").await;

    let listed = rows(&visitor, QUEUE);
    assert!(
        listed[0].contains("Metabolic panel Potassium 6.2 mmol/L, above range"),
        "{listed:?}"
    );
    assert!(listed[0].contains("Critical value"), "{listed:?}");
    assert!(
        listed[1].contains("Flagged as a whole See the comment."),
        "{listed:?}"
    );
    assert!(
        listed[2].contains("Culture Blood culture Staphylococcus aureus"),
        "{listed:?}"
    );
    // Neither a comment nor a word is above or below anything.
    for (row, name) in [(1, "Flagged as a whole"), (2, "Culture")] {
        let marked = format!("Flagged by the laboratory Sign {name}");
        assert!(listed[row].contains(&marked), "{listed:?}");
    }
    assert!(
        listed[3].contains("Normal panel 1 analyte, all in range"),
        "{listed:?}"
    );
    visitor.find("Sign 1 in-range result");
}

/// The laboratory knows more than the two limits. Beside "in range" nothing says that the same value is out of it.
#[tokio::test]
async fn a_value_that_is_marked_within_its_limits_is_not_called_out_of_range() {
    let (api, mut visitor) = stand_in().await;
    let worst = |value: f64, highest: Option<f64>, flag: &str| {
        let potassium = json!({
            "display": "Potassium", "valueNumber": value, "unit": "mmol/L",
            "referenceLow": highest.map(|_| 3.5), "referenceHigh": highest, "abnormalFlag": flag,
        });
        json!({ "analyteCount": 1, "mostAbnormal": potassium })
    };
    let beside = |words: &str, value: f64| {
        let mut said = worst(value, Some(5.1), "ABNORMAL");
        said["mostAbnormal"]["valueText"] = json!(words);
        said
    };
    let reports = [
        report(10, "Marked", worst(5.0, Some(5.1), "ABNORMAL")),
        report(11, "High", worst(5.6, Some(5.1), "ABNORMAL")),
        report(14, "Low", worst(3.2, Some(5.1), "ABNORMAL")),
        report(12, "Critical", worst(5.0, Some(5.1), "CRITICAL")),
        report(13, "Unlimited", worst(5.6, None, "ABNORMAL")),
        report(15, "Beyond", beside(">5.1 mmol/L", 5.1)),
        report(16, "Unclear", beside(">5.0 mmol/L", 5.0)),
    ];
    waiting(&api, &reports);
    visitor.open("/results").await;
    let listed = rows(&visitor, QUEUE);
    let of = |name: &str| listed.iter().find(|row| row.contains(name)).unwrap();
    for (name, words, badge) in [
        (
            "Marked",
            "Potassium 5 mmol/L, in range",
            "Flagged by the laboratory",
        ),
        (
            "High",
            "Potassium 5.6 mmol/L, above range",
            "Above or below range",
        ),
        (
            "Low",
            "Potassium 3.2 mmol/L, below range",
            "Above or below range",
        ),
        ("Critical", "Potassium 5 mmol/L, in range", "Critical value"),
        (
            "Unlimited",
            "Potassium 5.6 mmol/L",
            "Flagged by the laboratory",
        ),
        // The number alone is within its limits.
        (
            "Beyond",
            "Potassium 5.1 (>5.1) mmol/L, above range",
            "Above or below range",
        ),
        (
            "Unclear",
            "Potassium 5 (>5.0) mmol/L, not known to be in range",
            "Flagged by the laboratory",
        ),
    ] {
        let row = of(name);
        assert!(row.contains(words), "{row}");
        assert!(row.contains(&format!("{badge} Sign {name}")), "{row}");
    }
}

#[tokio::test]
async fn a_report_without_values_says_what_it_reads_as() {
    let (api, mut visitor) = stand_in().await;
    let reports = [
        report(
            10,
            "Chest X-ray",
            json!({ "narrative": "No acute process.", "category": "IMAGING", "analyteCount": 0 }),
        ),
        report(
            11,
            "Fax of a letter",
            json!({ "performingLabName": null, "category": "REFERRAL", "analyteCount": 0 }),
        ),
        report(
            12,
            "CT of the head",
            json!({ "abnormalFlag": "CRITICAL", "narrative": "Bleeding.", "analyteCount": 0 }),
        ),
    ];
    waiting(&api, &reports);
    visitor.open("/results").await;

    let listed = rows(&visitor, QUEUE);
    assert!(
        listed[1].contains("Chest X-ray No acute process."),
        "{listed:?}"
    );
    assert!(
        listed[2].contains("Fax of a letter Report attached"),
        "{listed:?}"
    );
    assert!(
        listed[2].contains("Reported 12 Aug, 09:40, Not recorded"),
        "{listed:?}"
    );
    visitor.finds_no(Role::Table);

    // Nothing in a text is in range or out of it. Only somebody who has read it knows what it says, so nobody signs it
    // together with others. What the laboratory has flagged is said all the same.
    visitor.does_not_see("In range");
    assert!(
        listed[0].ends_with("Critical value Sign CT of the head"),
        "{listed:?}"
    );
    assert!(visitor.find("No in-range results to batch").is_disabled());
}

/// A device that measures no further than 8 says ">8.0". The number alone would be a value that nobody has.
#[tokio::test]
async fn what_stands_beside_a_number_is_in_the_row_as_well() {
    let (api, mut visitor) = stand_in().await;
    let worst = |value: Value| {
        let clotting =
            json!({ "display": "INR", "referenceHigh": 1.2, "abnormalFlag": "CRITICAL" });
        json!({ "abnormalFlag": "CRITICAL", "mostAbnormal": with(clotting, value) })
    };
    let beyond = worst(json!({ "valueNumber": 8, "valueText": ">8.0" }));
    let below = worst(json!({ "valueText": "<0.01", "unit": "mIU/L" }));
    let coded = worst(json!({ "valueNumber": 8, "interpretationCode": ">" }));
    waiting(
        &api,
        &[
            report(10, "Coagulation", beyond),
            report(11, "Thyroid", below),
            report(12, "Bedside", coded),
        ],
    );
    visitor.open("/results").await;
    let listed = rows(&visitor, QUEUE);
    assert!(
        listed[0].contains("Coagulation INR 8 (>8.0), above range"),
        "{listed:?}"
    );
    assert!(listed[1].contains("Thyroid INR <0.01 mIU/L"), "{listed:?}");
    assert!(
        listed[2].contains("Bedside INR 8 (>8), above range"),
        "{listed:?}"
    );
}

#[tokio::test]
async fn what_somebody_has_signed_comes_after_what_waits_and_cannot_be_signed() {
    let (api, mut visitor) = stand_in().await;
    let signed = json!({
        "abnormalFlag": "CRITICAL",
        "reviewedAt": "2026-08-12T10:00:00.000Z",
        "reviewedById": crate::support::MYSELF,
    });
    let reports = [
        report(10, "Signed panel", signed),
        report(
            11,
            "Older panel",
            json!({ "issuedAt": "2026-08-01T09:00:00.000Z", "status": "CORRECTED" }),
        ),
        report(12, "Newer panel", json!({})),
    ];
    waiting(&api, &reports);
    visitor.open("/results").await;

    let listed = rows(&visitor, QUEUE);
    assert!(listed[0].contains("Newer panel"), "{listed:?}");
    assert!(listed[1].contains("Older panel"), "{listed:?}");
    let corrected = "In range Corrected Sign Older panel";
    assert!(listed[1].ends_with(corrected), "{listed:?}");
    assert!(listed[2].contains("Signed panel"), "{listed:?}");
    assert!(listed[2].ends_with("Critical value Signed"), "{listed:?}");
    visitor.finds_no("Sign Signed panel");
    visitor.sees("2 waiting");
    visitor.sees("3 results");
}

/// A signature is asked for once. Whoever signs what is not final without reading it never hears of the rest.
#[tokio::test]
async fn a_report_that_is_not_final_says_so_and_is_read_by_itself() {
    let (api, mut visitor) = stand_in().await;
    for (status, badges, is_final) in [
        ("FINAL", "In range ", true),
        ("AMENDED", "In range Amended ", true),
        ("CORRECTED", "In range Corrected ", true),
        ("APPENDED", "In range Appended ", true),
        ("REGISTERED", "In range Registered ", false),
        ("PARTIAL", "In range Partial ", false),
        ("PRELIMINARY", "In range Preliminary ", false),
        // What was taken back is not in range, and it is not out of it.
        ("CANCELLED", "Reference Lab Cancelled ", false),
        ("ENTERED_IN_ERROR", "Reference Lab Entered in error ", false),
    ] {
        waiting(
            &api,
            &[report(10, "Lipid panel", json!({ "status": status }))],
        );
        visitor.open("/results").await;
        let listed = rows(&visitor, QUEUE);
        let expected = format!("{badges}Sign Lipid panel");
        assert!(listed[0].ends_with(&expected), "{status}: {listed:?}");
        let pane = visitor.find(Role::Region.named("Lipid panel"));
        pane.says(&format!(
            "{}Collected",
            badges.replace("Reference Lab ", "")
        ));
        let batch = if is_final {
            "Sign 1 in-range result"
        } else {
            "No in-range results to batch"
        };
        visitor.find(batch);
        // By itself each of them can be signed: whoever does it sees what it is.
        assert!(!visitor.find("Sign").is_disabled(), "{status}");
    }
    for (status, expected) in [("FINAL", true), ("CANCELLED", false)] {
        let four = json!({ "status": status, "analyteCount": 4 });
        waiting(&api, &[report(10, "Lipid panel", four)]);
        visitor.open("/results").await;
        let listed = rows(&visitor, QUEUE);
        let says_so = listed[0].contains("4 analytes, all in range");
        assert_eq!(says_so, expected, "{status}: {listed:?}");
    }
}

#[tokio::test]
async fn a_report_with_a_gap_is_not_called_in_range_and_is_read_by_itself() {
    let (api, mut visitor) = stand_in().await;
    let none = "No in-range results to batch";
    for (unsettled, line, batch) in [
        (0, "4 analytes, all in range", "Sign 1 in-range result"),
        (1, "1 analyte has no final value", none),
        (2, "2 analytes have no final value", none),
    ] {
        let counts = json!({ "analyteCount": 4, "unsettledCount": unsettled });
        waiting(&api, &[report(10, "Lipid panel", counts)]);
        visitor.open("/results").await;
        let listed = rows(&visitor, QUEUE);
        assert!(listed[0].contains(line), "{listed:?}");
        visitor.find(batch);
    }
}

/// A culture in words has no limits, and neither has every number. When the laboratory has not said either whether such a
/// value is normal, only somebody who has read it knows.
#[tokio::test]
async fn a_value_that_nobody_has_judged_is_not_called_in_range_and_is_read_by_itself() {
    let clinic = clinic().await;
    let everyone = "/results?assignment=everyone";
    let mut visitor = clinic.doctor(everyone).await;
    visitor.find("Sign 2 in-range results");
    let doctor = clinic.demo.signed_in_as("clinician");
    let patient = clinic.report("Lipid panel").await.patient_id;
    let culture = json!({ "code": "600-7", "valueText": "Staphylococcus aureus" });
    let ferritin = json!({ "code": "2276-4", "valueNumber": 4, "unit": "ng/mL" });
    // It can be above 600 as well as below it.
    let glucose = json!({ "code": "2345-7", "valueNumber": 500, "valueText": ">500", "unit": "mg/dL", "referenceHigh": 600 });
    let judged = with(culture.clone(), json!({ "interpretationCode": "N" }));
    for (panel, values) in [
        ("Blood culture", vec![&culture]),
        ("Iron studies", vec![&ferritin, &culture]),
        ("Glucose", vec![&glucose]),
        ("Throat swab", vec![&judged]),
    ] {
        let analyte = |(sequence, value): (usize, &&Value)| {
            let place = json!({ "sequence": sequence, "display": panel, "effectiveAt": "2026-08-12T07:05:00.000Z" });
            with(place, (*value).clone())
        };
        let results: Vec<Value> = values.iter().enumerate().map(analyte).collect();
        let report = json!({ "patientId": patient, "code": "11502-2", "display": panel, "results": results });
        let answer = doctor.post(RESULTS, &report).await;
        assert_eq!(answer.status, 201, "{answer}");
    }

    visitor.open(everyone).await;
    let listed = rows(&visitor, QUEUE);
    let says = |panel: &str, line: &str| {
        let row = listed
            .iter()
            .find(|row| row.contains(&format!("{panel} {line} Reported")));
        row.unwrap_or_else(|| panic!("{panel}: {listed:?}")).clone()
    };
    for row in [
        says("Blood culture", "1 analyte is not known to be in range"),
        says("Iron studies", "2 analytes are not known to be in range"),
        says("Glucose", "1 analyte is not known to be in range"),
    ] {
        assert!(!row.contains("In range"), "{row}");
    }
    let judged = says("Throat swab", "1 analyte, all in range");
    assert!(judged.contains("In range"), "{judged}");
    // The one that the laboratory calls normal has come to the others, and nothing else.
    visitor.find("Sign 3 in-range results");
}

#[tokio::test]
async fn a_chart_that_is_closed_does_not_hide_the_results_of_the_others() {
    let (api, mut visitor) = stand_in().await;
    let open = report(10, "Metabolic panel", json!({ "abnormalFlag": "CRITICAL" }));
    let closed = report(11, "Closed panel", json!({}));
    waiting(&api, &[open, closed]);
    let refusal = problem(403, "Forbidden", "This chart is closed to you.");
    api.says("GET", RESULTS, 403, &refusal);
    api.says("GET", &result(id(11)), 403, &refusal);
    visitor.open("/results").await;

    let listed = panels(&visitor);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].contains("Metabolic panel"));
    visitor.sees(
        "1 assigned task is about a result that cannot be shown here. It stays in the inbox.",
    );
    visitor.does_not_see("Closed panel");

    // When it is all of them, it does not look as if nothing waited. Neither does the page say that the queue is closed
    // to somebody: it is the charts that are.
    api.says("GET", &result(id(10)), 403, &refusal);
    visitor.open("/results").await;
    visitor.does_not_see("All results reviewed");
    visitor.does_not_see("Your role does not include access");
    visitor.finds_no(Role::List.named(QUEUE));
    visitor.sees(
        "2 assigned tasks are about results that cannot be shown here. They stay in the inbox.",
    );

    // And a report that is not refused but does not come makes the whole queue one that nobody has seen.
    api.is_silent("GET", &result(id(10)));
    visitor.open("/results").await;
    visitor.sees("No connection to the server");
}

/// Who can open such a chart, in the words of the page.
const WHO: &str = "Whoever has seen the patient or is in their care team can open such a chart, and so can everybody \
    who works at a site where the patient is booked or was within the last year.";

#[tokio::test]
async fn one_closed_chart_does_not_hide_the_results_of_everyone() {
    let clinic = clinic().await;
    let everyone = "/results?assignment=everyone";
    let mut visitor = clinic.doctor(everyone).await;
    let open = panels(&visitor);
    assert!(open[0].contains("Potassium 6.2 mmol/L"), "{open:?}");
    visitor.sees("7 waiting");
    visitor.does_not_see("closed to you");

    let gone = clinic.long_gone().await;
    let signed = "2026-08-12T09:00:00.000Z";
    for (panel, reviewed_at) in [("Unread panel", None), ("Signed panel", Some(signed))] {
        let report = json!({
            "patientId": gone,
            "code": "24321-2",
            "display": panel,
            "abnormalFlag": "CRITICAL",
            "reviewedAt": reviewed_at,
        });
        let _: DiagnosticReport = clinic.demo.insert(&report).await.unwrap();
    }
    visitor.open(everyone).await;
    // The critical value of somebody who is looked after comes first, as before.
    assert_eq!(panels(&visitor), open);
    visitor.sees(&format!("{} results", open.len()));
    visitor.sees(&format!(
        "2 results are in charts that are closed to you, so they are not shown here. Not signed yet: 1. {WHO}"
    ));
    visitor.does_not_see("Unread panel");
    visitor.does_not_see("Signed panel");
    // Beside the list stands how many of the whole practice wait, whoever can sign them.
    visitor.sees("8 waiting");

    // Whoever saw them reads all of it.
    let bjorn = clinic.demo.id_of::<User>("familyName", "Testberg").await;
    let there = clinic.demo.signed_in(Principal {
        subject: bjorn.unwrap().to_string(),
        ..clinic.demo.principal("clinician")
    });
    let theirs = there.get(&format!("{RESULTS}?patientId={gone}")).await;
    let theirs: Value = theirs.json().unwrap();
    assert_eq!(theirs["page"]["total"], 2);
}

/// A task is in the chart of the patient whose report it is about.
#[tokio::test]
async fn one_closed_chart_does_not_hide_what_a_team_is_asked_to_look_at() {
    let clinic = clinic().await;
    let team = "/results?assignment=team";
    let mut visitor = clinic.doctor(team).await;
    let open = panels(&visitor);
    assert!(!open.is_empty());
    visitor.does_not_see("cannot be shown here");

    let gone = clinic.long_gone().await;
    let report = json!({ "patientId": gone, "code": "24321-2", "display": "Unread panel" });
    let report: DiagnosticReport = clinic.demo.insert(&report).await.unwrap();
    let task = json!({
        "patientId": gone,
        "type": "RESULT",
        "title": "Unread panel",
        "assigneeType": "TEAM",
        "assigneeTeamKey": "nursing",
        "subjectType": "DiagnosticReport",
        "subjectId": report.id,
    });
    let _: Task = clinic.demo.insert(&task).await.unwrap();
    visitor.open(team).await;
    assert_eq!(panels(&visitor), open);
    visitor.sees(&format!(
        "1 assigned task is in a chart that is closed to you, so its result is not shown here. {WHO}"
    ));
    visitor.does_not_see("Unread panel");
    // Nobody has looked whether the report is signed, so nothing is said about that.
    visitor.does_not_see("Not signed yet");
}

#[tokio::test]
async fn an_empty_queue_of_everyone_says_that_all_is_reviewed_only_when_nothing_is_left_out() {
    let (api, mut visitor) = stand_in().await;
    let everyone = "/results?assignment=everyone";
    let without = |number: usize| with(page(&[], 0), json!({ "leftOut": number }));
    api.answers("GET", RESULTS, &without(1));
    visitor.open(everyone).await;
    visitor.sees("0 results");
    visitor.sees(&format!(
        "1 result is in a chart that is closed to you, so it is not shown here. Not signed yet: 1. {WHO}"
    ));
    visitor.does_not_see("All results reviewed");
    visitor.sees("1 waiting");
    let asked = queries(&api, RESULTS);
    let leaves_out = |question: &&String| question.contains("leaveOutClosed=true");
    assert_eq!(asked.iter().filter(leaves_out).count(), asked.len());

    api.answers("GET", RESULTS, &without(0));
    visitor.open(everyone).await;
    visitor.sees("All results reviewed");
    visitor.sees("0 waiting");
    visitor.does_not_see("closed to you");
}

#[tokio::test]
async fn a_task_about_a_report_that_is_gone_is_counted() {
    let (api, mut visitor) = stand_in().await;
    let gone = report(10, "Gone", json!({}));
    lists(&api, TASKS, &[about(20, &gone), about(21, &gone)]);
    lists(&api, RESULTS, &[]);
    visitor.open("/results").await;

    visitor.sees("0 results");
    visitor.sees(
        "2 assigned tasks are about results that cannot be shown here. They stay in the inbox.",
    );
    visitor.does_not_see("All results reviewed");
}

#[tokio::test]
async fn a_patient_whose_name_did_not_come_is_a_patient_all_the_same() {
    let (api, mut visitor) = stand_in().await;
    waiting(&api, &[report(10, "Lipid panel", json!({}))]);
    lists(&api, PATIENTS, &[]);
    visitor.open("/results").await;
    assert!(rows(&visitor, QUEUE)[0].starts_with("Patient record Lipid panel"));

    lists(
        &api,
        PATIENTS,
        &[patient(PATIENT, "Testina", "Patientsson")],
    );
    visitor.reload().await;
    assert!(rows(&visitor, QUEUE)[0].starts_with("Patientsson, Testina OR-100482 Lipid panel"));
}

#[tokio::test]
async fn the_row_that_is_open_says_so() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/results").await;
    let open = |visitor: &Visitor| -> Vec<bool> {
        let queue = visitor.find(Role::List.named(QUEUE));
        let rows = queue.all(Role::ListItem);
        let links = rows.iter().map(|row| row.all(Role::Link)[0]);
        links
            .map(|link| link.attribute("aria-current") == Some("true"))
            .collect()
    };
    assert_eq!(open(&visitor), [true, false, false, false, false]);

    let lipids = clinic.report("Lipid panel").await;
    let row = panels(&visitor)[2].clone();
    visitor.press(Role::Link.named(&row)).await;
    assert_eq!(
        visitor.address(),
        format!("/results?assignment=mine&report={}", lipids.id)
    );
    assert_eq!(open(&visitor), [false, false, true, false, false]);
    visitor.find(Role::Table.named("Lipid panel, values against their reference ranges"));
    // The list is one that the arrow keys go through.
    let queue = visitor.find(Role::List.named(QUEUE));
    assert_eq!(queue.attribute("data-arrows"), Some(""));
}

#[tokio::test]
async fn every_task_of_the_demo_practice_about_a_result_is_in_one_of_the_queues() {
    let clinic = clinic().await;
    let about = Filter::default().is("type", "RESULT").is("status", "OPEN");
    let tasks = clinic.demo.rows::<Task>(&about).await.unwrap();
    let mine = panels(&clinic.doctor("/results").await).len();
    let team = panels(&clinic.doctor("/results?assignment=team").await).len();
    assert_eq!(mine + team, tasks.len());
}
