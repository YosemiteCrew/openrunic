//! The queue of claims and the claim that is open beside it.

use axum::body::Body;
use axum::http::Request;
use openrunic_api_claims::path;
use openrunic_app_core::testing::{Element, Role, StandIn, Visitor};
use openrunic_database::{
    Filter,
    tables::financial::{Claim, ClaimFrequency, ClaimLine, ClaimStatus, ClaimStatusHistory},
};
use serde_json::json;

use crate::support::{Office, amounts, names, nothing, office, row, stand_in};

const CLAIMS: &str = "/billing/claims";
const SCRUB: &str = "Scrub selected claims";
const SUBMIT: &str = "Mark selected claims as submitted";

/// The states in which nobody waits for anything any more.
const OVER: [ClaimStatus; 3] = [ClaimStatus::Paid, ClaimStatus::Rebilled, ClaimStatus::Void];

fn ticked(visitor: &Visitor) -> usize {
    let boxes = visitor.all(Role::Checkbox);
    boxes.iter().filter(|one| one.is_on()).count()
}

async fn states(office: &Office, numbers: &[&str]) -> Vec<ClaimStatus> {
    let mut states = Vec::new();
    for number in numbers {
        states.push(office.claim(number).await.status);
    }
    states
}

#[tokio::test]
async fn every_claim_has_its_state_and_its_age_in_words() {
    let office = office().await;
    let visitor = office.biller(CLAIMS).await;
    assert_eq!(visitor.all(Role::Row).len(), 26 + 1);
    let denied = row(&visitor, "CLM-24061");
    denied.says("Stubbins, Dummonde");
    denied.says("Cedar Mutual Health");
    denied.says("214.00");
    denied.says("Denied");
    row(&visitor, "CLM-24112").says("Scrubbed");
    row(&visitor, "CLM-24118").says("0 d");
    // A claim of the practice itself was never given a number. It goes by whose it is and by the day.
    visitor.find("Select claim of Lorem Ipsumsen, 24 Mar 2026");
}

#[tokio::test]
async fn the_ages_add_up_to_what_is_billed_and_not_paid() {
    let office = office().await;
    let visitor = office.biller(CLAIMS).await;
    let claims = office.every::<Claim>().await;
    let is_over = |claim: &&Claim| OVER.contains(&claim.status);
    assert!(claims.iter().any(|claim| is_over(&claim)));
    let waiting = claims.iter().filter(|claim| !is_over(claim));
    let open = waiting
        .clone()
        .map(|claim| i64::from(claim.total_charged_cents) - i64::from(claim.total_paid_cents));
    let bands = visitor.find(Role::Region.named("Claims by age in state"));
    let text = bands.text();
    assert_eq!(amounts(&text).len(), 4);
    assert_eq!(amounts(&text).iter().sum::<i64>(), open.sum::<i64>());
    // How many claims an age has stands right behind the cents: "$1,681.0011 claims".
    let counts = text.split('.').filter_map(|part| {
        let (count, _) = part.get(2..)?.split_once(" claim")?;
        count.parse::<usize>().ok()
    });
    assert_eq!(counts.sum::<usize>(), waiting.count());
}

