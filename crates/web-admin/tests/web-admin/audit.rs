//! The audit trail: the list, its filters, one event, and the file.

use axum::http::Request;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::records::AuditEvent;
use openrunic_database::tables::registration::Patient;
use serde_json::json;
use uuid::Uuid;

use openrunic_api_platform::path;

use crate::support::{Practice, names, practice, row};

const AUDIT: &str = "/admin/audit";

/// The file with the events, line by line.
fn lines(visitor: &Visitor) -> Vec<String> {
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    file.lines().map(str::to_owned).collect()
}

/// The address of the event with this action and this name.
async fn event(practice: &Practice, action: &str, who: &str) -> String {
    let events: Vec<AuditEvent> = practice.every().await;
    let is_it =
        |event: &&AuditEvent| event.action == action && event.actor_display.as_deref() == Some(who);
    format!("{AUDIT}/{}", events.iter().find(is_it).unwrap().id)
}

/// A trail with this many events in it, of which the API gives a page.
fn many(total: u64, page: u64) -> serde_json::Value {
    let event = |number: u64| {
        json!({
            "id": Uuid::from_u128(number.into()),
            "seq": number.to_string(),
            "occurredAt": "2026-08-12T09:00:00.000Z",
            "actorType": "service",
            "actorId": "example-program",
            "actorDisplay": "Example program",
            "action": "phi.read",
            "targetType": "Patient",
            "targetId": null,
            "patientId": null,
            "encounterId": null,
            "facilityId": null,
            "purposeOfUse": null,
            "breakglass": false,
            "outcome": "success",
            "sourceIp": null,
            "userAgent": null,
            "metadata": null,
            "prevHash": "00",
            "hash": "01",
        })
    };
    let newest = total - (page - 1) * 100;
    let events: Vec<_> = (0..newest.min(100))
        .map(|before| event(newest - before))
        .collect();
    let page =
        json!({ "page": page, "pageSize": 100, "total": total, "totalPages": total.div_ceil(100) });
    json!({ "data": events, "page": page })
}

#[tokio::test]
async fn the_page_says_first_that_nothing_in_it_can_be_changed() {
    let practice = practice().await;
    let visitor = practice.admin(AUDIT).await;
    visitor.sees("This record is append-only.");
    visitor.sees("Every access to patient data, in the order it happened.");
    visitor.sees("Read only");
    for name in names(&visitor, Role::Button)
        .into_iter()
        .chain(names(&visitor, Role::Link))
    {
        let name = name.to_lowercase();
        for word in ["delete", "remove", "edit", "change"] {
            assert!(!name.contains(word), "{name}");
        }
    }
}

#[tokio::test]
async fn every_event_says_who_did_what_to_whose_chart_and_what_for() {
    let practice = practice().await;
    let visitor = practice.admin(AUDIT).await;
    visitor.find(Role::Table.named("Audit events, newest first"));
    let read = row(&visitor, "Chart summary");
    for text in [
        "12 Aug, 10:18",
        "Rosa Mbeki",
        "Staff",
        "Patient read",
        "Tess Patientsson",
        "OR-100482",
        "Treatment",
    ] {
        read.says(text);
    }
    // The newest stands first.
    let first = visitor.find(Role::Table).rows().into_iter().next().unwrap();
    assert!(
        first.iter().any(|cell| cell.contains("Chart summary")),
        "{first:?}"
    );
    // A change is a signature or a submission only when that is what it was.
    row(&visitor, "Acute visit note").says("Note sign");
    row(&visitor, "HbA1c, routine").says("Order sign");
    row(&visitor, "CLM-24098").says("Claim submit");
    // What has no name here stands as it was written down.
    row(&visitor, "Allergy added").says("allergy.created");
    row(&visitor, "Wrong one-time code").says("Refused or failed");
}

#[tokio::test]
async fn emergency_access_is_marked_with_a_word() {
    let practice = practice().await;
    let visitor = practice.admin(AUDIT).await;
    let emergency = row(&visitor, "Restricted chart opened outside care team");
    emergency.says("Breakglass");
    emergency.says("Breakglass read");
    emergency.says("Ingrid Lindqvist");
}

