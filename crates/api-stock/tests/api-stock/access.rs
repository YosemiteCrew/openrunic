//! Who gets at what, on every route.

use openrunic_api_core::{
    Actor, Caller, Json, Method, Page, Principal, Problem, Route, signed_in,
    testing::{Answered, Demo, Person},
};
use openrunic_api_stock::{items::StockItemAnswer, lots::StockLotAnswer, path};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{Encounter, Immunization, MedicationRequest},
        practice::User,
        registration::Patient,
        stock::{StockItem, StockLot, StockPosting},
    },
    testing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, NURSE, Stockroom, TODAY, done, seen, told, with};

/// Everything somebody can ask about a site, or do there, once each.
pub fn everything(
    site: Uuid,
    item: Uuid,
    lot: Uuid,
    patient: Uuid,
) -> Vec<(Method, String, Value)> {
    let act = json!({ "facilityId": site, "occurredOn": TODAY });
    let read = |address: &str| {
        let address = format!("{address}?facilityId={site}&asOf={TODAY}");
        (Method::GET, address, Value::Null)
    };
    let write = |address: &str, body| {
        let body = with(act.clone(), body);
        (Method::POST, address.to_owned(), body)
    };
    let leaving = json!({ "itemId": item, "patientId": patient, "divisible": true, "quantity": 1 });
    let carton = json!({ "itemId": item, "lotNumber": "MINE", "quantity": 1 });
    let release = json!({ "status": "AVAILABLE", "reason": "R", "lotIds": [lot] });
    vec![
        read(&path::stock_of(item)),
        read(path::LOTS),
        read(path::EXPIRING),
        read(path::REORDER),
        write(path::RECEIPTS, json!({ "lines": [carton] })),
        write(path::DISPENSES, leaving.clone()),
        write(path::ADMINISTRATIONS, leaving),
        write(
            path::WASTAGES,
            json!({ "lotId": lot, "quantity": 1, "reason": "R" }),
        ),
        write(
            path::COUNTS,
            json!({ "reason": "R", "lines": [{ "lotId": lot, "counted": 1 }] }),
        ),
        write(path::STATUS_CHANGES, release.clone()),
        write(
            path::STATUS_CHANGES,
            with(release, json!({ "status": "RECALLED" })),
        ),
    ]
}

pub async fn ask(
    person: &Person<'_>,
    (method, address, body): &(Method, String, Value),
) -> Answered {
    if *method == Method::GET {
        person.get(address).await
    } else {
        person.post(address, body).await
    }
}

/// Nobody can be kept from a site that nobody has. An administrator, who may go to every site, is told
/// that there is none, or that there is no such carton there.
#[tokio::test]
async fn nothing_happens_at_a_site_that_nobody_has() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 100.0, json!({})).await;
    let before = stock.written().await;
    let admin = stock.demo.signed_in_as("admin");
    let mut answers = Vec::new();
    for wish in everything(NOBODY, item, lot, stock.testina) {
        answers.push(told(&ask(&admin, &wish).await));
    }
    let no_site = json!([404, "No such facility.", {}]);
    let refers = "The request refers to something that is not there.";
    let no_record = json!([422, refers, { "facilityId": "there is no such record" }]);
    let no_lot = json!([404, "No such stock lot.", {}]);
    let mut expected = vec![no_site.clone(); 4];
    expected.extend(vec![no_record; 4]);
    expected.push(no_lot);
    expected.extend(vec![no_site; 2]);
    assert_eq!(answers, expected);
    assert_eq!(stock.written().await, before);
}

#[tokio::test]
async fn nothing_happens_at_a_site_that_is_not_theirs() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 100.0, json!({})).await;
    let before = stock.written().await;
    let elsewhere = stock.keeper_at(&[stock.annex]);
    let nowhere = stock.keeper_at(&[]);
    for wish in everything(stock.main, item, lot, stock.testina) {
        for person in [&elsewhere, &nowhere] {
            let answer = ask(person, &wish).await;
            assert_eq!(answer.status, 403, "{} {}: {answer}", wish.0, wish.1);
            let detail = "This principal has no grant for that facility.";
            assert_eq!(told(&answer), json!([403, detail, {}]));
        }
    }
    assert_eq!(stock.written().await, before);
    // And at their own site all of it goes through.
    let here = stock.keeper_at(&[stock.main]);
    for wish in everything(stock.main, item, lot, stock.testina) {
        let answer = ask(&here, &wish).await;
        assert!(answer.status < 300, "{} {}: {answer}", wish.0, wish.1);
    }
}

