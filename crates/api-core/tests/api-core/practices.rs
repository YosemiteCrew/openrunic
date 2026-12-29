//! Two practices in one database, of which neither ever learns anything of the other.

use openrunic_api_core::{Principal, testing::Demo};
use openrunic_database::{
    Filter, Practice,
    tables::{
        Table,
        care::CareTeam,
        practice::{Facility, User},
        records::AuditEvent,
        registration::Patient,
        scheduling::Appointment,
    },
    testing,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::{Somewhere, all, newcomer, one, over, patient, rows, trail_since, with};

/// Another practice, with somebody who works there and a patient who is booked with them.
struct Other {
    practice: Uuid,
    there: Somewhere,
    patient: Uuid,
    team: Uuid,
    booking: Uuid,
}

async fn another(demo: &Demo) -> Other {
    let id = testing::practice(&demo.database).await.unwrap();
    let practice = demo.database.practice(id).await.unwrap();
    let site = json!({ "name": "The other clinic", "code": "SPR" });
    let site = practice.insert::<Facility>(&site).await.unwrap().id;
    let person = json!({
        "givenName": "Somebody", "familyName": "Else", "email": "somebody.else@example.org",
    });
    let person = practice.insert::<User>(&person).await.unwrap().id;
    let there = Somewhere {
        here: site,
        elsewhere: site,
        me: person,
        colleague: person,
    };
    let patient = newcomer(&practice).await;
    let team = json!({ "patientId": patient, "name": "Theirs" });
    let team = practice.insert::<CareTeam>(&team).await.unwrap().id;
    let booking = there.booking(Some(patient));
    let booking = practice.insert::<Appointment>(&booking).await.unwrap().id;
    practice.commit().await.unwrap();
    Other {
        practice: id,
        there,
        patient,
        team,
        booking,
    }
}

/// Everything in a table of one practice.
async fn everything<T: Table + Serialize>(practice: &Practice) -> Vec<Value> {
    let rows: Vec<T> = practice
        .list(&Filter::default(), &[], 0..u32::MAX)
        .await
        .unwrap();
    rows.iter()
        .map(|row| serde_json::to_value(row).unwrap())
        .collect()
}

/// Whoever sets up a sign-in server copies the number of the practice by hand.
#[tokio::test]
async fn a_sign_in_for_a_practice_that_is_not_there_is_told_so() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let nowhere = demo.signed_in(Principal {
        practice: Uuid::now_v7(),
        ..demo.principal("admin")
    });
    let found = nowhere.get(&all::<Patient>()).await;
    assert_eq!((found.status, rows::<Patient>(&found).data.len()), (200, 0));
    // Whoever opens or registers somebody leaves an entry in the trail of the practice, and there is none.
    for answer in [
        nowhere.get(&one::<Patient>(Uuid::now_v7())).await,
        nowhere.post(&all::<Patient>(), &patient("OR-7")).await,
    ] {
        assert_eq!(answer.status, 403, "{answer}");
        let problem = answer.problem().unwrap();
        assert_eq!(problem.reason.as_deref(), Some("practice"));
        assert_eq!(
            problem.detail,
            "This sign-in is for a practice that openrunic does not have."
        );
    }
}

#[tokio::test]
async fn nothing_of_another_practice_is_ever_seen_or_touched() {
    let mut routes = over::<Patient>();
    routes.extend(over::<CareTeam>());
    routes.extend(over::<Appointment>());
    routes.extend(over::<Facility>());
    let demo = Demo::new(routes).await.unwrap();
    let other = another(&demo).await;
    let theirs = async || {
        let practice = demo.database.practice(other.practice).await.unwrap();
        [
            everything::<Patient>(&practice).await,
            everything::<CareTeam>(&practice).await,
            everything::<Appointment>(&practice).await,
            everything::<Facility>(&practice).await,
            everything::<AuditEvent>(&practice).await,
        ]
    };
    let before = theirs().await;
    assert_eq!(before.each_ref().map(Vec::len), [1, 1, 1, 1, 0]);

    // Seeing every site of one's own practice is no way into another.
    for role in ["clinician", "admin"] {
        let person = demo.signed_in_as(role);
        for path in [
            one::<Patient>(other.patient),
            one::<CareTeam>(other.team),
            one::<Appointment>(other.booking),
            one::<Facility>(other.there.here),
        ] {
            let taken_over = person
                .patch(&path, &json!({ "tenantId": demo.practice }))
                .await;
            let fhir = person.get(&format!("/fhir{path}")).await;
            let statuses = [
                person.get(&path).await.status,
                fhir.status,
                taken_over.status,
            ];
            assert_eq!(statuses, [404; 3], "{role}, {path}");
        }
        for (path, there_are) in [
            (all::<Facility>(), 2),
            (all::<CareTeam>(), 0),
            (format!("/fhir{}", all::<Facility>()), 2),
        ] {
            let answer = person.get(&path).await;
            assert_eq!(answer.status, 200, "{role}, {path}: {answer}");
            let total = answer.json::<Value>().unwrap()["page"]["total"].clone();
            assert_eq!(total, there_are, "{role}, {path}");
        }
        let their_diary = format!("{}?patientId={}", all::<Appointment>(), other.patient);
        assert_eq!(person.get(&their_diary).await.status, 404, "{role}");
    }
    let their_site = format!("{}?facilityId={}", all::<Appointment>(), other.there.here);
    assert_eq!(
        demo.signed_in_as("clinician").get(&their_site).await.status,
        403
    );
    let nothing = demo.signed_in_as("admin").get(&their_site).await;
    assert_eq!(rows::<Appointment>(&nothing).page.total, 0);
    assert_eq!(theirs().await, before);
}