#[tokio::test]
async fn an_event_without_a_chart_says_so() {
    let practice = practice().await;
    let visitor = practice.admin(AUDIT).await;
    row(&visitor, "Scheduling / default visit length").says("No chart context");
    let visitor = practice
        .admin(&event(&practice, "organisation.updated", "Nils Farkas").await)
        .await;
    let dialog = visitor.find(Role::Dialog);
    dialog.says("Patient No chart context");
    dialog.says("MRN No chart context");
}

/// A look at a list is one event about everybody in it, and there is no single patient to name. "No chart" would be wrong.
#[tokio::test]
async fn an_event_about_several_charts_says_so() {
    let practice = practice().await;
    let mut trail = many(1, 1);
    let charts = json!([Uuid::from_u128(7), Uuid::from_u128(8)]);
    trail["data"][0]["metadata"] = json!({ "patientIds": charts });
    practice.api.answers("GET", path::AUDIT, &trail);
    let mut visitor = practice.admin(AUDIT).await;
    let read = row(&visitor, "Example program");
    read.says("Patient data read");
    read.says("Several charts");
    visitor.press("Export CSV").await;
    let file = lines(&visitor);
    assert!(file[1].contains("Several charts"), "{file:?}");
}

#[tokio::test]
async fn emergency_access_can_be_looked_at_by_itself() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    visitor.sees(", 1 breakglass");
    visitor.tick("Breakglass only");
    visitor.press("Apply the filters").await;
    visitor.sees("1 event, 1 breakglass");
    assert_eq!(visitor.find(Role::Table).rows().len(), 1);
    assert!(visitor.address().contains("breakglass=true"));
}

/// The command drops everything that would hide it, and keeps the days.
#[tokio::test]
async fn the_command_for_emergency_access_drops_the_filters_that_would_hide_it() {
    let practice = practice().await;
    let address = "/admin/audit?from=2026-08-10&to=2026-08-12&purpose=HPAYMT&action=chart.access";
    let mut visitor = practice.admin(address).await;
    visitor
        .press(Role::Option.named("Show breakglass access only"))
        .await;
    let address = visitor.address().to_owned();
    assert_eq!(
        address,
        "/admin/audit?from=2026-08-10&to=2026-08-12&breakglass=true"
    );
    visitor.sees("1 event, 1 breakglass");
    assert_eq!(visitor.find("From").value(), "2026-08-10");
}

#[tokio::test]
async fn the_lists_narrow_it_down_to_one_person_one_action_and_one_purpose() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    let all = visitor.find(Role::Table).rows().len();
    for (list, choice, mark) in [
        ("Actor", "Rosa Mbeki", "Rosa Mbeki"),
        ("Action", "Patient read", "Patient read"),
        ("Purpose of use", "Payment", "Payment"),
    ] {
        visitor.open(AUDIT).await;
        visitor.choose(list, choice);
        visitor.press("Apply the filters").await;
        assert_eq!(visitor.find(list).chosen(), choice);
        let rows = visitor.find(Role::Table).rows();
        assert!(!rows.is_empty() && rows.len() < all, "{list}");
        for row in rows {
            assert!(row.join(" ").contains(mark), "{row:?}");
        }
    }
}

/// Both days count: what happened on the last one is in it, up to midnight.
#[tokio::test]
async fn the_period_has_both_its_days_in_it() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    assert_eq!(visitor.find("From").value(), "2026-08-01");
    assert_eq!(visitor.find("To").value(), "2026-08-31");
    visitor.fill("From", "2026-08-11");
    visitor.fill("To", "2026-08-11");
    visitor.press("Apply the filters").await;
    visitor.sees("Ledger and statement history");
    visitor.does_not_see("Chart summary");
    visitor
        .open("/admin/audit?from=2026-08-12&to=2026-08-12")
        .await;
    visitor.sees("Chart summary");
    visitor.does_not_see("Ledger and statement history");
}