#[tokio::test]
async fn a_claim_to_a_second_payer_counts_with_what_the_first_one_has_left() {
    let office = office().await;
    let open = async || {
        let visitor = office.biller(CLAIMS).await;
        let bands = visitor.find(Role::Region.named("Claims by age in state"));
        amounts(&bands.text()).iter().sum::<i64>()
    };
    let before = open().await;
    let claims = office.every::<Claim>().await;
    let one = |status| claims.iter().find(|claim| claim.status == status);
    let first = one(ClaimStatus::Paid).unwrap();
    let second = one(ClaimStatus::Submitted).unwrap();
    let charged = second.total_charged_cents;
    let leaves_15 = json!({
        "totalChargedCents": charged,
        "totalPaidCents": charged - 1_500,
        "totalAdjustedCents": 0,
        "patientResponsibilityCents": 1_500,
    });
    office.changes(first, leaves_15).await;
    let goes_on = json!({
        "patientId": first.patient_id,
        "encounterId": first.encounter_id,
        "secondaryOfId": first.id,
    });
    office.changes(second, goes_on).await;
    // Both ask for the same charges.
    let lines = office.every::<ClaimLine>().await;
    let of_first = lines.iter().find(|line| line.claim_id == first.id).unwrap();
    let practice = office.demo.open().await.unwrap();
    let of_second = Filter::default().is("claimId", second.id);
    let same = json!({ "chargeItemId": of_first.charge_item_id });
    practice
        .update::<ClaimLine>(&of_second, &same)
        .await
        .unwrap();
    practice.commit().await.unwrap();
    assert_eq!(open().await, before - i64::from(charged) + 1_500);
    let confirmed = "The second payer has not confirmed it.";
    office.biller(CLAIMS).await.sees(confirmed);
    // Nobody else is asked for them when the first claim is void.
    office
        .changes(first, json!({ "status": ClaimStatus::Void }))
        .await;
    assert_eq!(open().await, before);
    // It has decided about all of it, so nothing is left to work out.
    office
        .changes(second, json!({ "status": ClaimStatus::Paid }))
        .await;
    office.biller(CLAIMS).await.does_not_see(confirmed);
}

/// The fee sheet writes it: it says which claim it replaces, and only that one says that it goes to a second payer.
#[tokio::test]
async fn a_corrected_claim_to_a_second_payer_is_said_to_be_worked_out_as_well() {
    let office = office().await;
    let confirmed = "The second payer has not confirmed it.";
    office.biller(CLAIMS).await.does_not_see(confirmed);
    let claims = office.every::<Claim>().await;
    let one = |status| claims.iter().find(|claim| claim.status == status).unwrap();
    let first = one(ClaimStatus::Paid);
    let (submitted, denied) = (one(ClaimStatus::Submitted), one(ClaimStatus::Denied));
    // The one that replaces another was recorded after it.
    let (second, corrected) = if submitted.id < denied.id {
        (submitted, denied)
    } else {
        (denied, submitted)
    };
    let lines = office.every::<ClaimLine>().await;
    let charge = lines.iter().find(|line| line.claim_id == first.id);
    let charge = charge.unwrap().charge_item_id;
    for (claim, status, settled, names) in [
        (first, ClaimStatus::Paid, 8_500, json!({})),
        (
            second,
            ClaimStatus::Rebilled,
            0,
            json!({ "secondaryOfId": first.id }),
        ),
        (
            corrected,
            ClaimStatus::Submitted,
            0,
            json!({ "priorClaimId": second.id }),
        ),
    ] {
        let mut says = json!({
            "patientId": first.patient_id,
            "encounterId": first.encounter_id,
            "secondaryOfId": null,
            "priorClaimId": null,
            "status": status,
            "totalChargedCents": 10_000,
            "totalPaidCents": settled,
            "totalAdjustedCents": 0,
            "patientResponsibilityCents": 0,
        });
        let names = names.as_object().unwrap().clone();
        says.as_object_mut().unwrap().extend(names);
        office.changes(claim, says).await;
        let practice = office.demo.open().await.unwrap();
        let of_it = Filter::default().is("claimId", claim.id);
        let same = json!({ "chargeItemId": charge, "chargedCents": 10_000 });
        practice.update::<ClaimLine>(&of_it, &same).await.unwrap();
        practice.commit().await.unwrap();
    }
    office.biller(CLAIMS).await.sees(confirmed);
}

#[tokio::test]
async fn what_still_waits_comes_before_what_is_over() {
    let office = office().await;
    let visitor = office.biller(CLAIMS).await;
    let claims = office.every::<Claim>().await;
    let is_over: Vec<_> = visitor
        .all(Role::Checkbox)
        .iter()
        .filter_map(|tick| {
            let id = tick.attribute("value")?;
            let claim = claims.iter().find(|claim| claim.id.to_string() == id)?;
            Some(OVER.contains(&claim.status))
        })
        .collect();
    assert_eq!(is_over.len(), claims.len());
    assert!(is_over.is_sorted(), "{is_over:?}");
}

