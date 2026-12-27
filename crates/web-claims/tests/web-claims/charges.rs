//! The fee sheet of a visit, up to the claim that is made of it.

use openrunic_api_claims::path;
use openrunic_api_clinical::path::{PROBLEMS, problem};
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::clinical::{Condition, Encounter};
use openrunic_database::tables::financial::{
    ChargeItem, ChargeItemStatus, Claim, ClaimFrequency, ClaimLine, ClaimStatus, Payment,
    PaymentAllocation,
};
use openrunic_database::tables::registration::Coverage;
use serde_json::json;

use crate::support::{Office, amounts, names, nothing, office, row, stand_in};

const CHARGES: &str = "/billing/charges";
const VISIT: &str = "DEMO-VISIT-30";
const DRAW: &str = "DEMO-DRAW-1";
const TRACING: &str = "DEMO-ECG-1";
const LINK: &str = "Link Z00.00 General adult medical examination to DEMO-ECG-1";
const READY: &str = "Mark ready for billing";

/// The visit of the day that somebody with this family name has.
async fn visit_of(office: &Office, family: &str) -> Encounter {
    let patient = office.patient(family).await.id;
    let visits: Vec<Encounter> = office.rows("patientId", patient).await;
    let today = |visit: &&Encounter| visit.started_at.to_string().starts_with("2026-08-12T08");
    visits.iter().find(today).unwrap().clone()
}

/// What is on the sheet of a visit now, without what was removed.
async fn kept(office: &Office, visit: &Encounter) -> Vec<ChargeItem> {
    let mut charges: Vec<ChargeItem> = office.rows("encounterId", visit.id).await;
    charges.retain(|charge| charge.status != ChargeItemStatus::Voided);
    charges
}

async fn charge(office: &Office, visit: &Encounter, code: &str) -> ChargeItem {
    let charges = kept(office, visit).await;
    charges
        .into_iter()
        .find(|charge| charge.code == code)
        .unwrap()
}

/// The three amounts below the charges: what they come to, what was collected, and what the payer is asked for.
fn sums(visitor: &Visitor) -> Vec<i64> {
    let text = visitor.text();
    let (_, sums) = text.rsplit_once("Charges ").unwrap();
    amounts(sums).into_iter().take(3).collect()
}

#[tokio::test]
async fn the_first_visit_of_the_day_is_open_with_what_its_charges_come_to() {
    let office = office().await;
    let visitor = office.biller(CHARGES).await;
    visitor.find(Role::Heading.named("Tess Patientsson"));
    assert_eq!(visitor.find("Visit").chosen(), "08:00 Patientsson, Tess");
    visitor.sees("Copay collected");
    row(&visitor, VISIT).says("186.00");
    row(&visitor, DRAW).says("18.00");
    row(&visitor, TRACING).says("96.00");
    // 186.00, 18.00 and 96.00, less the copay of 30.00.
    assert_eq!(sums(&visitor), [30_000, 3_000, 27_000]);
}

#[tokio::test]
async fn a_charge_without_a_diagnosis_blocks_billing_and_linking_one_frees_it() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    row(&visitor, TRACING).says("Not justified");
    visitor.sees("1 error blocks billing. See the scrub panel.");
    visitor.sees("DEMO-ECG-1 has no diagnosis linked.");
    assert!(visitor.find(READY).is_disabled());

    visitor.press(LINK).await;
    row(&visitor, TRACING).says("Z00.00");
    visitor.sees("Charges are clean.");
    visitor.sees("Nothing blocks this visit from billing.");
    assert!(!visitor.find(READY).is_disabled());
    let visit = visit_of(&office, "Patientsson").await;
    let tracing = charge(&office, &visit, TRACING).await;
    assert_eq!(tracing.diagnosis_pointers, [3]);

    let unlink = LINK.replace("Link", "Unlink").replace(" to ", " from ");
    assert_eq!(
        visitor.find(&unlink).attribute("aria-pressed"),
        Some("true")
    );
    visitor.press(&unlink).await;
    row(&visitor, TRACING).says("Not justified");
}