/// What the API writes down by itself is what an auditor looks for most: who was refused, and who has read what.
#[tokio::test]
async fn what_the_api_writes_down_by_itself_has_a_name_to_look_for() {
    let practice = practice().await;
    let _ = practice.at("read-only", AUDIT).await;
    let mut visitor = practice.admin(AUDIT).await;
    for (code, name) in [
        ("authorisation.denied", "Not permitted"),
        ("phi.read", "Patient data read"),
        ("chart.access.denied", "Chart refused"),
        ("breakGlass.denied", "Breakglass refused"),
        ("audit.verified", "Hash chain checked"),
        ("export.created", "Export ordered"),
        ("export.downloaded", "Export downloaded"),
    ] {
        visitor.choose("Action", name);
        visitor.press("Apply the filters").await;
        assert!(
            visitor.address().contains(&format!("action={code}")),
            "{name}: {}",
            visitor.address()
        );
    }
    // The API writes down when it really was, and the practice lives in August.
    visitor
        .open("/admin/audit?action=authorisation.denied&to=2999-12-31")
        .await;
    let refused = visitor.find(Role::Table).rows();
    assert_eq!(refused.len(), 1, "one look is one refusal: {refused:?}");
    assert!(refused[0].join(" ").contains("Not permitted"));
}

#[tokio::test]
async fn a_period_in_which_nothing_happened_says_so_and_leads_back() {
    let practice = practice().await;
    let address = "/admin/audit?from=2026-08-01&to=2026-08-31&action=garden.watered&purpose=TREAT";
    let mut visitor = practice.admin(address).await;
    visitor.find(Role::Heading.named("No events match this query"));
    visitor.sees("0 events");
    visitor.finds_no(Role::Table);
    // What was asked for stands in its list, or the page would say that every action is shown.
    assert_eq!(visitor.find("Action").chosen(), "garden.watered");
    visitor.press("Clear the filters").await;
    assert_eq!(
        visitor.address(),
        "/admin/audit?from=2026-08-01&to=2026-08-31"
    );
    visitor.sees("Chart summary");
}

/// "Who has looked at this chart?" is asked by somebody with a document in their hand.
#[tokio::test]
async fn an_mrn_alone_says_who_touched_a_chart() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    visitor.fill("Patient MRN", " or-100482 ");
    visitor.press_enter("Patient MRN").await;
    let rows = visitor.find(Role::Table).rows();
    assert!(!rows.is_empty());
    for row in rows {
        assert!(row.join(" ").contains("OR-100482"), "{row:?}");
    }
    assert!(!visitor.address().to_lowercase().contains("or-100482"));
    // The other filters go on with it, and the address has the identifier and not the number.
    visitor.choose("Purpose of use", "Treatment");
    visitor.press("Apply the filters").await;
    let patients: Vec<Patient> = practice.every().await;
    let testina = patients
        .iter()
        .find(|patient| patient.mrn == "OR-100482")
        .unwrap();
    assert!(
        visitor
            .address()
            .contains(&format!("patient={}", testina.id))
    );
    assert_eq!(visitor.find("Patient MRN").value(), "OR-100482");

    visitor.fill("Patient MRN", "");
    visitor.press_enter("Patient MRN").await;
    // Everybody again, and still only what was for a treatment.
    visitor.sees("Restricted chart opened outside care team");
    visitor.does_not_see("Scheduling / default visit length");
}

#[tokio::test]
async fn an_mrn_that_nobody_has_is_said_at_the_field() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    visitor.fill("Patient MRN", "OR-000000");
    visitor.press_enter("Patient MRN").await;
    assert_eq!(visitor.status(), 422);
    let field = visitor.find("Patient MRN");
    assert_eq!(field.mistake().as_deref(), Some("No patient has this MRN."));
    assert_eq!(field.value(), "OR-000000");
    // The events of everybody would look like the answer, on the page and in the file.
    visitor.find(Role::Heading.named("No events match this query"));
    visitor.finds_no(Role::Table);
    visitor.press("Export CSV").await;
    assert_eq!(lines(&visitor).len(), 1);
    // Changing another filter does not bring them back, and something says why there are none.
    visitor.tick("Breakglass only");
    visitor.press("Apply the filters").await;
    visitor.finds_no(Role::Table);
    assert!(visitor.find("One chart only").is_on());
}

