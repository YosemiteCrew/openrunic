//! The billing pages of somebody who cannot open every account of the practice. They have what is open, say how much is not,
//! and never call something done while they cannot know it.

use axum::http::Request;
use openrunic_api_payments::path::WORKLIST;
use openrunic_api_payments::worklist::{NextAction, Worklist, WorklistEntry};
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::tables::clinical::Encounter;
use openrunic_database::tables::financial::{ChargeItem, Claim, ClaimStatus, Remittance};
use openrunic_database::tables::practice::Facility;
use openrunic_database::tables::registration::Patient;
use serde_json::json;

use crate::support::{Office, office};

const BILLING: &str = "/billing";
const CHARGES: &str = "/billing/charges";
const CLAIMS: &str = "/billing/claims";
const REMITTANCE: &str = "/billing/remittance";

/// What every page says about the accounts that it leaves out.
fn closed(count: usize) -> String {
    format!(
        "{count} more entries are in accounts that are closed to you, so they are not shown here."
    )
}

fn says_nothing_is_closed(visitor: &Visitor) {
    visitor.does_not_see("closed to you");
}

#[tokio::test]
async fn the_queue_has_the_claims_that_are_open_and_says_how_many_are_not() {
    let office = office().await;
    let all = office.every::<Claim>().await.len();
    let mut visitor = office.biller_only_at(&["SPR"], CLAIMS).await;
    let listed = visitor.all(Role::Row).len() - 1;
    assert!(0 < listed && listed < all, "{listed} of {all}");
    visitor.sees(&closed(all - listed));
    visitor.sees("everybody who works at a site where the patient has ever been");
    let states = visitor.find(Role::Group.named("Claim state"));
    states.says(&format!("All {listed}"));
    // One state without a claim of theirs has none that they can open, and the page says both.
    visitor.open(&format!("{CLAIMS}?state=REJECTED")).await;
    visitor.sees("No rejected claims");
    visitor.sees(&closed(all - listed));

    // Nobody can say that there are none when all of them are closed.
    let visitor = office.biller_only_at(&[], CLAIMS).await;
    visitor.sees(&closed(all));
    visitor.does_not_see("No claims");

    says_nothing_is_closed(&office.biller(CLAIMS).await);
}

/// A name that stands in the list and that a search does not find looks like a patient without a claim.
#[tokio::test]
async fn a_search_finds_whoever_another_site_has_registered() {
    let office = office().await;
    let here = office.demo.id_of::<Facility>("code", "SPR").await.unwrap();
    let mut visitor = office.biller_only_at(&["SPR"], CLAIMS).await;
    let who = office.patient("Stubbins").await;
    assert_ne!(who.primary_facility_id, Some(here));
    let listed = |visitor: &Visitor| {
        let rows = visitor.all(Role::Row);
        rows.iter()
            .filter(|row| row.text().contains("Stubbins"))
            .count()
    };
    let known = listed(&visitor);
    assert!(known > 0);

    visitor.fill("Search claims", "Stubbins");
    visitor.press_enter("Search claims").await;
    assert_eq!(
        (listed(&visitor), visitor.all(Role::Row).len()),
        (known, known + 1)
    );
}

#[tokio::test]
async fn the_first_page_does_not_say_that_nothing_waits_while_something_is_closed() {
    let office = office().await;
    let claims = office.every::<Claim>().await;
    let is_counted = |claim: &&Claim| {
        use ClaimStatus::{Denied, Rejected, Scrubbed};
        matches!(claim.status, Scrubbed | Denied | Rejected)
    };
    let owed = office.demo.signed_in_as("biller").get(WORKLIST).await;
    let owed: Worklist = owed.json().unwrap();
    assert!(
        owed.items
            .iter()
            .any(|one| one.action != NextAction::Settled)
    );
    let owes = |one: &&WorklistEntry| one.action != NextAction::Settled;
    let all = claims.iter().filter(is_counted).count() + owed.items.iter().filter(owes).count();

    let mut visitor = office.biller_only_at(&[], BILLING).await;
    let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
    strip.says("Ready to submit");
    strip.says("0 claims");
    visitor.sees(&closed(all));
    visitor.does_not_see("Nothing waiting");
    visitor.does_not_see("Nothing aged");
    // No number is green either. That would say the same without a word.
    let page = visitor
        .send(Request::get(BILLING).body(String::new()).unwrap())
        .await;
    let page = String::from_utf8(page.into_body()).unwrap();
    assert!(page.contains("or-vital-stat--neutral"), "{page}");
    assert!(!page.contains("or-vital-stat--success"), "{page}");

    let visitor = office.biller_only_at(&["SPR"], BILLING).await;
    visitor.sees("more entries are in accounts that are closed to you");
    says_nothing_is_closed(&office.biller(BILLING).await);
}