#[tokio::test]
async fn several_errors_are_counted_as_several() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor
        .press("Unlink E78.5 Hyperlipidaemia, unspecified from DEMO-DRAW-1")
        .await;
    visitor.sees("2 errors block billing. See the scrub panel.");
}

#[tokio::test]
async fn the_same_code_twice_needs_a_modifier() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.does_not_see("more than once");
    visitor.press("Add DEMO-DRAW-1, Demo blood draw").await;
    visitor.sees("DEMO-DRAW-1 appears more than once without a modifier.");
    // It is something to look at, and no reason to keep the visit from billing.
    visitor.sees("1 to review.");
}

#[tokio::test]
async fn the_copay_is_taken_short_or_not_owed() {
    let office = office().await;
    let patient = office.patient("Patientsson").await.id;
    let coverages: Vec<Coverage> = office.rows("patientId", patient).await;
    let first = coverages.iter().find(|one| one.member_id == "ZZ-4471-08");
    let there = path::coverage(first.unwrap().id);
    let biller = office.demo.signed_in_as("biller");
    let mut visitor = office.biller(CHARGES).await;
    for (cents, badge, finding) in [
        (3_000, "Copay collected $30.00", false),
        (2_000, "Copay collected $30.00", false),
        (5_050, "Copay outstanding $20.50", true),
        (0, "No copay due", false),
    ] {
        let copay = json!({ "copayCents": cents });
        assert_eq!(biller.patch(&there, &copay).await.status, 200);
        visitor.reload().await;
        visitor.sees(badge);
        let is_said = visitor.text().contains("Copay of $20.50 is not collected.");
        assert_eq!(is_said, finding, "{cents}");
    }
}

/// What they pay online comes through a partner. Nobody at the desk is to ask for it a second time.
#[tokio::test]
async fn a_copay_that_was_paid_online_is_collected() {
    let office = office().await;
    let patient = office.patient("Patientsson").await.id;
    let coverages: Vec<Coverage> = office.rows("patientId", patient).await;
    let first = coverages.iter().find(|one| one.member_id == "ZZ-4471-08");
    let there = path::coverage(first.unwrap().id);
    let biller = office.demo.signed_in_as("biller");
    let copay = json!({ "copayCents": 5_050 });
    assert_eq!(biller.patch(&there, &copay).await.status, 200);
    let visit = visit_of(&office, "Patientsson").await;
    let charge = charge(&office, &visit, "DEMO-ECG-1").await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.sees("Copay outstanding $20.50");
    for (source, badge) in [
        ("PAYER_ERA", "Copay outstanding $20.50"),
        ("ADAPTER", "Copay collected $50.50"),
    ] {
        let payment = json!({
            "patientId": patient, "source": source, "method": "CARD", "status": "POSTED",
            "amountCents": 2_050, "receivedAt": visit.started_at, "postedAt": visit.started_at,
        });
        let payment: Payment = office.demo.insert(&payment).await.unwrap();
        let part = json!({
            "paymentId": payment.id, "patientId": patient, "chargeItemId": charge.id, "amountCents": 2_050,
        });
        let _: PaymentAllocation = office.demo.insert(&part).await.unwrap();
        visitor.reload().await;
        visitor.sees(badge);
    }
}

#[tokio::test]
async fn one_charge_locks_and_no_charge_is_an_error() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press("Remove DEMO-ECG-1").await;
    visitor.press("Remove DEMO-DRAW-1").await;
    visitor.press(READY).await;
    let question = visitor.find(Role::AlertDialog.named(READY));
    question.says("1 charge locks and a claim is created for Tess Patientsson.");
    visitor.press("Cancel").await;
    visitor.press("Remove DEMO-VISIT-30").await;
    visitor.sees("No charges captured. Add at least one code");
    assert!(visitor.find(READY).is_disabled());
    assert_eq!(sums(&visitor), [0, 3_000, 0]);
}