#[tokio::test]
async fn nothing_of_another_practice_is_there() {
    let stock = Stockroom::open().await;
    let other = testing::demo(&stock.demo.database).await.unwrap();
    let other = stock.demo.database.practice(other).await.unwrap();
    let amoxicillin = Filter::default().is("sku", "AMOX-500");
    let theirs: StockItem = other.find(&amoxicillin).await.unwrap().unwrap();
    let their_lot: StockLot = other
        .find(&Filter::default().is("itemId", theirs.id))
        .await
        .unwrap()
        .unwrap();
    let testina = Filter::default().is("mrn", "OR-100482");
    let their_patient: Patient = other.find(&testina).await.unwrap().unwrap();
    let hers = Filter::default().is("patientId", their_patient.id);
    let their_visit: Encounter = other.find(&hers).await.unwrap().unwrap();
    let their_prescription: MedicationRequest = other.find(&hers).await.unwrap().unwrap();
    let their_dose: Immunization = other.find(&hers).await.unwrap().unwrap();
    let nurse = Filter::default().is("email", NURSE);
    let their_colleague: User = other.find(&nurse).await.unwrap().unwrap();
    drop(other);

    let keeper = stock.keeper();
    let before = stock.written().await;
    assert_eq!(keeper.get(&path::item(theirs.id)).await.status, 404);
    let change = json!({ "name": "Mine" });
    assert_eq!(
        keeper.patch(&path::item(theirs.id), &change).await.status,
        404
    );
    let not_there = everything(stock.main, theirs.id, their_lot.id, stock.testina);
    for wish in not_there {
        let listed = [path::LOTS, path::EXPIRING, path::REORDER];
        if listed.iter().any(|list| wish.1.starts_with(list)) {
            continue;
        }
        let answer = ask(&keeper, &wish).await;
        // There is nothing of it on this shelf either, and that is all that somebody is told who wants
        // some of it.
        let expected = if [path::DISPENSES, path::ADMINISTRATIONS].contains(&wish.1.as_str()) {
            409
        } else {
            404
        };
        assert_eq!(answer.status, expected, "{} {}: {answer}", wish.0, wish.1);
    }
    let mine = stock.item(json!({})).await;
    let my_lot = stock.carton(mine, "LOT-A", 100.0, json!({})).await;
    let (patient, visit) = ("No such patient.", "No such encounter.");
    for (address, field, id, detail) in [
        (path::DISPENSES, "patientId", their_patient.id, patient),
        (path::DISPENSES, "encounterId", their_visit.id, visit),
        (
            path::DISPENSES,
            "prescriptionId",
            their_prescription.id,
            "No such prescription.",
        ),
        (
            path::ADMINISTRATIONS,
            "patientId",
            their_patient.id,
            patient,
        ),
        (path::ADMINISTRATIONS, "encounterId", their_visit.id, visit),
        (
            path::ADMINISTRATIONS,
            "immunizationId",
            their_dose.id,
            "No such immunisation.",
        ),
        (path::WASTAGES, "patientId", their_patient.id, patient),
        (
            path::WASTAGES,
            "witnessedById",
            their_colleague.id,
            "No such witness.",
        ),
    ] {
        let body = if address == path::WASTAGES {
            json!({
                "facilityId": stock.main, "occurredOn": TODAY, "lotId": my_lot, "quantity": 1,
                "reason": "R", field: id,
            })
        } else {
            stock.for_testina(mine, json!({ field: id }))
        };
        let answer = told(&keeper.post(address, &body).await);
        assert_eq!(answer, json!([404, detail, {}]), "{address} {field}");
    }
    let after = stock.written().await;
    assert_eq!(after[3], before[3] + 1, "only the delivery is written down");

    let lots = format!("{}?facilityId={}", path::LOTS, stock.main);
    let lots: Page<StockLotAnswer> = seen(&keeper, &lots).await;
    assert!(lots.data.iter().all(|lot| lot.id != their_lot.id));
    assert_eq!(lots.page.total, 6);
}