#[tokio::test]
async fn what_is_written_stays_in_ones_own_practice_whatever_it_says() {
    let mut routes = over::<Patient>();
    routes.extend(over::<CareTeam>());
    routes.extend(over::<Appointment>());
    let demo = Demo::new(routes).await.unwrap();
    let other = another(&demo).await;
    let there = Somewhere::of(&demo).await;
    let admin = demo.signed_in_as("admin");
    let before = demo.trail().await.unwrap().len();

    let theirs = json!({ "tenantId": other.practice });
    let new = admin
        .post(&all::<Patient>(), &with(patient("NEW-1"), theirs.clone()))
        .await;
    let new: Patient = new.json().unwrap();
    assert_eq!(new.tenant_id, demo.practice);
    demo.insert::<Appointment>(&there.booking(Some(new.id)))
        .await
        .unwrap();
    let moved = admin
        .patch(
            &one::<Patient>(new.id),
            &with(theirs, json!({ "suffix": "Jr" })),
        )
        .await;
    let moved: Patient = moved.json().unwrap();
    assert_eq!(
        (moved.tenant_id, moved.suffix.as_deref()),
        (demo.practice, Some("Jr"))
    );
    let entries = trail_since(&demo, before).await;
    assert!(entries.iter().all(|entry| entry.tenant_id == demo.practice));

    // Their patient is not there, and neither are their site and the people who work at it.
    let team = admin
        .post(&all::<CareTeam>(), &json!({ "patientId": other.patient }))
        .await;
    assert_eq!(
        (team.status, team.problem().unwrap().detail.as_str()),
        (404, "No such patient.")
    );
    let differs = json!({ "facilityId": other.there.here, "providerId": other.there.me });
    let booking = admin
        .post(&all::<Appointment>(), &with(there.booking(None), differs))
        .await;
    let problem = booking.problem().unwrap();
    assert_eq!(
        (problem.status, problem.errors.len()),
        (422, 2),
        "{booking}"
    );
    assert_eq!(demo.rows::<CareTeam>(&Filter::default()).await.unwrap(), []);
    let theirs = Filter::default().is("providerId", other.there.me);
    assert_eq!(demo.rows::<Appointment>(&theirs).await.unwrap(), []);

    let practice = demo.database.practice(other.practice).await.unwrap();
    assert_eq!(
        practice.count::<Patient>(&Filter::default()).await.unwrap(),
        1
    );
    assert_eq!(
        practice
            .count::<AuditEvent>(&Filter::default())
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn two_practices_can_use_the_same_record_number_and_one_cannot_use_it_twice() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let other = another(&demo).await;
    let here = demo.signed_in_as("clinician");
    let theirs = demo.signed_in(Principal {
        subject: other.there.me.to_string(),
        practice: other.practice,
        facilities: vec![other.there.here],
        ..demo.principal("clinician")
    });

    let taken = here.post(&all::<Patient>(), &patient("OR-100482")).await;
    assert_eq!(taken.status, 409);
    let detail = "A patient with MRN OR-100482 already exists.";
    assert_eq!(taken.problem().unwrap().detail, detail);
    let free = theirs.post(&all::<Patient>(), &patient("OR-100482")).await;
    assert_eq!(free.json::<Patient>().unwrap().tenant_id, other.practice);
    assert_eq!(
        theirs
            .post(&all::<Patient>(), &patient("OR-100482"))
            .await
            .status,
        409
    );

    // Two at the same moment both find that nobody has it. One of them is the first all the same.
    let (path, new) = (all::<Patient>(), patient("NEW-1"));
    let answers = tokio::join!(here.post(&path, &new), here.post(&path, &new));
    let mut statuses = [answers.0.status, answers.1.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let new = Filter::default().is("mrn", "NEW-1");
    assert_eq!(demo.rows::<Patient>(&new).await.unwrap().len(), 1);
}