#[tokio::test]
async fn the_command_for_a_charge_leads_to_the_search() {
    let office = office().await;
    let visitor = office.biller(CHARGES).await;
    let command = visitor.find(Role::Option.named("Add charge"));
    assert_eq!(command.attribute("href"), Some("#sheet-q"));
    let search = visitor.find("Search CPT and HCPCS");
    assert_eq!(search.attribute("id"), Some("sheet-q"));
}

#[tokio::test]
async fn units_multiply_the_price_and_are_saved() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.fill("Units for DEMO-DRAW-1", "3");
    visitor.press("Save changes").await;
    visitor.sees("Fee sheet saved");
    row(&visitor, DRAW).says("54.00");
    assert_eq!(sums(&visitor), [33_600, 3_000, 30_600]);
    let visit = visit_of(&office, "Patientsson").await;
    let draw = charge(&office, &visit, DRAW).await;
    assert_eq!((draw.units, draw.total_price_cents), (3.0, 5_400));

    for wrong in ["0", "-1", "1.5", ""] {
        visitor.fill("Units for DEMO-DRAW-1", wrong);
        visitor.press("Save changes").await;
        assert_eq!(visitor.status(), 422, "{wrong}");
        let mistake = visitor.find("Units for DEMO-DRAW-1").mistake();
        assert_eq!(mistake.as_deref(), Some("Enter a whole number, 1 or more."));
    }
    visitor.fill("Units for DEMO-DRAW-1", "2000000");
    visitor.press("Save changes").await;
    visitor.sees("This comes to more than one charge can be.");
    assert_eq!(charge(&office, &visit, DRAW).await.total_price_cents, 5_400);
}

#[tokio::test]
async fn saving_a_sheet_does_not_take_back_what_somebody_else_has_changed() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let mut visitor = office.biller(CHARGES).await;
    let mut other = office.biller(CHARGES).await;
    other.fill("Units for DEMO-DRAW-1", "3");
    other.choose("Modifier for DEMO-ECG-1", "59 distinct procedure");
    other.press("Save changes").await;

    visitor.fill("Units for DEMO-VISIT-30", "2");
    visitor.press(LINK).await;
    for (code, units, modifiers) in [(VISIT, 2.0, "25"), (DRAW, 3.0, ""), (TRACING, 1.0, "59")] {
        let charge = charge(&office, &visit, code).await;
        let stored = (charge.units, charge.modifiers.join(" "));
        assert_eq!(stored, (units, modifiers.to_owned()), "{code}");
    }
    assert_eq!(visitor.find("Units for DEMO-DRAW-1").value(), "3");
}

#[tokio::test]
async fn whoever_types_over_the_change_of_somebody_else_is_told_first() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let mut visitor = office.biller(CHARGES).await;
    let mut other = office.biller(CHARGES).await;
    other.fill("Units for DEMO-DRAW-1", "3");
    other.press("Save changes").await;

    visitor.fill("Units for DEMO-DRAW-1", "2");
    // Looking at the sum decides nothing, so the question is still open afterwards.
    visitor.press_enter("Units for DEMO-DRAW-1").await;
    visitor.press("Save changes").await;
    assert_eq!(visitor.status(), 422);
    let units = visitor.find("Units for DEMO-DRAW-1");
    assert_eq!(units.value(), "2");
    let mistake = units.mistake().unwrap_or_default();
    assert!(mistake.contains("Somebody has changed this charge in the meantime. Units: 3."));
    assert_eq!(charge(&office, &visit, DRAW).await.units, 3.0);

    visitor.press("Save changes").await;
    visitor.sees("Fee sheet saved");
    assert_eq!(charge(&office, &visit, DRAW).await.units, 2.0);
}