/// The program in the browser looks an MRN up while somebody types it. It shows the answer only when the form in it goes
/// to the same address as the one that is typed into, whoever was found.
#[tokio::test]
async fn an_mrn_is_looked_up_while_it_is_typed() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    visitor.fill("Patient MRN", "OR-100482");
    visitor.leave("Patient MRN").await;
    let rows = visitor.find(Role::Table).rows();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|row| row.join(" ").contains("OR-100482")));

    let goes_to = |page: Vec<u8>| {
        let page = String::from_utf8(page).unwrap();
        let (_, form) = page.split_once(r#"<form id="chart""#).unwrap();
        let (_, action) = form.split_once(r#" action=""#).unwrap();
        action.split_once('"').unwrap().0.to_owned()
    };
    let there = "/admin/audit?purpose=TREAT";
    let page = visitor.send(Request::get(there).body("").unwrap()).await;
    let before = goes_to(page.into_body());
    for typed in ["OR-1004", "OR-100482"] {
        let request = Request::post(there)
            .header("origin", "https://openrunic.example.org")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("mrn={typed}&left=mrn"))
            .unwrap();
        let answer = visitor.send(request).await;
        assert_eq!(answer.status(), 200);
        assert_eq!(goes_to(answer.into_body()), before, "{typed}");
    }
}

/// Whose chart it is could not be found out. That is neither "no patient" nor "no events".
#[tokio::test]
async fn an_mrn_that_could_not_be_looked_up_stays_and_can_be_sent_again() {
    let practice = practice().await;
    let mut visitor = practice.admin(AUDIT).await;
    let patients = openrunic_api_patients::path::PATIENTS;
    practice.api.says("GET", patients, 500, &json!({}));
    visitor.fill("Patient MRN", "OR-100482");
    visitor.press_enter("Patient MRN").await;
    for _ in 0..2 {
        visitor
            .find(Role::Alert)
            .says("The server could not answer");
        assert_eq!(visitor.find("Patient MRN").value(), "OR-100482");
        visitor.does_not_see("No patient has this MRN.");
        visitor.does_not_see("No events match this query");
        let asked = practice.asked(patients).len();
        visitor.press("Try again").await;
        assert_eq!(practice.asked(patients).len(), asked + 1);
    }
    // Nobody knows that there is no such chart, so the address does not say it either.
    visitor.press("Apply the filters").await;
    assert!(!visitor.address().contains("patient="));
}

/// An auditor gets an address from a colleague that is about one chart. They have no field for an MRN that would say so.
#[tokio::test]
async fn a_chart_in_the_address_is_said_to_whoever_may_not_know_whose_it_is() {
    let practice = practice().await;
    let patients: Vec<Patient> = practice.every().await;
    let is_testina = |patient: &&Patient| patient.mrn == "OR-100482";
    let testina = patients.iter().find(is_testina).unwrap().id;
    let mut visitor = practice
        .at("auditor", &format!("{AUDIT}?patient={testina}"))
        .await;
    let some = visitor.find(Role::Table).rows().len();
    assert!(visitor.find("One chart only").is_on());
    // It goes on with the other filters until somebody takes it away.
    visitor.press("Apply the filters").await;
    assert!(visitor.address().contains(&format!("patient={testina}")));
    visitor.untick("One chart only");
    visitor.press("Apply the filters").await;
    assert!(!visitor.address().contains("patient="));
    assert!(visitor.find(Role::Table).rows().len() > some);
    visitor.finds_no("One chart only");
    // Whoever knows whose chart it is reads that instead.
    let visitor = practice.admin(&format!("{AUDIT}?patient={testina}")).await;
    assert_eq!(visitor.find("Patient MRN").value(), "OR-100482");
    visitor.finds_no("One chart only");
    // Nobody has this one, so nothing else would say why there is nothing.
    let nobody = format!("{AUDIT}?patient={}", Uuid::nil());
    let visitor = practice.admin(&nobody).await;
    visitor.sees("0 events");
    assert!(visitor.find("One chart only").is_on());
}