#[tokio::test]
async fn thousands_of_paid_claims_are_counted_and_not_read() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", path::CLAIMS, &nothing());
    visitor.open(CLAIMS).await;
    let paid = |api: &StandIn| {
        let asked = api.asked().into_iter().map(|asked| asked.address);
        let paid = asked.filter(|address| address.contains("status=PAID"));
        paid.collect::<Vec<_>>()
    };
    let there = paid(&api).remove(0);
    let many = json!({
        "data": [],
        "page": { "page": 1, "pageSize": 100, "total": 4_312, "totalPages": 44 },
    });
    api.answers("GET", &there, &many);
    visitor.reload().await;
    let states = visitor.find(Role::Group.named("Claim state"));
    states.says("Paid 4,312");
    states.says("All 4,312");
    assert_eq!(paid(&api).len(), 2);
}

/// Whoever looks for a paid claim looks for one of these days, and not for the first that was ever paid.
#[tokio::test]
async fn of_what_is_over_the_latest_hundred_are_listed() {
    let office = office().await;
    let long_ago = office.every::<Claim>().await;
    let long_ago = long_ago.iter().find(|claim| {
        claim.status == ClaimStatus::Paid
            && claim.control_numbers["patientControlNumber"].is_string()
    });
    let long_ago = long_ago.unwrap();
    let practice = office.demo.open().await.unwrap();
    for minute in 0..100 {
        let another = json!({
            "patientId": long_ago.patient_id,
            "encounterId": long_ago.encounter_id,
            "coverageId": long_ago.coverage_id,
            "payerId": long_ago.payer_id,
            "status": "PAID",
            "diagnosisCodes": ["J06.9"],
            "controlNumbers": { "patientControlNumber": format!("LATELY-{minute:03}") },
            "createdAt": format!("2026-12-26T{:02}:{:02}:00Z", 8 + minute / 60, minute % 60),
        });
        practice.insert::<Claim>(&another).await.unwrap();
    }
    practice.commit().await.unwrap();

    let visitor = office.biller("/billing/claims?state=PAID").await;
    assert_eq!(visitor.all(Role::Row).len(), 100 + 1);
    for minute in 0..100 {
        row(&visitor, &format!("LATELY-{minute:03}"));
    }
    let number = &long_ago.control_numbers["patientControlNumber"];
    visitor.does_not_see(number.as_str().unwrap());
}

#[tokio::test]
async fn a_chip_narrows_the_queue_down_to_one_state() {
    let office = office().await;
    let mut visitor = office.biller(CLAIMS).await;
    visitor.press("Denied 2").await;
    assert_eq!(visitor.address(), "/billing/claims?state=DENIED");
    assert_eq!(visitor.all(Role::Row).len(), 2 + 1);
    visitor.does_not_see("CLM-24112");
    visitor.press("All 26").await;
    assert_eq!(visitor.all(Role::Row).len(), 26 + 1);
}

#[tokio::test]
async fn a_state_without_claims_says_which_one_it_is() {
    let office = office().await;
    let visitor = office.biller("/billing/claims?state=VOID").await;
    visitor.find(Role::Heading.named("No void claims"));
    visitor.finds_no(Role::Table);
}

#[tokio::test]
async fn whoever_is_looked_for_is_in_no_address() {
    let office = office().await;
    let mut visitor = office.biller(CLAIMS).await;
    visitor.fill("Search claims", "24061");
    visitor.press_enter("Search claims").await;
    assert_eq!(visitor.address(), CLAIMS);
    assert_eq!(visitor.all(Role::Row).len(), 1 + 1);
    visitor.fill("Search claims", "Stubbins");
    visitor.press_enter("Search claims").await;
    assert_eq!(visitor.all(Role::Row).len(), 3 + 1);
    // A chip keeps what was looked for.
    visitor.press("Denied 2").await;
    assert_eq!(visitor.address(), CLAIMS);
    assert_eq!(visitor.all(Role::Row).len(), 1 + 1);
    visitor.fill("Search claims", "nobody at all");
    visitor.press_enter("Search claims").await;
    visitor.sees("Nothing in this queue matches \"nobody at all\".");
}