#[tokio::test]
async fn enter_in_a_field_shows_the_sum_and_removes_nothing() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.fill("Units for DEMO-DRAW-1", "2");
    visitor.press_enter("Units for DEMO-DRAW-1").await;
    assert_eq!(sums(&visitor), [31_800, 3_000, 28_800]);
    let visit = visit_of(&office, "Patientsson").await;
    let on_sheet: i32 = kept(&office, &visit)
        .await
        .iter()
        .map(|one| one.total_price_cents)
        .sum();
    assert_eq!(on_sheet, 30_000);
}

#[tokio::test]
async fn a_modifier_is_put_on_a_charge_and_taken_off_again() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    let visit = visit_of(&office, "Patientsson").await;
    visitor.choose("Modifier for DEMO-ECG-1", "59 distinct procedure");
    visitor.press("Save changes").await;
    assert_eq!(charge(&office, &visit, TRACING).await.modifiers, ["59"]);
    visitor.choose("Modifier for DEMO-ECG-1", "None");
    // Every button saves what was chosen, and not only the one that says so.
    visitor.press(LINK).await;
    assert!(charge(&office, &visit, TRACING).await.modifiers.is_empty());
}

#[tokio::test]
async fn a_modifier_that_the_list_does_not_have_stays() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let id = charge(&office, &visit, TRACING).await.id;
    let biller = office.demo.signed_in_as("biller");
    let change = json!({ "modifiers": ["TC", "LT"] });
    assert_eq!(biller.patch(&path::charge(id), &change).await.status, 200);
    let mut visitor = office.biller(CHARGES).await;
    assert_eq!(visitor.find("Modifier for DEMO-ECG-1").value(), "TC");
    row(&visitor, TRACING).says("LT");
    visitor.press(LINK).await;
    assert_eq!(
        charge(&office, &visit, TRACING).await.modifiers,
        ["TC", "LT"]
    );
}

#[tokio::test]
async fn a_code_is_found_by_its_description_and_added_at_its_last_price() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.fill("Search CPT and HCPCS", "dipstick");
    visitor.press_enter("Search CPT and HCPCS").await;
    let found = visitor.find(Role::Button.named("DEMO-URINE-1 Urine dipstick test $22.00"));
    found.says("22.00");
    visitor
        .press("DEMO-URINE-1 Urine dipstick test $22.00")
        .await;
    visitor.sees("DEMO-URINE-1 added");
    visitor.sees("Link a diagnosis to it.");
    assert_eq!(visitor.find("Search CPT and HCPCS").value(), "");
    row(&visitor, "DEMO-URINE-1").says("Not justified");
    let visit = visit_of(&office, "Patientsson").await;
    let added = charge(&office, &visit, "DEMO-URINE-1").await;
    assert_eq!(
        (added.units, added.unit_price_cents, added.total_price_cents),
        (1.0, 2_200, 2_200)
    );
    assert_eq!(added.rendering_provider_id, visit.provider_id);
    assert_eq!(added.service_date.to_string(), "2026-08-12");

    visitor.fill("Search CPT and HCPCS", "zebra");
    visitor.press_enter("Search CPT and HCPCS").await;
    visitor.sees("No code matches \"zebra\". Try the code number or a shorter word.");
}

#[tokio::test]
async fn a_code_that_was_charged_lately_is_one_press_away() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor
        .press("Add DEMO-FLU-1, Influenza vaccine, one dose")
        .await;
    visitor.sees("DEMO-FLU-1 added");
    row(&visitor, "DEMO-FLU-1").says("41.00");
}