#[tokio::test]
async fn an_event_opens_with_the_reason_and_its_place_in_the_chain() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/audit?breakglass=true").await;
    let events: Vec<AuditEvent> = practice.every().await;
    let emergency = events.iter().find(|event| event.breakglass).unwrap();
    visitor
        .press(&format!("Open event {}", emergency.seq))
        .await;
    let dialog = visitor.find(Role::Dialog.named("Breakglass read"));
    for text in [
        "12 Aug 2026, 09:44",
        &format!("#{}", emergency.seq),
        "Read only",
        "Emergency access outside the care team.",
        "The reason given was: ",
        "Actor Ingrid Lindqvist",
        "Kind of actor Staff",
        "Outcome Done",
        "Hash chain",
        "Each event is hashed together with",
        &emergency.prev_hash,
        &emergency.hash,
    ] {
        dialog.says(text);
    }
    let reason = emergency.metadata.as_ref().unwrap()["reason"]
        .as_str()
        .unwrap();
    dialog.says(reason);
    assert_eq!(dialog.all(Role::Heading).len(), 2);
    // Nobody has checked anything yet, so nothing says that it is in order.
    visitor.does_not_see("verified");
    visitor
        .press(
            Role::Link
                .named("Close")
                .within(Role::Dialog, "Breakglass read"),
        )
        .await;
    assert_eq!(visitor.address(), "/admin/audit?breakglass=true");
}

/// "48,211" is what a number becomes that is counted. This one is copied into a letter, and has to be found again.
#[tokio::test]
async fn the_number_of_an_event_is_written_as_it_is_kept() {
    let practice = practice().await;
    practice.api.answers("GET", path::AUDIT, &many(48_211, 1));
    let visitor = practice.admin(AUDIT).await;
    visitor.sees("#48211");
    visitor.find("Open event 48211");
    visitor.sees("48,211 events");
}

#[tokio::test]
async fn a_long_trail_is_turned_page_by_page_and_says_where_it_is() {
    let practice = practice().await;
    practice.api.answers("GET", path::AUDIT, &many(250, 1));
    let mut visitor = practice.admin("/admin/audit?purpose=TREAT").await;
    visitor.sees("Events 1 to 100 of 250");
    visitor.finds_no("Newer events");
    practice.api.answers("GET", path::AUDIT, &many(250, 3));
    visitor.press("Older events").await;
    assert_eq!(visitor.address(), "/admin/audit?purpose=TREAT&page=2");
    let asked = practice.asked(path::AUDIT);
    assert!(
        asked
            .iter()
            .any(|asked| asked.contains("page=2&pageSize=100")),
        "{asked:?}"
    );
    visitor.sees("Events 201 to 250 of 250");
    visitor.finds_no("Older events");
    visitor.find("Newer events");
}

/// Somebody has kept the address of a page, and a new month has begun since.
#[tokio::test]
async fn a_page_that_is_not_there_any_more_shows_the_last_one() {
    let practice = practice().await;
    let mut visitor = practice
        .admin("/admin/audit?action=chart.access&page=9")
        .await;
    let last = visitor.find(Role::Table).rows();
    assert!(!last.is_empty());
    visitor.does_not_see("Events 801 to");
    visitor.open("/admin/audit?action=chart.access").await;
    assert_eq!(visitor.find(Role::Table).rows(), last);
}

#[tokio::test]
async fn the_file_has_every_event_that_was_found() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/audit?breakglass=true").await;
    visitor.press("Export these events").await;
    assert_eq!(
        visitor.header("content-disposition"),
        Some(r#"attachment; filename="audit-2026-08-01-to-2026-08-31.csv""#)
    );
    let file = lines(&visitor);
    let [head, emergency] = &file[..] else {
        panic!("{file:?}");
    };
    assert!(head.contains("Sequence,When,Actor,Kind of actor,Action,Outcome,Target,Patient MRN"));
    for text in [
        "2026-08-12T09:44:11.000Z",
        "Ingrid Lindqvist",
        "Breakglass read",
        "Patient: Restricted chart opened outside care team",
        "Yes",
    ] {
        assert!(emergency.contains(text), "{emergency}");
    }
    // It says nothing about being written down itself, because the API does not write that down.
    visitor.does_not_see("recorded in this trail");
}

#[tokio::test]
async fn the_file_is_a_command_and_a_button_beside_the_filters_as_well() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/audit?action=chart.access").await;
    for what in [
        Role::Option.named("Export the filtered audit trail"),
        "Export CSV".into(),
    ] {
        visitor.press(what).await;
        let file = lines(&visitor);
        assert!(file.len() > 1);
        assert!(
            file[1..].iter().all(|line| line.contains("Patient read")),
            "{file:?}"
        );
    }
}