#[tokio::test]
async fn a_search_is_still_there_when_a_claim_was_opened_and_closed() {
    let office = office().await;
    let mut visitor = office.biller(CLAIMS).await;
    visitor.fill("Search claims", "Stubbins");
    visitor.press_enter("Search claims").await;
    visitor.press("Open claim CLM-24061").await;
    visitor.find(Role::Dialog.named("Claim CLM-24061"));
    visitor.press("Close").await;
    assert_eq!(visitor.find("Search claims").value(), "Stubbins");
    assert_eq!(visitor.all(Role::Row).len(), 3 + 1);
    assert_eq!(visitor.address(), CLAIMS);
}

#[tokio::test]
async fn a_selection_is_scrubbed_and_the_page_says_what_moved() {
    let office = office().await;
    let mut visitor = office.biller("/billing/claims?state=DRAFT").await;
    visitor.sees("Select claims to act on them.");
    visitor.tick("Select claim CLM-24118");
    visitor.press(Role::Button.named(SCRUB)).await;
    visitor.sees("1 claim scrubbed");
    visitor.does_not_see("openrunic does not send claims itself");
    assert_eq!(
        states(&office, &["CLM-24118"]).await,
        [ClaimStatus::Scrubbed]
    );
    let ledger = office.claim("CLM-24118").await.id;
    let steps: Vec<ClaimStatusHistory> = office.rows("claimId", ledger).await;
    assert!(
        steps
            .iter()
            .any(|step| step.status == ClaimStatus::Scrubbed)
    );
}

#[tokio::test]
async fn a_claim_with_scrub_errors_is_never_moved() {
    let office = office().await;
    let mut visitor = office.biller("/billing/claims?state=DRAFT").await;
    let blocked = visitor.find("Select claim CLM-24120");
    assert!(blocked.is_disabled());
    row(&visitor, "CLM-24120").says("2 scrub errors");
    visitor.press("Select every claim in this view").await;
    assert_eq!(ticked(&visitor), 1);
    visitor.sees("1 selected.");
    // An error that is found while the page is open counts as well.
    let claim = office.claim("CLM-24118").await;
    let reason = json!({ "statusReason": "MOD-59: The code is on the claim twice." });
    office.changes(&claim, reason).await;
    visitor.press(Role::Button.named(SCRUB)).await;
    visitor.sees("No claim was moved");
    visitor.sees("1 claim has scrub errors and stays where it is.");
    assert_eq!(states(&office, &["CLM-24118"]).await, [ClaimStatus::Draft]);
}

#[tokio::test]
async fn a_claim_that_somebody_else_has_moved_is_left_alone() {
    let office = office().await;
    let scrubbed = "/billing/claims?state=SCRUBBED";
    let (mut one, mut other) = (office.biller(scrubbed).await, office.biller(scrubbed).await);
    one.press("Select every claim in this view").await;
    other.tick("Select claim CLM-24112");
    other.press(Role::Button.named(SUBMIT)).await;
    other.sees("1 claim submitted");
    one.press(Role::Button.named(SUBMIT)).await;
    one.sees("2 claims submitted");
    one.sees("1 claim stays where it is: only scrubbed claims can take this step.");
    let submitted = office.claim("CLM-24112").await;
    let steps: Vec<ClaimStatusHistory> = office.rows("claimId", submitted.id).await;
    let sent = steps
        .iter()
        .filter(|step| step.status == ClaimStatus::Submitted);
    assert_eq!(sent.count(), 1);
}

#[tokio::test]
async fn everything_that_is_free_is_submitted_at_once() {
    let office = office().await;
    let mut visitor = office.biller("/billing/claims?state=SCRUBBED").await;
    visitor.press("Select every claim in this view").await;
    visitor.sees("3 selected.");
    visitor.press(Role::Button.named(SUBMIT)).await;
    visitor.sees("3 claims submitted");
    visitor.sees("openrunic does not send claims itself, so pass them on to the payer the way you usually do.");
    let moved = states(&office, &["CLM-24112", "CLM-24113", "CLM-24114"]).await;
    assert_eq!(moved, [ClaimStatus::Submitted; 3]);
}