#[tokio::test]
async fn a_price_that_was_a_mistake_is_not_offered_again() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.fill("Code", "DEMO-FLU-1");
    visitor.fill("Description", "Influenza vaccine, one dose");
    visitor.fill("Price per unit", "4.10");
    visitor.press("Add this code").await;
    visitor.sees("DEMO-FLU-1 added");
    visitor.press("Remove DEMO-FLU-1").await;

    visitor
        .press("Add DEMO-FLU-1, Influenza vaccine, one dose")
        .await;
    let vaccine = charge(&office, &visit, "DEMO-FLU-1").await;
    assert_eq!(vaccine.unit_price_cents, 4_100);
}

#[tokio::test]
async fn a_code_that_nobody_has_charged_yet_is_typed() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press("Add this code").await;
    assert_eq!(visitor.status(), 422);
    assert_eq!(
        visitor.find("Code").mistake().as_deref(),
        Some("Enter the code.")
    );
    assert!(visitor.find("Description").mistake().is_some());
    assert!(visitor.find("Price per unit").mistake().is_some());
    visitor.fill("Code", "DEMO-CAST-1");
    visitor.fill("Description", "Short arm cast");
    visitor.fill("Price per unit", "1,250");
    visitor.press("Add this code").await;
    let mistake = visitor.find("Price per unit").mistake();
    assert_eq!(
        mistake.as_deref(),
        Some("Enter an amount such as 38 or 38.50.")
    );
    visitor.fill("Price per unit", "38.05");
    visitor.press("Add this code").await;
    visitor.sees("DEMO-CAST-1 added");
    let visit = visit_of(&office, "Patientsson").await;
    let cast = charge(&office, &visit, "DEMO-CAST-1").await;
    assert_eq!(
        (cast.total_price_cents, cast.display.as_str()),
        (3_805, "Short arm cast")
    );
}

#[tokio::test]
async fn a_code_that_was_typed_and_not_added_is_not_forgotten() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    visitor.fill("Code", "DEMO-CAST-1");
    visitor.fill("Units for DEMO-DRAW-1", "2");
    for button in ["Save changes", READY, "Remove DEMO-DRAW-1"] {
        visitor.press(button).await;
        assert_eq!(visitor.status(), 422, "{button}");
        let code = visitor.find("Code");
        assert_eq!(code.value(), "DEMO-CAST-1");
        let mistake = "This code is not on the sheet yet. Add it, or empty these fields.";
        assert_eq!(code.mistake().as_deref(), Some(mistake));
    }
    assert_eq!(charge(&office, &visit, DRAW).await.units, 1.0);

    visitor.fill("Code", "");
    visitor.press("Save changes").await;
    visitor.sees("Fee sheet saved");
    assert_eq!(charge(&office, &visit, DRAW).await.units, 2.0);
}

#[tokio::test]
async fn a_removed_charge_stays_on_the_sheet_without_its_money_and_can_come_back() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press("Remove DEMO-ECG-1").await;
    visitor.sees("Charge removed");
    row(&visitor, TRACING).says("Removed");
    assert_eq!(amounts(&row(&visitor, TRACING).text()), [0]);
    assert_eq!(sums(&visitor), [20_400, 3_000, 17_400]);
    visitor.finds_no("Units for DEMO-ECG-1");
    let visit = visit_of(&office, "Patientsson").await;
    assert_eq!(kept(&office, &visit).await.len(), 2);

    visitor.press("Restore DEMO-ECG-1").await;
    visitor.sees("Charge restored");
    assert_eq!(sums(&visitor), [30_000, 3_000, 27_000]);
    // It is there once, and not a second time as the one that was removed.
    row(&visitor, TRACING).says("Not justified");
    assert_eq!(
        charge(&office, &visit, TRACING).await.total_price_cents,
        9_600
    );
}

