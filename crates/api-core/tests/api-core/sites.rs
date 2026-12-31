//! The sites somebody works at, and what they see of the others.

use openrunic_api_core::{
    Actor, Caller, Id, Json, Method, Principal, Problem, Route, signed_in, testing::Demo,
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        clinical::Encounter,
        financial::ChargeItem,
        practice::{Facility, Role, RoleAssignment, UserFacility},
        records::AuditEvent,
        registration::Patient,
        scheduling::{Appointment, TelehealthVisit},
        stock::{StockItem, StockLot},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::{
    Somewhere, actions, all, newcomer, noted, one, over, patient, rows, trail_since, with,
};

async fn mainly(caller: &mut Caller) -> Result<Json<Option<Uuid>>, Problem> {
    Ok(Json(caller.main_site().await?))
}

/// The clinician, with a grant for these sites and no other.
fn at(demo: &Demo, facilities: Vec<Uuid>) -> Principal {
    Principal {
        facilities,
        ..demo.principal("clinician")
    }
}

/// The lots on the shelves of a site.
async fn shelf(demo: &Demo, site: Uuid) -> Vec<StockLot> {
    demo.rows(&Filter::default().is("facilityId", site))
        .await
        .unwrap()
}

/// The entry about something at a site without a grant.
fn assert_refused(entry: &AuditEvent, table: &str, id: Uuid, site: Uuid) {
    assert_eq!(entry.action, "authorisation.denied");
    assert_eq!(
        (entry.target_type.as_str(), entry.target_id.as_deref()),
        (table, Some(&*id.to_string()))
    );
    assert_eq!(
        (entry.facility_id, entry.outcome.as_str()),
        (Some(site), "failure")
    );
    assert_eq!(noted(entry, "reason"), "facility");
    assert_eq!(noted(entry, "roles"), &json!(["clinician"]));
}

const NO_GRANT: &str = "This principal has no grant for that facility.";

#[tokio::test]
async fn a_row_of_a_site_without_a_grant_is_out_of_reach() {
    let demo = Demo::new(over::<StockLot>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let (mine, theirs) = (
        shelf(&demo, there.here).await,
        shelf(&demo, there.elsewhere).await,
    );
    let person = demo.signed_in(at(&demo, vec![there.here]));
    let read = person.get(&one::<StockLot>(mine[0].id)).await;
    assert_eq!(read.json::<StockLot>().unwrap(), mine[0]);

    let path = one::<StockLot>(theirs[0].id);
    let before = demo.trail().await.unwrap().len();
    let change = json!({ "lotNumber": "MINE-NOW" });
    for refused in [person.get(&path).await, person.patch(&path, &change).await] {
        let problem = refused.problem().unwrap();
        assert_eq!((refused.status, &*problem.detail), (403, NO_GRANT));
        // No role helps here, so the pages have to know that it is about the site.
        assert_eq!(problem.reason.as_deref(), Some("facility"));
    }
    // Another program is told that there is no such row. That it asked is written down all the same.
    assert_eq!(person.get(&format!("/fhir{path}")).await.status, 404);
    let entries = trail_since(&demo, before).await;
    assert_eq!(entries.len(), 3);
    for entry in &entries {
        assert_refused(entry, "StockLot", theirs[0].id, there.elsewhere);
    }
    assert_eq!(shelf(&demo, there.elsewhere).await, theirs);
}

#[tokio::test]
async fn a_list_keeps_to_the_sites_somebody_works_at() {
    let demo = Demo::new(over::<StockLot>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let (mine, theirs) = (
        shelf(&demo, there.here).await,
        shelf(&demo, there.elsewhere).await,
    );
    assert!(mine.len() > 1 && !theirs.is_empty());
    let lots = all::<StockLot>();
    let (here, elsewhere) = (
        format!("{lots}?facilityId={}", there.here),
        format!("{lots}?facilityId={}", there.elsewhere),
    );
    let person = demo.signed_in(at(&demo, vec![there.here]));
    for path in [&lots, &here, &format!("/fhir{lots}")] {
        let page = rows::<StockLot>(&person.get(path).await);
        assert_eq!(
            (page.page.total, page.data),
            (mine.len() as u64, mine.clone()),
            "{path}"
        );
    }
    let first = rows::<StockLot>(&person.get(&format!("{lots}?pageSize=1")).await);
    assert_eq!((first.page.total, first.len()), (mine.len() as u64, 1));

    // Whoever names a site has to be told that the list would be empty for want of a grant.
    let before = demo.trail().await.unwrap().len();
    let refused = person.get(&elsewhere).await;
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (403, NO_GRANT)
    );
    let entries = trail_since(&demo, before).await;
    assert_eq!(entries.len(), 1);
    assert_refused(
        &entries[0],
        Facility::NAME,
        there.elsewhere,
        there.elsewhere,
    );
    let fhir = person.get(&format!("/fhir{elsewhere}")).await;
    assert_eq!(rows::<StockLot>(&fhir).page.total, 0);

    // No site at all is none, and not every one.
    let nowhere = demo.signed_in(at(&demo, Vec::new()));
    assert_eq!(rows::<StockLot>(&nowhere.get(&lots).await).page.total, 0);
    assert_eq!(nowhere.get(&one::<StockLot>(mine[0].id)).await.status, 403);

    // One permission is a grant for all of them.
    let admin = Principal {
        facilities: Vec::new(),
        ..demo.principal("admin")
    };
    let admin = demo.signed_in(admin);
    let everything = rows::<StockLot>(&admin.get(&lots).await);
    assert_eq!(everything.page.total, (mine.len() + theirs.len()) as u64);
    assert_eq!(rows::<StockLot>(&admin.get(&elsewhere).await).data, theirs);
    let change = json!({ "lotNumber": "COUNTED-1" });
    let changed = admin.patch(&one::<StockLot>(theirs[0].id), &change).await;
    assert_eq!(changed.json::<StockLot>().unwrap().lot_number, "COUNTED-1");
}

#[tokio::test]
async fn a_row_that_names_no_site_is_there_for_all_of_them() {
    let demo = Demo::new(over::<RoleAssignment>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let role = json!({ "key": "visitor", "name": "Visitor" });
    let role = practice.insert::<Role>(&role).await.unwrap().id;
    let mut assignments = Vec::new();
    for site in [None, Some(there.here), Some(there.elsewhere)] {
        let row = json!({ "userId": there.me, "roleId": role, "facilityId": site });
        assignments.push(practice.insert::<RoleAssignment>(&row).await.unwrap());
    }
    practice.commit().await.unwrap();
    let everybody = demo
        .rows::<RoleAssignment>(&Filter::default())
        .await
        .unwrap();

    for (sites, expected) in [
        (vec![], [200, 403, 403]),
        (vec![there.here], [200, 200, 403]),
        (vec![there.here, there.elsewhere], [200, 200, 200]),
    ] {
        let person = demo.signed_in(at(&demo, sites.clone()));
        for (assignment, expected) in assignments.iter().zip(expected) {
            let answer = person.get(&one::<RoleAssignment>(assignment.id)).await;
            assert_eq!(answer.status, expected, "{sites:?}, {assignment:?}");
        }
        let within_reach =
            |row: &&RoleAssignment| row.facility_id.is_none_or(|site| sites.contains(&site));
        let page = rows::<RoleAssignment>(&person.get(&all::<RoleAssignment>()).await);
        assert_eq!(
            page.page.total,
            everybody.iter().filter(within_reach).count() as u64
        );
    }
}

#[tokio::test]
async fn nothing_is_written_at_a_site_without_a_grant() {
    let demo = Demo::new(over::<StockLot>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let item = demo.rows::<StockItem>(&Filter::default()).await.unwrap()[0].id;
    let mine = shelf(&demo, there.here).await[0].clone();
    let everything = demo.rows::<StockLot>(&Filter::default()).await.unwrap();
    let person = demo.signed_in(at(&demo, vec![there.here]));
    let new = |site: Uuid| {
        json!({
            "itemId": item, "facilityId": site, "lotNumber": "NEW-1", "receivedOn": "2026-01-02",
        })
    };

    let before = demo.trail().await.unwrap().len();
    let added = person.post(&all::<StockLot>(), &new(there.elsewhere)).await;
    let away = json!({ "facilityId": there.elsewhere });
    let moved = person.patch(&one::<StockLot>(mine.id), &away).await;
    for refused in [added, moved] {
        assert_eq!(
            (refused.status, &*refused.problem().unwrap().detail),
            (403, NO_GRANT)
        );
    }
    assert_eq!(
        demo.rows::<StockLot>(&Filter::default()).await.unwrap(),
        everything
    );
    let entries = trail_since(&demo, before).await;
    assert_eq!(
        actions(&entries),
        ["authorisation.denied", "authorisation.denied", "phi.read"],
    );
    for entry in &entries[..2] {
        assert_refused(entry, Facility::NAME, there.elsewhere, there.elsewhere);
    }

    let added = person.post(&all::<StockLot>(), &new(there.here)).await;
    let added: StockLot = added.json().unwrap();
    assert_eq!(added.facility_id, there.here);
    let admin = Principal {
        facilities: Vec::new(),
        ..demo.principal("admin")
    };
    let moved = demo
        .signed_in(admin)
        .patch(&one::<StockLot>(added.id), &away)
        .await;
    assert_eq!(
        moved.json::<StockLot>().unwrap().facility_id,
        there.elsewhere
    );
}

#[tokio::test]
async fn a_video_visit_is_where_its_appointment_is() {
    let demo = Demo::new(over::<TelehealthVisit>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let patient = newcomer(&practice).await;
    let booked = async |site: Uuid| {
        let booking = with(there.booking(Some(patient)), json!({ "facilityId": site }));
        practice.insert::<Appointment>(&booking).await.unwrap()
    };
    let visit = |appointment: &Appointment| {
        json!({
            "appointmentId": appointment.id,
            "vendorId": "demo",
            "roomRef": "room-1",
            "joinUrl": "https://example.org/room-1",
            "scheduledStart": appointment.start,
            "expiresAt": appointment.end,
        })
    };
    let (here, elsewhere) = (booked(there.here).await, booked(there.elsewhere).await);
    let theirs = practice
        .insert::<TelehealthVisit>(&visit(&elsewhere))
        .await
        .unwrap();
    let next = [booked(there.here).await, booked(there.elsewhere).await];
    let mine = practice
        .insert::<TelehealthVisit>(&visit(&here))
        .await
        .unwrap();
    practice.commit().await.unwrap();

    let person = demo.signed_in(at(&demo, vec![there.here]));
    let page = rows::<TelehealthVisit>(&person.get(&all::<TelehealthVisit>()).await);
    assert_eq!((page.page.total, page.data), (1, vec![mine.clone()]));
    assert_eq!(
        person.get(&one::<TelehealthVisit>(mine.id)).await.status,
        200
    );

    let before = demo.trail().await.unwrap().len();
    let refused = person.get(&one::<TelehealthVisit>(theirs.id)).await;
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (403, NO_GRANT)
    );
    let refused = person
        .post(&all::<TelehealthVisit>(), &visit(&next[1]))
        .await;
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (403, NO_GRANT)
    );
    let entries = trail_since(&demo, before).await;
    assert_eq!(entries.len(), 2);
    assert_refused(&entries[0], "TelehealthVisit", theirs.id, there.elsewhere);
    assert!(
        entries
            .iter()
            .all(|entry| entry.patient_id == Some(patient))
    );
    assert_eq!(
        demo.rows::<TelehealthVisit>(&Filter::default())
            .await
            .unwrap()
            .len(),
        2
    );

    let before = demo.trail().await.unwrap().len();
    let added = person
        .post(&all::<TelehealthVisit>(), &visit(&next[0]))
        .await;
    assert_eq!(added.status, 200, "{added}");
    // Its entry says whose visit it is and where, which the row itself does not.
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["appointment.created"]);
    assert_eq!(
        (entries[0].patient_id, entries[0].facility_id),
        (Some(patient), Some(there.here)),
    );
}

#[tokio::test]
async fn whoever_is_registered_elsewhere_is_not_in_the_list_and_can_be_looked_up() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let registered = Filter::default().is("primaryFacilityId", there.here);
    let mine = demo.rows::<Patient>(&registered).await.unwrap().len();
    let practice = demo.open().await.unwrap();
    let mut added = Vec::new();
    for (mrn, site) in [
        ("NEW-1", Some(there.here)),
        ("NEW-2", Some(there.elsewhere)),
        ("NEW-3", None),
    ] {
        let row = with(patient(mrn), json!({ "primaryFacilityId": site }));
        let patient: Patient = practice.insert(&row).await.unwrap();
        practice
            .insert::<Encounter>(&there.visit(patient.id))
            .await
            .unwrap();
        added.push(patient.id);
    }
    practice.commit().await.unwrap();

    let person = demo.signed_in(at(&demo, vec![there.here]));
    // They come last, because they were registered last.
    let last = format!("{}?page={}&pageSize=1", all::<Patient>(), mine + 1);
    let last_but_none = format!("{}?page={}&pageSize=1", all::<Patient>(), mine + 2);
    let page = rows::<Patient>(&person.get(&last).await);
    assert_eq!(
        (page.page.total, page.data[0].id),
        (mine as u64 + 2, added[0])
    );
    let page = rows::<Patient>(&person.get(&last_but_none).await);
    assert_eq!(page.data[0].id, added[2]);

    for patient in &added {
        assert_eq!(person.get(&one::<Patient>(patient)).await.status, 200);
    }
    // Where somebody is registered is not where anything is done, so it can be set to any site.
    let change = json!({ "primaryFacilityId": there.elsewhere });
    let moved = person.patch(&one::<Patient>(added[0]), &change).await;
    assert_eq!(
        moved.json::<Patient>().unwrap().primary_facility_id,
        Some(there.elsewhere)
    );
    let nowhere: Value = json!({ "primaryFacilityId": Uuid::now_v7() });
    assert_eq!(
        person
            .patch(&one::<Patient>(added[0]), &nowhere)
            .await
            .status,
        422
    );
}

async fn charged(caller: &mut Caller, Id(patient): Id) -> Result<Json<i32>, Problem> {
    let theirs = Filter::default().is("patientId", patient);
    let charges: Vec<ChargeItem> = caller.across_sites(&theirs, &[]).await?;
    Ok(Json(
        charges.iter().map(|charge| charge.total_price_cents).sum(),
    ))
}

/// Somebody at one site can say what a patient owes for all of them, and sees no row of the others.
#[tokio::test]
async fn what_a_patient_owes_is_worked_out_across_the_sites() {
    let sum = Route::unlisted(Method::GET, "/charged/{id}", signed_in(charged));
    let mut routes = over::<ChargeItem>();
    routes.push(sum);
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let [seen, stranger] = [newcomer(&practice).await, newcomer(&practice).await];
    let elsewhere = json!({ "facilityId": there.elsewhere });
    for (visit, cents) in [
        (there.visit(seen), 1_000),
        (with(there.visit(seen), elsewhere.clone()), 200),
        (with(there.visit(stranger), elsewhere), 30),
    ] {
        let visit: Encounter = practice.insert(&visit).await.unwrap();
        let charge = json!({
            "facilityId": visit.facility_id, "encounterId": visit.id, "patientId": visit.patient_id,
            "code": "99213", "display": "Office visit", "unitPriceCents": cents,
            "totalPriceCents": cents, "renderingProviderId": there.colleague,
            "serviceDate": "2026-12-27",
        });
        practice.insert::<ChargeItem>(&charge).await.unwrap();
    }
    practice.commit().await.unwrap();

    let person = demo.signed_in(at(&demo, vec![there.here]));
    let before = demo.trail().await.unwrap().len();
    let sum = person.get(&format!("/charged/{seen}")).await;
    assert_eq!(sum.json::<i32>().unwrap(), 1_200);
    // They have looked into the chart, and no row of it was shown to them.
    assert_eq!(actions(&trail_since(&demo, before).await), ["chart.access"]);
    let list = format!("{}?patientId={seen}", all::<ChargeItem>());
    let page = rows::<ChargeItem>(&person.get(&list).await);
    assert_eq!(
        (page.page.total, page.data[0].total_price_cents),
        (1, 1_000)
    );

    // That it is about money is no reason of its own.
    let refused = person.get(&format!("/charged/{stranger}")).await;
    assert_eq!(refused.status, 404, "{refused}");
    let portal = demo.signed_in(Principal {
        own_chart: Some(seen),
        ..demo.principal("patient-portal")
    });
    for (patient, cents) in [(seen, 1_200), (stranger, 0)] {
        let sum = portal.get(&format!("/charged/{patient}")).await;
        assert_eq!(sum.json::<i32>().unwrap(), cents);
    }
}

/// It is asked for on every page, so an entry each time would bury the others.
#[tokio::test]
async fn where_somebody_mainly_works_is_told_without_an_entry() {
    let route = Route::unlisted(Method::GET, "/mainly", signed_in(mainly));
    let demo = Demo::new(vec![route]).await.unwrap();
    let before = demo.trail().await.unwrap().len();
    let clinician = demo.principal("clinician");
    let theirs = Filter::default().is("userId", clinician.subject.as_str());
    let sites = demo.rows::<UserFacility>(&theirs).await.unwrap();
    let main = sites
        .iter()
        .find(|site| site.is_primary)
        .unwrap()
        .facility_id;

    let without = |main| {
        clinician
            .facilities
            .iter()
            .copied()
            .filter(move |site| *site != main)
    };
    let program = Principal {
        actor: Actor::Service,
        ..clinician.clone()
    };
    for (who, told) in [
        (clinician.clone(), Some(main)),
        // Where nobody lets them in any more is not where they work.
        (at(&demo, without(main).collect()), None),
        (demo.principal("patient-portal"), None),
        (program, None),
    ] {
        let answer = demo.signed_in(who).get("/mainly").await;
        assert_eq!(answer.json::<Option<Uuid>>().unwrap(), told, "{answer}");
    }
    assert_eq!(demo.trail().await.unwrap().len(), before);
}