#[tokio::test]
async fn whoever_ticked_a_claim_that_is_not_there_any_more_is_told() {
    let office = office().await;
    let mut visitor = office.server.signed_in("biller");
    let form = Request::post(CLAIMS)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("claims=00000000-0000-4000-8000-000000000001&step=submit");
    let answer = visitor.send(form.unwrap()).await;
    assert_eq!(answer.status(), 303);
    visitor.open(CLAIMS).await;
    visitor.sees("No claim was moved");
    visitor.sees("1 claim stays where it is: only scrubbed claims can take this step.");
    visitor.does_not_see("openrunic does not send claims itself");
}

#[tokio::test]
async fn nothing_happens_to_a_queue_with_nothing_ticked() {
    let office = office().await;
    let mut visitor = office.biller("/billing/claims?state=SCRUBBED").await;
    visitor.press(Role::Button.named(SUBMIT)).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Nothing selected");
    visitor.sees("Select the claims to act on first.");
    assert_eq!(
        states(&office, &["CLM-24112"]).await,
        [ClaimStatus::Scrubbed]
    );
}

#[tokio::test]
async fn a_tick_can_be_taken_back_and_does_not_outlive_its_state() {
    let office = office().await;
    let mut visitor = office.biller("/billing/claims?state=SCRUBBED").await;
    visitor.press("Select every claim in this view").await;
    assert_eq!(ticked(&visitor), 3);
    visitor.press("Denied 2").await;
    visitor.sees("Select claims to act on them.");
    assert_eq!(ticked(&visitor), 0);
    visitor.press("Scrubbed 3").await;
    visitor.press("Select every claim in this view").await;
    visitor.untick("Select claim CLM-24113");
    visitor.press(Role::Button.named(SUBMIT)).await;
    visitor.sees("2 claims submitted");
    assert_eq!(
        states(&office, &["CLM-24113"]).await,
        [ClaimStatus::Scrubbed]
    );
}

#[tokio::test]
async fn a_claim_without_an_answer_is_neither_moved_nor_left() {
    let office = office().await;
    let mut visitor = office.biller("/billing/claims?state=SCRUBBED").await;
    visitor.press("Select every claim in this view").await;
    let (first, second) = (
        office.claim("CLM-24112").await,
        office.claim("CLM-24113").await,
    );
    for claim in [&first, &second] {
        office.api.is_silent("POST", &path::submit_claim(claim.id));
    }
    office.api.is_silent("GET", &path::claim(second.id));
    visitor.press(Role::Button.named(SUBMIT)).await;
    visitor.sees("1 claim submitted");
    // One of them can still be asked where it is, and it has not moved. The other cannot.
    visitor.sees("1 claim did not move:");
    visitor.sees("No answer came for 1 claim, so nobody knows whether it was moved.");
}

#[tokio::test]
async fn an_open_claim_shows_its_way_its_history_and_its_lines() {
    let office = office().await;
    let mut visitor = office.biller(CLAIMS).await;
    visitor.press("Open claim CLM-24044").await;
    let drawer = visitor.find(Role::Dialog.named("Claim CLM-24044"));
    for text in [
        "Tess Patientsson",
        "Cedar Mutual Health",
        "186.00",
        "142.00",
        "38.00",
        "Lifecycle",
        "Event history",
        "Service lines",
    ] {
        drawer.says(text);
    }
    let claim = office.claim("CLM-24044").await;
    assert_eq!(visitor.address(), format!("{CLAIMS}?claim={}", claim.id));
    let lines: Vec<ClaimLine> = office.rows("claimId", claim.id).await;
    let billed: i32 = lines.iter().map(|line| line.charged_cents).sum();
    assert_eq!(billed, claim.total_charged_cents);
    for line in &lines {
        row(&visitor, &line.code).says("186.00");
    }
    // The way out leads back to where it came from.
    visitor.press("Close").await;
    assert_eq!(visitor.address(), CLAIMS);
    assert!(visitor.all(Role::Dialog).is_empty());
}