/// Something is handed out against a chart, and the chart says who may look into it.
#[tokio::test]
async fn a_visit_or_a_prescription_is_only_named_by_somebody_with_a_reason_to_know_it() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 100.0, json!({})).await;
    let new = json!({
        "mrn": "T-1", "givenName": "Exampla", "familyName": "Newcomer", "birthDate": "1990-02-03",
    });
    let patient: Patient = stock.add(new).await;
    let clinician = stock.clinician();
    let prescription: MedicationRequest = stock.charted(stock.testina).await;
    let prescription = json!({
        "patientId": patient.id, "prescriberId": prescription.prescriber_id, "sig": {}, "refills": 0,
        "display": "Ibuprofen", "sigText": "One daily", "quantity": 20, "quantityUnit": "tablet",
        "writtenAt": "2026-08-16T08:00:00.000Z", "status": "SIGNED",
    });
    let prescription: MedicationRequest = stock.add(prescription).await;
    let dose = json!({
        "patientId": patient.id, "display": "Influenza", "cvxCode": "150",
        "administeredAt": "2026-08-16T08:00:00.000Z",
    });
    let dose: Immunization = stock.add(dose).await;
    let nurse: Uuid = stock.demo.id_of::<User>("email", NURSE).await.unwrap();
    // So long ago that it gives nobody at the site a reason any more.
    let visit = |patient: Uuid, site: Uuid| {
        json!({
            "patientId": patient, "facilityId": site, "providerId": nurse, "class": "AMBULATORY",
            "status": "COMPLETED", "startedAt": "2024-08-16T08:00:00.000Z",
        })
    };
    let first: Encounter = stock.add(visit(patient.id, stock.main)).await;
    let elsewhere: Encounter = stock.add(visit(stock.testina, stock.annex)).await;

    let theirs = |field: &str, id: Uuid| {
        stock.for_testina(item, json!({ "patientId": patient.id, field: id }))
    };
    let no_visit = json!([404, "No such encounter.", {}]);
    let answer = clinician
        .post(path::DISPENSES, &theirs("encounterId", first.id))
        .await;
    assert_eq!(told(&answer), no_visit);
    // One at a site where they do not work is refused as the site itself would be.
    let here = stock.demo.signed_in(Principal {
        facilities: vec![stock.main],
        ..stock.demo.principal("clinician")
    });
    let wish = stock.for_testina(item, json!({ "encounterId": elsewhere.id }));
    let no_grant = json!([403, "This principal has no grant for that facility.", {}]);
    assert_eq!(told(&here.post(path::DISPENSES, &wish).await), no_grant);
    let answer = clinician
        .post(path::DISPENSES, &theirs("prescriptionId", prescription.id))
        .await;
    assert_eq!(told(&answer), json!([404, "No such prescription.", {}]));
    let answer = clinician
        .post(path::ADMINISTRATIONS, &theirs("immunizationId", dose.id))
        .await;
    assert_eq!(answer.status, 404, "{answer}");
    let refusals = stock.entries("chart.denied").await.len();
    assert_eq!(
        refusals, 0,
        "a chart that is not theirs is not there, which is no refusal"
    );

    // Writing down that somebody was given something takes no reason. They may stand there for the first
    // time.
    let given = stock.for_testina(item, json!({ "patientId": patient.id }));
    done::<Value>(&clinician, path::DISPENSES, &given).await;
}