#[tokio::test]
async fn a_charge_has_room_for_four_diagnoses_and_not_for_five() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let clinician = office.demo.signed_in_as("clinician");
    for (code, display) in [("J45.909", "Asthma"), ("M54.50", "Low back pain")] {
        let found = json!({
            "patientId": visit.patient_id,
            "encounterId": visit.id,
            "category": "ENCOUNTER_DIAGNOSIS",
            "code": code,
            "display": display,
        });
        assert_eq!(clinician.post(PROBLEMS, &found).await.status, 201);
    }
    let id = charge(&office, &visit, TRACING).await.id;
    let biller = office.demo.signed_in_as("biller");
    // The visit has no ninth diagnosis, so that one takes no room.
    let change = json!({ "diagnosisPointers": [1, 2, 9, 4] });
    assert_eq!(biller.patch(&path::charge(id), &change).await.status, 200);
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    assert_eq!(
        charge(&office, &visit, TRACING).await.diagnosis_pointers,
        [1, 2, 4, 3]
    );
    visitor
        .press("Link M54.50 Low back pain to DEMO-ECG-1")
        .await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("DEMO-ECG-1 already has four diagnoses. Unlink one of them first.");
}

#[tokio::test]
async fn a_place_without_a_diagnosis_pays_for_nothing() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let id = charge(&office, &visit, TRACING).await.id;
    let biller = office.demo.signed_in_as("biller");
    let change = json!({ "diagnosisPointers": [9] });
    assert_eq!(biller.patch(&path::charge(id), &change).await.status, 200);
    let visitor = office.biller(CHARGES).await;
    row(&visitor, TRACING).says("Not justified");
    assert!(visitor.find(READY).is_disabled());
}

#[tokio::test]
async fn a_diagnosis_that_turned_out_to_be_wrong_is_on_no_claim() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    let found: Vec<Condition> = office.rows("encounterId", visit.id).await;
    let wrong = found.iter().find(|one| one.code == "E78.5").unwrap();
    let clinician = office.demo.signed_in_as("clinician");
    let refuted = json!({ "verificationStatus": "REFUTED" });
    let answer = clinician.patch(&problem(wrong.id), &refuted).await;
    assert_eq!(answer.status, 200);

    visitor.reload().await;
    row(&visitor, DRAW).says("Not justified");
    visitor.does_not_see("E78.5");
    let buttons = names(&visitor, Role::Button);
    let is_link = |name: &&String| name.starts_with("Link I10 ") && name.ends_with(DRAW);
    visitor
        .press(buttons.iter().find(is_link).unwrap().as_str())
        .await;
    visitor.press(READY).await;
    visitor.press("Mark ready").await;
    visitor.sees("Visit marked ready");

    let claims: Vec<Claim> = office.rows("encounterId", visit.id).await;
    assert_eq!(claims[0].diagnosis_codes, ["I10", "Z00.00"]);
    let lines: Vec<ClaimLine> = office.rows("claimId", claims[0].id).await;
    for (code, places) in [(DRAW, [1]), (TRACING, [2])] {
        let line = lines.iter().find(|line| line.code == code).unwrap();
        assert_eq!(line.diagnosis_pointers, places, "{code}");
    }
}