#[tokio::test]
async fn the_way_of_a_claim_ends_in_its_state() {
    let office = office().await;
    let mut visitor = office.server.signed_in("biller");
    for (number, state, after) in [
        ("CLM-24118", "Captured", "Paid"),
        ("CLM-24112", "Scrubbed", "Paid"),
        ("CLM-24098", "Submitted", "Paid"),
        ("CLM-24081", "Acknowledged", "Paid"),
        ("CLM-24044", "Paid", ""),
        // It was turned down, so being paid was never the next step.
        ("CLM-24061", "Denied", ""),
        ("CLM-24063", "Rebilled", ""),
    ] {
        let id = office.claim(number).await.id;
        visitor.open(&format!("{CLAIMS}?claim={id}")).await;
        let lists = visitor.all(Role::List);
        let mut ways = lists.iter().map(Element::text);
        let way = ways.find(|text| text.starts_with("Captured")).unwrap();
        let done = way.rsplit_once(" Done").map_or("", |(done, _)| done);
        assert!(done.ends_with(state), "{number}: {way}");
        let left = way.rsplit_once(" Done").map_or("", |(_, left)| left);
        assert_eq!(left.contains("Paid"), after == "Paid", "{number}: {way}");
    }
}

#[tokio::test]
async fn the_headings_in_the_drawer_go_down_one_level_at_a_time() {
    let office = office().await;
    let id = office.claim("CLM-24061").await.id;
    let mut visitor = office.server.signed_in("biller");
    let page = Request::get(format!("{CLAIMS}?claim={id}")).body(Body::empty());
    let answer = visitor.send(page.unwrap()).await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    let headings = page.split("<h").skip(1).filter_map(|rest| {
        let mut letters = rest.chars();
        let level = letters.next()?.to_digit(10)?;
        letters.next().filter(|next| " >".contains(*next))?;
        Some(level)
    });
    let levels: Vec<_> = headings.collect();
    assert_eq!(levels.first(), Some(&1));
    assert!(levels.len() > 4, "{levels:?}");
    assert!(
        levels.windows(2).all(|pair| pair[1] <= pair[0] + 1),
        "{levels:?}"
    );
}

#[tokio::test]
async fn a_denied_claim_says_why_and_is_replaced_once() {
    let office = office().await;
    let denied = office.claim("CLM-24061").await;
    let there = format!("{CLAIMS}?claim={}", denied.id);
    let (mut visitor, mut other) = (office.biller(&there).await, office.biller(&there).await);
    other.press("Correct and rebill").await;
    visitor.sees("CO-16");
    visitor.press("Correct and rebill").await;
    visitor.sees("Correct and rebill CLM-24061 to Cedar Mutual Health.");
    visitor.press("Rebill claim").await;
    visitor.sees("CLM-24061 rebilled");
    assert_eq!(
        office.claim("CLM-24061").await.status,
        ClaimStatus::Rebilled
    );
    let replacements: Vec<Claim> = office.rows("priorClaimId", denied.id).await;
    let [replacement] = replacements.as_slice() else {
        panic!("{replacements:?}");
    };
    assert_eq!(replacement.status, ClaimStatus::Draft);
    assert_eq!(replacement.frequency, ClaimFrequency::Replacement);
    assert_eq!(replacement.total_charged_cents, 21_400);
    assert_eq!(replacement.diagnosis_codes, denied.diagnosis_codes);
    let lines: Vec<ClaimLine> = office.rows("claimId", replacement.id).await;
    let of_the_old: Vec<ClaimLine> = office.rows("claimId", denied.id).await;
    assert_eq!(lines.len(), of_the_old.len());

    // Whoever still has the question open is told the same, and there is still one.
    other.press("Rebill claim").await;
    other.sees("CLM-24061 rebilled");
    assert_eq!(
        office.rows::<Claim>("priorClaimId", denied.id).await.len(),
        1
    );
}