#[tokio::test]
async fn a_remittance_with_closed_accounts_is_for_somebody_who_can_open_all_of_them() {
    let office = office().await;
    let remittances = office.every::<Remittance>().await;
    let one = remittances
        .iter()
        .find(|one| one.check_or_eft_number.as_deref() == Some("EFT-8839002"));
    let there = format!("{REMITTANCE}?advice={}", one.unwrap().id);
    let mut visitor = office.biller_only_at(&["SPR"], &there).await;
    visitor.sees(&closed(2));
    visitor.sees("Only somebody who can open every account in it can work on this remittance.");
    let summary = visitor.find(Role::Region.named("Posting summary"));
    summary.says("3 service lines");
    // The lines that are missing are why the others do not come to what was paid.
    visitor.does_not_see("The payer says that it paid");
    assert_eq!(
        visitor
            .find(Role::Table.named("Service lines on EFT-8839002"))
            .rows()
            .len(),
        1
    );
    visitor.finds_no("Post the payment");
    // Nor does an address that somebody has kept ask them.
    let asking = format!("{there}&confirm=true");
    visitor.open(&asking).await;
    visitor.finds_no(Role::AlertDialog);

    let mut visitor = office.biller(&there).await;
    visitor.find("Post the payment");
    says_nothing_is_closed(&visitor);
    visitor.open(&asking).await;
    visitor.find(Role::AlertDialog);
}

#[tokio::test]
async fn whoever_works_on_such_a_remittance_all_the_same_hears_who_can() {
    let office = office().await;
    let number = "EFT-8839002";
    let remittances = office.every::<Remittance>().await;
    let is_it = |one: &&Remittance| one.check_or_eft_number.as_deref() == Some(number);
    let before = remittances.iter().find(is_it).unwrap();
    let mut visitor = office.biller_only_at(&["SPR"], BILLING).await;
    // The page has no button for it. A page from before, or somebody who writes the request themselves, still asks.
    let mut sends = async |step: &str| {
        let post = Request::post(REMITTANCE)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("advice={}&step={step}&method=EFT", before.id));
        let answer = visitor.send(post.unwrap()).await;
        let status = answer.status();
        (status, String::from_utf8(answer.into_body()).unwrap())
    };
    // Nobody is asked whether to post what the API will refuse.
    let (_, page) = sends("ask").await;
    assert!(page.contains(number), "{page}");
    assert!(!page.contains("alertdialog"), "{page}");
    let (status, page) = sends("post").await;
    assert_eq!(status, 422);
    let why = "This remittance has lines about accounts that you cannot open (2).";
    assert!(page.contains(why), "{page}");
    assert!(!page.contains("alertdialog"), "{page}");
    let remittances = office.every::<Remittance>().await;
    let after = remittances.iter().find(is_it).unwrap();
    assert_eq!(after.status, before.status);
    assert_eq!(after.posted_at, None);
}

/// Somebody has written a visit down for the wrong person, who has never been here otherwise, at a site where nobody else
/// came on that day, and has charged for it. So nobody looks after them.
async fn wrote_down_a_visit_by_mistake(office: &Office) {
    let visits = office.every::<Encounter>().await;
    let today = |visit: &&Encounter| visit.started_at.to_string().starts_with("2026-08-12T08");
    let like = visits.iter().find(today).unwrap();
    let patient = json!({
        "mrn": "OR-909090",
        "givenName": "Testina",
        "familyName": "Mistaken",
        "birthDate": "1990-01-01",
    });
    let patient: Patient = office.demo.insert(&patient).await.unwrap();
    let site = office
        .demo
        .id_of::<Facility>("code", "BIRCH")
        .await
        .unwrap();
    let mistake = json!({
        "patientId": patient.id,
        "providerId": like.provider_id,
        "facilityId": site,
        "class": like.class,
        "status": "ENTERED_IN_ERROR",
        "startedAt": like.started_at,
    });
    let mistake: Encounter = office.demo.insert(&mistake).await.unwrap();
    let charge = json!({
        "patientId": patient.id,
        "encounterId": mistake.id,
        "facilityId": site,
        "renderingProviderId": like.provider_id,
        "code": "DEMO-MISTAKE-1",
        "codeSystem": "http://example.invalid/fs/demo-procedures",
        "display": "Demo procedure for the wrong person",
        "units": 1,
        "unitPriceCents": 100,
        "totalPriceCents": 100,
        "serviceDate": "2026-08-12",
        "status": "OPEN",
    });
    office.demo.insert::<ChargeItem>(&charge).await.unwrap();
}

#[tokio::test]
async fn a_visit_in_a_closed_chart_takes_no_fee_sheet_away() {
    let office = office().await;
    let before = office.biller(CHARGES).await;
    let offered = |visitor: &Visitor| visitor.find("Visit").all(Role::Option).len();
    let visits = offered(&before);
    says_nothing_is_closed(&before);
    wrote_down_a_visit_by_mistake(&office).await;
    let visitor = office.biller(CHARGES).await;
    assert_eq!(offered(&visitor), visits);
    visitor.sees("1 more entry is in a chart that is closed to you, so it is not shown here.");

    // The codes that were charged lately are one press away all the same, but for the one of that visit.
    let buttons = visitor.all(Role::Button);
    let codes: Vec<_> = buttons.iter().map(Element::name).collect();
    assert!(codes.iter().any(|name| name.starts_with("Add DEMO-")));
    assert!(!codes.iter().any(|name| name.contains("DEMO-MISTAKE-1")));

    // Where it is all there was, nobody can say that nobody came.
    let mut visitor = office.biller_only_at(&["BIRCH"], CHARGES).await;
    visitor.sees("1 more entry is in a chart that is closed to you, so it is not shown here.");
    visitor.does_not_see("No visits");
    visitor.open(&format!("{CHARGES}?day=2026-08-11")).await;
    visitor.sees("No visits");
    says_nothing_is_closed(&visitor);
}