#[tokio::test]
async fn a_visit_is_marked_ready_once_and_becomes_one_claim() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    visitor.press(READY).await;
    let question = visitor.find(Role::AlertDialog.named(READY));
    question.says("3 charges lock and a claim is created for Tess Patientsson.");
    visitor.press("Cancel").await;
    assert!(visitor.all(Role::AlertDialog).is_empty());
    let visit = visit_of(&office, "Patientsson").await;
    assert!(
        office
            .rows::<Claim>("encounterId", visit.id)
            .await
            .is_empty()
    );

    let mut other = office.biller(CHARGES).await;
    other.press(READY).await;
    visitor.press(READY).await;
    visitor.press("Mark ready").await;
    visitor.sees("Visit marked ready");
    visitor.sees("A claim was created from 3 charges.");
    visitor.sees("This visit is in the claim pipeline.");
    assert!(visitor.find(READY).is_disabled());
    assert!(visitor.find("Units for DEMO-DRAW-1").is_disabled());

    other.press("Mark ready").await;
    assert_eq!(other.status(), 422);
    other.sees("Somebody has marked this visit ready in the meantime.");

    let claims: Vec<Claim> = office.rows("encounterId", visit.id).await;
    let [claim] = claims.as_slice() else {
        panic!("{claims:?}");
    };
    assert_eq!(claim.total_charged_cents, 30_000);
    assert_eq!(claim.status, ClaimStatus::Draft);
    assert_eq!(claim.frequency, ClaimFrequency::Original);
    assert_eq!(claim.diagnosis_codes, ["I10", "E78.5", "Z00.00"]);
    let coverage: Vec<Coverage> = office.rows("id", claim.coverage_id).await;
    assert_eq!(coverage[0].member_id, "ZZ-4471-08");
    let mut lines: Vec<ClaimLine> = office.rows("claimId", claim.id).await;
    lines.sort_by_key(|line| line.sequence);
    let lines: Vec<_> = lines
        .iter()
        .map(|line| (line.sequence, line.code.as_str(), line.charged_cents))
        .collect();
    assert_eq!(
        lines,
        [(1, VISIT, 18_600), (2, DRAW, 1_800), (3, TRACING, 9_600)]
    );
}

#[tokio::test]
async fn two_who_mark_a_visit_ready_at_the_same_moment_make_one_claim() {
    let office = office().await;
    let visit = visit_of(&office, "Patientsson").await;
    let (mut one, mut other) = (office.biller(CHARGES).await, office.biller(CHARGES).await);
    one.press(LINK).await;
    one.press(READY).await;
    other.reload().await;
    other.press(READY).await;
    one.press("Mark ready").await;
    // The other one has looked for a claim twice, for the page and right before making one, when that one gets there.
    office.api.answers_once("GET", path::CLAIMS, &nothing());
    office.api.answers_once("GET", path::CLAIMS, &nothing());
    other.press("Mark ready").await;
    assert_eq!(other.status(), 422);
    other.sees("Somebody has marked this visit ready in the meantime.");

    let mut claims: Vec<Claim> = office.rows("encounterId", visit.id).await;
    claims.sort_by_key(|claim| claim.id);
    let states: Vec<_> = claims.iter().map(|claim| claim.status).collect();
    assert_eq!(states, [ClaimStatus::Draft, ClaimStatus::Void]);
}

#[tokio::test]
async fn a_sheet_that_still_has_an_error_is_not_billed_even_when_it_is_asked_for() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    visitor.press(READY).await;
    // Somebody else takes the diagnosis away while the question stands.
    let mut other = office.biller(CHARGES).await;
    let unlink = LINK.replace("Link", "Unlink").replace(" to ", " from ");
    other.press(&unlink).await;
    visitor.press("Mark ready").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("1 error blocks billing.");
    let visit = visit_of(&office, "Patientsson").await;
    assert!(
        office
            .rows::<Claim>("encounterId", visit.id)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_draft_is_corrected_on_the_fee_sheet_and_replaced() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    visitor.press(READY).await;
    visitor.press("Mark ready").await;
    let visit = visit_of(&office, "Patientsson").await;
    let there = format!("{CHARGES}?visit={}&correct=true", visit.id);
    visitor.open(&there).await;
    visitor.sees("Marking it ready again replaces the claim that was made from it.");
    visitor.press("Remove DEMO-DRAW-1").await;
    visitor.press(READY).await;
    visitor.press("Mark ready").await;
    let claims: Vec<Claim> = office.rows("encounterId", visit.id).await;
    let mut claims: Vec<_> = claims
        .iter()
        .map(|claim| (claim.status, claim.total_charged_cents))
        .collect();
    claims.sort_by_key(|(_, cents)| *cents);
    assert_eq!(
        claims,
        [(ClaimStatus::Draft, 28_200), (ClaimStatus::Void, 30_000)]
    );

    // As soon as it is on its way, nothing about it can be corrected here.
    let claims: Vec<Claim> = office.rows("encounterId", visit.id).await;
    let draft = claims
        .iter()
        .find(|claim| claim.status == ClaimStatus::Draft);
    let biller = office.demo.signed_in_as("biller");
    let scrubbed = biller
        .post(&path::scrub_claim(draft.unwrap().id), &json!({}))
        .await;
    assert_eq!(scrubbed.status, 200);
    visitor.open(&there).await;
    visitor.sees("This visit is in the claim pipeline.");
    assert!(visitor.find(READY).is_disabled());
}