/// No payer has seen a claim that was rejected on its way. One that says it replaces another would be turned back again,
/// because the payer has nothing to replace.
#[tokio::test]
async fn a_rejected_claim_is_billed_again_as_an_original() {
    let office = office().await;
    let rejected = [
        office.claim("CLM-24098").await,
        office.claim("CLM-24099").await,
    ];
    for claim in &rejected {
        let why = "A7: The subscriber was not found.";
        let turned_back = json!({ "status": "REJECTED", "statusReason": why });
        office.changes(claim, turned_back).await;
    }
    let there = format!("{CLAIMS}?claim={}", rejected[0].id);
    let mut visitor = office.biller(&there).await;
    visitor.sees("The subscriber was not found.");
    visitor.press("Correct and rebill").await;
    visitor.sees("Correct and rebill CLM-24098 to");
    visitor.press("Rebill claim").await;
    visitor.sees("CLM-24098 rebilled");

    // The same for many of them at once.
    visitor.open("/billing/claims?state=REJECTED").await;
    visitor.press("Select every claim in this view").await;
    visitor
        .press(Role::Button.named("Correct and rebill selected claims"))
        .await;
    visitor.sees("1 claim rebilled");
    for claim in &rejected {
        let again: Vec<Claim> = office.rows("priorClaimId", claim.id).await;
        let [again] = again.as_slice() else {
            panic!("{again:?}");
        };
        assert_eq!(again.status, ClaimStatus::Draft);
        assert_eq!(again.frequency, ClaimFrequency::Original);
        assert_eq!(again.total_charged_cents, claim.total_charged_cents);
    }
    assert_eq!(
        states(&office, &["CLM-24098", "CLM-24099"]).await,
        [ClaimStatus::Rebilled; 2]
    );
}

/// Nothing has gone out yet, so whoever finds a mistake after the check can still put it right.
#[tokio::test]
async fn a_scrubbed_claim_is_taken_back_and_corrected() {
    let office = office().await;
    let claim = office.claim("CLM-24112").await;
    let there = format!("{CLAIMS}?claim={}", claim.id);
    let locked = "This visit is in the claim pipeline.";
    let sheet = format!("/billing/charges?visit={}&correct=true", claim.encounter_id);
    let mut visitor = office.biller(&sheet).await;
    visitor.sees(locked);
    visitor.open(&there).await;
    visitor.press("Take back to correct").await;
    visitor.sees("CLM-24112 taken back");
    assert_eq!(states(&office, &["CLM-24112"]).await, [ClaimStatus::Draft]);
    assert_eq!(visitor.address(), sheet);
    visitor.does_not_see(locked);

    // One that somebody has sent in the meantime is on its way.
    let sent = office.claim("CLM-24113").await;
    let there = format!("{CLAIMS}?claim={}", sent.id);
    visitor.open(&there).await;
    let biller = office.demo.signed_in_as("biller");
    let answer = biller.post(&path::submit_claim(sent.id), &json!({})).await;
    assert_eq!(answer.status, 200);
    visitor.press("Take back to correct").await;
    assert_eq!(visitor.status(), 422);
    let quicker = "This claim did not move: somebody has changed it in the meantime.";
    visitor.find(Role::Alert).says(quicker);
    visitor.does_not_see("expected one of");
    visitor.finds_no("Take back to correct");
    assert_eq!(
        states(&office, &["CLM-24113"]).await,
        [ClaimStatus::Submitted]
    );
}

/// Two people have the same claim open, and one of them gives it up. The other one's page still asks whether to bill it again.
#[tokio::test]
async fn a_claim_that_was_voided_in_the_meantime_is_not_billed_again() {
    let office = office().await;
    let claim = office.claim("CLM-24061").await;
    let mut visitor = office.biller(&format!("{CLAIMS}?claim={}", claim.id)).await;
    visitor.press("Correct and rebill").await;
    let biller = office.demo.signed_in_as("biller");
    let void = json!({ "status": "VOID", "source": "user" });
    let answer = biller.post(&path::claim_status(claim.id), &void).await;
    assert_eq!(answer.status, 200, "{answer}");
    visitor.press("Rebill claim").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("This claim did not move: somebody has changed it in the meantime.");
    visitor.does_not_see("expected one of");
    assert_eq!(states(&office, &["CLM-24061"]).await, [ClaimStatus::Void]);
}