/// A file in which something is missing, without a word about it, would be worse than none.
#[tokio::test]
async fn a_trail_that_is_too_long_for_a_file_says_so() {
    let practice = practice().await;
    practice.api.answers("GET", path::AUDIT, &many(10_001, 1));
    let mut visitor = practice.admin(AUDIT).await;
    visitor.sees("A file holds 10,000 events at most, and there are 10,001 in this period.");
    for name in ["Export these events", "Export CSV"] {
        visitor.finds_no(name);
    }
    visitor.open("/admin/audit/export").await;
    assert_ne!(visitor.status(), 200);
    visitor.sees("A file holds 10,000 events at most");
}

/// An auditor reads the trail and nothing else. The page must not make the API write a refusal into the very list that is
/// being read, and it must not look as if there had been no patient.
#[tokio::test]
async fn an_auditor_reads_the_trail_without_being_refused_anything() {
    let practice = practice().await;
    let mut visitor = practice.at("auditor", AUDIT).await;
    let read = row(&visitor, "Chart summary");
    read.says("Rosa Mbeki");
    read.says("Not available to you");
    visitor.does_not_see("OR-100482");
    visitor.finds_no("Patient MRN");
    visitor.choose("Actor", "Rosa Mbeki");
    for path in [path::USERS, openrunic_api_patients::path::PATIENTS] {
        assert!(practice.asked(path).is_empty(), "{path} was asked for");
    }
    let trail = practice.demo.trail().await.unwrap();
    assert!(
        !trail
            .iter()
            .any(|event| event.action == "authorisation.denied")
    );
    // In the file as well: an empty cell would say that there was no patient.
    visitor
        .open("/admin/audit/export?action=chart.access.breakGlass")
        .await;
    let file = lines(&visitor);
    assert!(file[1].contains("Not available to you"), "{file:?}");
}

/// Names that did not come are not names that somebody may not know. A file in which they are missing must not leave the
/// practice.
#[tokio::test]
async fn patients_that_did_not_come_are_not_called_unavailable() {
    let practice = practice().await;
    let patients = openrunic_api_patients::path::PATIENTS;
    practice.api.says("GET", patients, 500, &json!({}));
    let mut visitor = practice.admin(AUDIT).await;
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    visitor.does_not_see("Not available to you");
    visitor.open("/admin/audit/export").await;
    assert_ne!(visitor.status(), 200);
    assert!(visitor.file().is_none());
}

#[tokio::test]
async fn whoever_may_not_read_the_trail_is_told_so() {
    let practice = practice().await;
    for role in ["read-only", "clinician", "front-desk"] {
        let mut visitor = practice.at(role, AUDIT).await;
        visitor.find(Role::Alert).says("Your role cannot open this");
        visitor.finds_no(Role::Table);
        // Neither the file nor the check would do more for them.
        for control in ["Export these events", "Export CSV", "Check the hash chain"] {
            visitor.finds_no(Role::Link.named(control));
        }
        visitor.finds_no(Role::Option.named("Export the filtered audit trail"));
        visitor.open("/admin/audit/export").await;
        assert_eq!(visitor.status(), 403, "{role}");
    }
}

#[tokio::test]
async fn a_trail_that_did_not_come_says_so_and_can_be_asked_for_again() {
    let practice = practice().await;
    practice.api.says("GET", path::AUDIT, 500, &json!({}));
    let visitor = practice.admin(AUDIT).await;
    let alert = visitor.find(Role::Alert);
    alert.says("The server could not answer");
    alert.says("audit events");
    visitor.find("Try again");
    visitor.does_not_see("No events match this query");
    visitor.does_not_see("0 events");
}

#[tokio::test]
async fn an_event_that_is_not_there_is_not_found() {
    let practice = practice().await;
    let visitor = practice.admin(&format!("{AUDIT}/{}", Uuid::nil())).await;
    assert_eq!(visitor.status(), 404);
    visitor.find(Role::Alert).says("could not find this event");
}

/// The count is written the way the reader writes numbers.
#[tokio::test]
async fn a_count_is_written_as_the_reader_writes_numbers() {
    let practice = practice().await;
    practice.api.answers("GET", path::AUDIT, &many(12_345, 1));
    let mut visitor = practice.server.signed_in("admin");
    visitor.reads("es");
    visitor.open(AUDIT).await;
    visitor.sees("12.345 eventos, 12.345 de emergencia");
}