#[tokio::test]
async fn without_an_insurance_there_is_nobody_to_send_a_claim_to() {
    let office = office().await;
    let patient = office.patient("Patientsson").await.id;
    let coverages: Vec<Coverage> = office.rows("patientId", patient).await;
    let biller = office.demo.signed_in_as("biller");
    for coverage in coverages {
        let over = json!({ "status": "CANCELLED" });
        let answer = biller.patch(&path::coverage(coverage.id), &over).await;
        assert_eq!(answer.status, 200);
    }
    let mut visitor = office.biller(CHARGES).await;
    visitor.press(LINK).await;
    visitor.sees("No insurance on file covers this visit.");
    assert!(visitor.find(READY).is_disabled());
}

#[tokio::test]
async fn the_next_visit_is_a_command_and_the_last_one_leads_to_the_first() {
    let office = office().await;
    let mut visitor = office.biller(CHARGES).await;
    let first = visitor.find("Visit").chosen();
    let mut seen = vec![first.clone()];
    loop {
        visitor.press("Open the next visit's fee sheet").await;
        let chosen = visitor.find("Visit").chosen();
        if chosen == first {
            break;
        }
        assert!(!seen.contains(&chosen), "{chosen} came twice");
        seen.push(chosen);
    }
    assert!(seen.len() > 2, "{seen:?}");
    visitor.choose("Visit", &seen[1]);
    visitor.press("Show visit").await;
    assert_eq!(visitor.find("Visit").chosen(), seen[1]);
}

#[tokio::test]
async fn a_clinician_captures_charges_and_leaves_billing_to_others() {
    let office = office().await;
    let mut visitor = office.at("clinician", CHARGES).await;
    visitor.sees("Billing marks it ready. You can capture its charges here.");
    assert!(visitor.find(READY).is_disabled());
    // Whether the copay was taken is not theirs to see, and nobody says that it was not.
    visitor.does_not_see("Copay");
    visitor
        .press("Add DEMO-FLU-1, Influenza vaccine, one dose")
        .await;
    visitor.sees("DEMO-FLU-1 added");
}

#[tokio::test]
async fn a_visit_that_nobody_knows_has_no_fee_sheet() {
    let office = office().await;
    let unknown = "00000000-0000-4000-8000-000000000001";
    let visitor = office.biller(&format!("{CHARGES}?visit={unknown}")).await;
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn a_day_without_visits_leads_to_the_schedule() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", openrunic_api_clinical::path::ENCOUNTERS, &nothing());
    visitor.open(CHARGES).await;
    visitor.find(Role::Heading.named("No visits to charge"));
    let link = visitor.find(Role::Link.named("Go to the schedule"));
    assert_eq!(link.attribute("href"), Some("/schedule"));
    for name in ["Add charge", "Mark visit ready for billing", READY] {
        visitor.finds_no(name);
    }
}

#[tokio::test]
async fn a_fee_sheet_that_did_not_come_says_so() {
    let (api, mut visitor) = stand_in().await;
    api.says(
        "GET",
        openrunic_api_clinical::path::ENCOUNTERS,
        500,
        &json!({}),
    );
    visitor.open(CHARGES).await;
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    visitor.find(Role::Alert).says("today's fee sheets");
    visitor.finds_no(READY);
    assert!(names(&visitor, Role::Table).is_empty());
}