#[tokio::test]
async fn a_replacement_whose_answer_got_lost_is_looked_for() {
    let office = office().await;
    let denied = office.claim("CLM-24061").await;
    let lines: Vec<ClaimLine> = office.rows("claimId", denied.id).await;
    let biller = office.demo.signed_in_as("biller");
    let replacement = json!({
        "patientId": denied.patient_id, "encounterId": denied.encounter_id,
        "coverageId": denied.coverage_id, "payerId": denied.payer_id,
        "diagnosisCodes": denied.diagnosis_codes, "priorClaimId": denied.id,
        "lines": [{
            "chargeItemId": lines[0].charge_item_id, "sequence": 1, "code": lines[0].code,
            "chargedCents": 21_400, "serviceDateFrom": lines[0].service_date_from,
        }],
    });
    let made = biller.post(path::CLAIMS, &replacement).await;
    assert_eq!(made.status, 201);

    // The other denied claim gets none, because the API does not answer any more.
    let mut visitor = office.biller("/billing/claims?state=DENIED").await;
    visitor.press("Select every claim in this view").await;
    office.api.is_silent("POST", path::CLAIMS);
    visitor
        .press(Role::Button.named("Correct and rebill selected claims"))
        .await;
    visitor.sees("1 claim rebilled");
    visitor.sees("1 claim is marked as rebilled, but has no replacement yet.");
}

#[tokio::test]
async fn a_rebilled_claim_without_a_replacement_can_still_get_one() {
    let office = office().await;
    let claim = office.claim("CLM-24063").await;
    let mut visitor = office.biller(&format!("{CLAIMS}?claim={}", claim.id)).await;
    visitor.sees("This claim is marked as rebilled and has no replacement yet.");
    visitor.press("Rebill claim").await;
    visitor.sees("CLM-24063 rebilled");
    assert_eq!(
        office.rows::<Claim>("priorClaimId", claim.id).await.len(),
        1
    );
}

#[tokio::test]
async fn scrub_errors_lead_to_the_fee_sheet() {
    let office = office().await;
    let claim = office.claim("CLM-24120").await;
    let visitor = office.biller(&format!("{CLAIMS}?claim={}", claim.id)).await;
    let dialog = visitor.find(Role::Dialog.named("Claim CLM-24120"));
    dialog.says("Fix before submitting");
    let links = visitor.all(Role::Link);
    let fix = links
        .iter()
        .filter(|link| link.name() == "Fix on the fee sheet");
    let there = format!("/billing/charges?visit={}&correct=true", claim.encounter_id);
    let addresses: Vec<_> = fix.map(|link| link.attribute("href").unwrap()).collect();
    assert_eq!(addresses, [there.as_str(), there.as_str()]);
}

#[tokio::test]
async fn a_claim_that_nobody_knows_has_no_page() {
    let office = office().await;
    let unknown = "00000000-0000-4000-8000-000000000001";
    let visitor = office.biller(&format!("{CLAIMS}?claim={unknown}")).await;
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn whoever_may_not_see_claims_is_told_so() {
    let office = office().await;
    let visitor = office.at("clinician", CLAIMS).await;
    visitor.sees("Your role cannot open this");
    visitor.finds_no(Role::Table);
    visitor.finds_no("Select every claim in this view");
}

#[tokio::test]
async fn a_queue_that_did_not_come_says_so_and_offers_nothing_to_do() {
    let (api, mut visitor) = stand_in().await;
    api.says("GET", path::CLAIMS, 500, &json!({}));
    visitor.open("/billing/claims?state=SCRUBBED").await;
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    visitor.finds_no(SUBMIT);
    api.answers("GET", path::CLAIMS, &nothing());
    visitor.press("Try again").await;
    visitor.find(Role::Heading.named("No scrubbed claims"));
}

#[tokio::test]
async fn everything_on_the_page_is_a_command_as_well() {
    let office = office().await;
    let visitor = office.biller(CLAIMS).await;
    let commands = names(&visitor, Role::Option);
    for name in [
        SCRUB,
        SUBMIT,
        "Select every claim in this view",
        "Show denied claims",
    ] {
        assert!(
            commands.iter().any(|one| one == name),
            "{name}: {commands:?}"
        );
    }
}