#[tokio::test]
async fn a_token_that_is_confined_to_a_chart_has_no_stockroom() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock
        .carton(item, "LOT-A", 1.0, json!({ "expiresOn": "2026-08-20" }))
        .await;
    let before = stock.written().await;
    let reads = everything(stock.main, item, lot, stock.testina);
    let (reads, writes): (Vec<_>, Vec<_>) = reads.into_iter().partition(|it| it.0 == Method::GET);
    let new = json!({ "sku": "S", "name": "N", "unit": "mL" });
    // The role would let them do everything. It is the chart that keeps them out, and it does so as well
    // when it is an app of the practice that was started for one patient.
    for actor in [Actor::Patient, Actor::User] {
        let confined = stock.demo.signed_in(Principal {
            actor,
            own_chart: Some(stock.testina),
            ..stock.demo.principal("admin")
        });
        for wish in &writes {
            let answer = ask(&confined, wish).await;
            assert_eq!(answer.status, 403, "{}: {answer}", wish.1);
        }
        for wish in &reads {
            let answer = ask(&confined, wish).await;
            if answer.status == 200 {
                assert_eq!(
                    answer.json::<Value>().unwrap()["data"],
                    json!([]),
                    "{}",
                    wish.1
                );
            } else {
                assert_eq!(answer.status, 404, "{}: {answer}", wish.1);
            }
        }
        let items: Page<StockItemAnswer> = seen(&confined, path::ITEMS).await;
        assert_eq!((items.data.len(), items.page.total), (0, 0));
        assert_eq!(confined.get(&path::item(item)).await.status, 404);
        let change = json!({ "name": "Mine" });
        let changed = confined.patch(&path::item(item), &change).await;
        for answer in [changed, confined.post(path::ITEMS, &new).await] {
            assert!([403, 404].contains(&answer.status), "{answer}");
        }
    }
    assert_eq!(stock.written().await, before);
}

#[tokio::test]
async fn whoever_did_it_is_whoever_is_signed_in() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let keeper = stock.keeper();
    let delivery = stock.delivery(json!([{ "itemId": item, "lotNumber": "A", "quantity": 1 }]));
    let posting: Value = done(&keeper, path::RECEIPTS, &delivery).await;
    assert_eq!(posting["postedById"], json!(keeper.user));
    assert_eq!(posting["movements"][0]["actorId"], json!(keeper.user));

    let somebody_else = with(delivery, json!({ "postedById": NOBODY }));
    let answer = keeper.post(path::RECEIPTS, &somebody_else).await;
    assert_eq!(answer.status, 422, "{answer}");
    assert!(told(&answer)[2].to_string().contains("postedById"));
}

/// Whoever answers the telephone is asked whether there is any left.
#[tokio::test]
async fn the_front_desk_sees_the_shelf_and_books_nothing_in() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 1.0, json!({})).await;
    let front_desk = stock.demo.signed_in_as("front-desk");
    for wish in everything(stock.main, item, lot, stock.testina) {
        let expected = if wish.0 == Method::GET { 200 } else { 403 };
        let answer = ask(&front_desk, &wish).await;
        assert_eq!(answer.status, expected, "{} {}: {answer}", wish.0, wish.1);
    }
}

/// Whose every posting is that whoever is asking gets to see.
async fn whose(caller: &mut Caller) -> Result<Json<Vec<Option<Uuid>>>, Problem> {
    let postings = caller.all::<StockPosting>(&Filter::default(), &[]).await?;
    Ok(Json(
        postings.iter().map(|posting| posting.patient_id).collect(),
    ))
}

/// No route here lists what happened, but others read it. What came in, what was counted and what was
/// thrown away is in nobody's chart, and an app that was started for one patient is not told of it.
#[tokio::test]
async fn a_chart_has_only_what_left_the_shelf_for_it() {
    let route = Route::unlisted(Method::GET, "/a", signed_in(whose));
    let demo = Demo::new(vec![route]).await.unwrap();
    let testina: Uuid = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let everything: Vec<Option<Uuid>> = seen(&demo.signed_in_as("clinician"), "/a").await;
    let hers = everything.iter().filter(|whose| **whose == Some(testina));
    let hers: Vec<_> = hers.copied().collect();
    assert!(everything.contains(&None) && !hers.is_empty());
    assert!(
        everything
            .iter()
            .any(|whose| whose.is_some_and(|whose| whose != testina))
    );
    for actor in [Actor::Patient, Actor::User] {
        let confined = demo.signed_in(Principal {
            actor,
            own_chart: Some(testina),
            ..demo.principal("admin")
        });
        assert_eq!(seen::<Vec<Option<Uuid>>>(&confined, "/a").await, hers);
    }
}
