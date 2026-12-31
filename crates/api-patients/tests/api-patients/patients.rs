//! The index of the patients, and one of them.

use jiff::SignedDuration;
use openrunic_api_core::{Direction, Flag, Ids, Page, Pages, Paging, testing::Demo, with_query};
use openrunic_api_patients::{
    path,
    patients::{PatientAnswer, PatientChange, PatientDetails, PatientQuery, PatientSort},
    routes,
};
use openrunic_database::{
    Filter,
    tables::{clinical::Encounter, practice::User, registration::Patient, scheduling::Appointment},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{actions, clinician_at, complaints, moment, newcomer, sites, trail_since};

/// Somebody with everything that can be said about a patient.
fn testina(site: Uuid) -> Value {
    json!({
        "mrn": "T-1",
        "givenName": "Testina",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "primaryFacilityId": site,
        "middleName": "Demonstra",
        "prefix": "Dr.",
        "suffix": "Jr.",
        "preferredName": "Tess",
        "deceasedAt": "2026-01-02T03:04:05.678Z",
        "sexAtBirth": "FEMALE",
        "genderIdentityCode": "446141000124107",
        "pronouns": "she/her",
        "raceCodes": ["2106-3", "2028-9"],
        "ethnicityCodes": ["2186-5"],
        "languageCode": "es",
        "maritalStatusCode": "M",
        "email": "testina@example.org",
        "phoneMobile": "+1 555 0100",
        "phoneHome": "+1 555 0101",
        "addressLine1": "1 Example Street",
        "addressLine2": "Flat 2",
        "city": "Testville",
        "state": "IL",
        "postalCode": "62701",
        "country": "US",
        "sensitivityClass": "RESTRICTED",
        "portalEnabled": true,
        "active": false,
    })
}

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    let demo = Demo::new(routes()).await.unwrap();
    demo.check_gates().await.unwrap();
}

/// The test before this one takes what a route needs from the route.
#[test]
fn a_route_needs_what_it_is_about() {
    let routes = routes();
    let needs = routes.iter().map(|route| {
        let permissions = json!(route.permissions());
        format!("{} {} {permissions}", route.method(), route.path())
    });
    let expected = [
        r#"GET /bff/v0/patients ["patient.read"]"#,
        r#"POST /bff/v0/patients ["patient.write"]"#,
        r#"GET /bff/v0/patients/{id} ["patient.read"]"#,
        r#"PATCH /bff/v0/patients/{id} ["patient.write"]"#,
        r#"POST /bff/v0/patients/{id}/break-glass ["patient.breakGlass"]"#,
        r#"GET /bff/v0/appointments ["appointment.read"]"#,
        r#"POST /bff/v0/appointments ["appointment.write"]"#,
        r#"GET /bff/v0/appointments/{id} ["appointment.read"]"#,
        r#"PATCH /bff/v0/appointments/{id} ["appointment.write"]"#,
    ];
    assert_eq!(needs.collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn somebody_is_registered_with_all_that_is_known_about_them() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let desk = demo.signed_in_as("front-desk");
    let before = demo.trail().await.unwrap().len();
    let answer = desk.post(path::PATIENTS, &testina(site)).await;
    assert_eq!(answer.status, 201, "{answer}");
    let registered: PatientAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::patient(registered.id));
    let expected = json!({
        "id": registered.id,
        "mrn": "T-1",
        "primaryFacilityId": site,
        "name": {
            "given": "Testina",
            "middle": "Demonstra",
            "family": "Newcomer",
            "prefix": "Dr.",
            "suffix": "Jr.",
            "preferred": "Tess",
        },
        // A day, and nothing that a time zone could make another one of.
        "birthDate": "1990-02-03",
        "deceasedAt": "2026-01-02T03:04:05.678Z",
        "sexAtBirth": "FEMALE",
        "genderIdentityCode": "446141000124107",
        "pronouns": "she/her",
        "raceCodes": ["2106-3", "2028-9"],
        "ethnicityCodes": ["2186-5"],
        "languageCode": "es",
        "maritalStatusCode": "M",
        "telecom": {
            "email": "testina@example.org",
            "phoneMobile": "+1 555 0100",
            "phoneHome": "+1 555 0101",
        },
        "address": {
            "line1": "1 Example Street",
            "line2": "Flat 2",
            "city": "Testville",
            "state": "IL",
            "postalCode": "62701",
            "country": "US",
        },
        "sensitivityClass": "RESTRICTED",
        "portalEnabled": true,
        "active": false,
        "createdAt": registered.created_at,
        "updatedAt": registered.updated_at,
    });
    assert_eq!(answer.json::<Value>().unwrap(), expected);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["patient.created"]);
    assert_eq!(entries[0].patient_id, Some(registered.id));
    assert_eq!(entries[0].metadata.as_ref().unwrap()["mrn"], "T-1");

    // There is one with that number now.
    let again = desk.post(path::PATIENTS, &testina(site)).await;
    assert_eq!(again.status, 409);
    assert_eq!(
        again.problem().unwrap().detail,
        "A patient with MRN T-1 already exists."
    );
}

#[tokio::test]
async fn the_least_there_is_to_say_is_a_name_a_number_and_a_birthday() {
    let demo = Demo::new(routes()).await.unwrap();
    let desk = demo.signed_in_as("front-desk");
    let least = json!({
        "mrn": "T-2", "givenName": "Testina", "familyName": "Newcomer", "birthDate": "1990-02-03",
    });
    let answer = desk.post(path::PATIENTS, &least).await;
    assert_eq!(answer.status, 201, "{answer}");
    let registered: PatientAnswer = answer.json().unwrap();
    // What nobody has said is null, and what the practice assumes is there.
    let sent: Value = answer.json().unwrap();
    assert_eq!(sent.get("primaryFacilityId"), Some(&Value::Null));
    assert_eq!(
        (&sent["languageCode"], &sent["address"]["country"]),
        (&json!("en"), &json!("US"))
    );
    assert!(registered.active && !registered.portal_enabled);

    let known = demo
        .rows::<Patient>(&Filter::default())
        .await
        .unwrap()
        .len();
    for (differs, complaint) in [
        (json!({ "birthDate": "02/03/1990" }), "birthDate: "),
        (json!({ "birthDate": "1990-02-30" }), "birthDate: "),
        (json!({ "mrn": "" }), "mrn: "),
        (json!({ "email": "testina" }), "email: "),
        (json!({ "country": "USA" }), "country: "),
        (json!({ "raceCodes": [""] }), "raceCodes.0: "),
        (
            json!({ "shoeSize": 38 }),
            ": Unrecognized key: \"shoeSize\"",
        ),
        // Who added it and to which practice is never for the one who sends it to say.
        (
            json!({ "tenantId": Uuid::now_v7() }),
            ": Unrecognized key: \"tenantId\"",
        ),
    ] {
        let mut body = least.clone();
        body.as_object_mut()
            .unwrap()
            .extend(differs.as_object().unwrap().clone());
        let refused = desk.post(path::PATIENTS, &body).await;
        assert_eq!(refused.status, 422, "{differs}: {refused}");
        let complaints = complaints(&refused);
        assert!(
            complaints.len() == 1 && complaints[0].starts_with(complaint),
            "{complaints:?}"
        );
    }
    assert_eq!(
        demo.rows::<Patient>(&Filter::default())
            .await
            .unwrap()
            .len(),
        known
    );
}

/// Whom a search finds, by record number.
async fn found(demo: &Demo, query: &PatientQuery) -> Vec<String> {
    let path = with_query(path::PATIENTS, query).unwrap();
    let answer = demo.signed_in_as("front-desk").get(&path).await;
    let page: Page<PatientAnswer> = answer.json().unwrap();
    page.data.into_iter().map(|patient| patient.mrn).collect()
}

#[tokio::test]
async fn the_index_finds_people_by_what_is_known_about_them() {
    let demo = Demo::new(routes()).await.unwrap();
    // By name, by birthday and by when they were registered they come in three different orders.
    for (mrn, given, family, preferred, born, active) in [
        ("X-1", "Anna", "Lee", None, "1990-02-03", true),
        ("X-2", "Bela", "Leeds", Some("Bee"), "1985-06-07", true),
        ("X-3", "Ada", "Lee", None, "1988-04-05", false),
        ("X-4", "Cleo", "O_Brien", None, "2001-01-01", true),
    ] {
        let row = json!({
            "mrn": mrn,
            "givenName": given,
            "familyName": family,
            "preferredName": preferred,
            "birthDate": born,
            "active": active,
        });
        demo.insert::<Patient>(&row).await.unwrap();
    }
    let all = PatientQuery::default;
    let text = |text: &str| Some(text.to_owned());
    let id = async |mrn| demo.id_of::<Patient>("mrn", mrn).await.unwrap();
    let day = |day: &str| Some(day.parse().unwrap());
    let ids = Ids(vec![id("X-4").await, Uuid::now_v7(), id("X-1").await]);
    for (query, expected) in [
        // How a name begins, however it is written.
        (
            PatientQuery {
                family: text("lee"),
                ..all()
            },
            vec!["X-3", "X-1", "X-2"],
        ),
        (
            PatientQuery {
                family: text("LEED"),
                ..all()
            },
            vec!["X-2"],
        ),
        (
            PatientQuery {
                family: text("eeds"),
                ..all()
            },
            vec![],
        ),
        (
            PatientQuery {
                family: text("Lee"),
                given: text("an"),
                ..all()
            },
            vec!["X-1"],
        ),
        // A character that means something to the database means itself here.
        (
            PatientQuery {
                family: text("O_"),
                ..all()
            },
            vec!["X-4"],
        ),
        (
            PatientQuery {
                family: text("Le_"),
                ..all()
            },
            vec![],
        ),
        (
            PatientQuery {
                mrn: text("X-1"),
                ..all()
            },
            vec!["X-1"],
        ),
        (
            PatientQuery {
                mrn: text("x-1"),
                ..all()
            },
            vec![],
        ),
        // Anywhere in the name, the name they go by, or the number.
        (
            PatientQuery {
                q: text("BEE"),
                ..all()
            },
            vec!["X-2"],
        ),
        (
            PatientQuery {
                q: text("eeds"),
                ..all()
            },
            vec!["X-2"],
        ),
        (
            PatientQuery {
                q: text("nna"),
                ..all()
            },
            vec!["X-1"],
        ),
        (
            PatientQuery {
                q: text("-4"),
                ..all()
            },
            vec!["X-4"],
        ),
        // A name as a list writes it, as somebody says it, and with the number behind it. Every word has to be there.
        (
            PatientQuery {
                q: text("Lee, Anna"),
                ..all()
            },
            vec!["X-1"],
        ),
        (
            PatientQuery {
                q: text(" anna  lee "),
                ..all()
            },
            vec!["X-1"],
        ),
        (
            PatientQuery {
                q: text("Bee Leeds X-2"),
                ..all()
            },
            vec!["X-2"],
        ),
        (
            PatientQuery {
                q: text("Anna Leeds"),
                ..all()
            },
            vec![],
        ),
        (
            PatientQuery {
                birth_date: day("1990-02-03"),
                ..all()
            },
            vec!["X-1"],
        ),
        (
            PatientQuery {
                active: Some(Flag::False),
                ..all()
            },
            vec!["X-3"],
        ),
        (
            PatientQuery {
                ids: Some(ids),
                ..all()
            },
            vec!["X-1", "X-4"],
        ),
        (
            PatientQuery {
                family: text("Lee"),
                sort: PatientSort::BirthDate,
                order: Direction::Desc,
                ..all()
            },
            vec!["X-1", "X-3", "X-2"],
        ),
        (
            PatientQuery {
                q: text("x-"),
                sort: PatientSort::CreatedAt,
                order: Direction::Desc,
                ..all()
            },
            vec!["X-4", "X-3", "X-2", "X-1"],
        ),
    ] {
        assert_eq!(found(&demo, &query).await, expected, "{query:?}");
    }
}

#[tokio::test]
async fn the_index_comes_in_pages() {
    let demo = Demo::new(routes()).await.unwrap();
    let desk = demo.signed_in_as("front-desk");
    let query = PatientQuery {
        paging: Paging {
            page: 2,
            page_size: 15,
            ..Paging::default()
        },
        ..PatientQuery::default()
    };
    let second = desk.get(&with_query(path::PATIENTS, &query).unwrap()).await;
    let second: Page<PatientAnswer> = second.json().unwrap();
    assert_eq!(
        second.page,
        Pages {
            page: 2,
            page_size: 15,
            total: 20,
            total_pages: 2
        }
    );
    assert_eq!(second.len(), 5);
    let nobody = desk.get(&format!("{}?family=Nobody", path::PATIENTS)).await;
    let nobody: Page<PatientAnswer> = nobody.json().unwrap();
    assert_eq!(
        nobody.page,
        Pages {
            page: 1,
            page_size: 25,
            total: 0,
            total_pages: 1
        }
    );

    // The comma between two ids can be written in two ways.
    let first = &second.data[..2];
    for comma in [",", "%2C", "%2c"] {
        let ids = format!("ids={}{comma}{}", first[0].id, first[1].id);
        let both = desk.get(&format!("{}?{ids}", path::PATIENTS)).await;
        assert_eq!(
            both.json::<Page<PatientAnswer>>().unwrap().page.total,
            2,
            "{comma}"
        );
    }
}

#[tokio::test]
async fn a_search_that_cannot_be_meant_is_refused() {
    let demo = Demo::new(routes()).await.unwrap();
    let desk = demo.signed_in_as("front-desk");
    let too_many = vec![Uuid::nil().to_string(); 101].join(",");
    for (query, complaint) in [
        // A misspelt name would show everybody otherwise.
        ("famliy=Lee", ": Unrecognized key: \"famliy\""),
        ("ids=", "ids: "),
        (&format!("ids={},", Uuid::nil()), "ids: "),
        ("ids=one", "ids: "),
        (&format!("ids={too_many}"), "ids: "),
        ("page=0", "page: "),
        ("page=first", "page: "),
        ("pageSize=1000", "pageSize: "),
        ("birthDate=02-03-1994", "birthDate: "),
        ("sort=luck", "sort: "),
        ("active=maybe", "active: "),
    ] {
        let refused = desk.get(&format!("{}?{query}", path::PATIENTS)).await;
        assert_eq!(refused.status, 400, "{query}: {refused}");
        let complaints = complaints(&refused);
        assert!(
            complaints.len() == 1 && complaints[0].starts_with(complaint),
            "{complaints:?}"
        );
    }
    // Two answers to one question would leave out half of what was asked, whichever counted.
    for query in ["family=Lee&family=Leeds", "family=Leeds&family=Lee"] {
        let refused = desk.get(&format!("{}?{query}", path::PATIENTS)).await;
        assert_eq!(refused.status, 400);
        assert_eq!(complaints(&refused), ["family: sent more than once"]);
    }
}

#[tokio::test]
async fn a_correction_leaves_everything_else_as_it_was() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let id = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let path = path::patient(id);
    let was: PatientAnswer = clinician.get(&path).await.json().unwrap();
    let before = demo.trail().await.unwrap().len();
    let change = PatientChange {
        details: PatientDetails {
            phone_mobile: Some("+1 555 0199".to_owned()),
            ..PatientDetails::default()
        },
        ..PatientChange::default()
    };
    let answer = clinician.patch(&path, &change).await;
    let changed: PatientAnswer = answer.json().unwrap();
    assert!(changed.updated_at > was.updated_at);
    let mut expected = PatientAnswer {
        updated_at: changed.updated_at,
        ..was
    };
    expected.telecom.phone_mobile = Some("+1 555 0199".to_owned());
    assert_eq!(changed, expected);
    assert_eq!(
        clinician.get(&path).await.json::<PatientAnswer>().unwrap(),
        expected
    );
    let entries = trail_since(&demo, before).await;
    let entry = entries
        .iter()
        .find(|entry| entry.action == "patient.updated")
        .unwrap();
    assert_eq!(
        entry.metadata.as_ref().unwrap()["fields"],
        json!(["phoneMobile"])
    );

    for (change, complaint) in [
        // It is on paper in other places by the time somebody notices a mistake.
        (
            json!({ "mrn": "T-9", "city": "Elsewhere" }),
            ": Unrecognized key: \"mrn\"",
        ),
        (json!({ "familyName": "" }), "familyName: "),
        // There would be nothing to write down about it.
        (json!({}), ": the patch must change at least one field"),
    ] {
        let refused = clinician.patch(&path, &change).await;
        assert_eq!(refused.status, 422, "{change}: {refused}");
        let complaints = complaints(&refused);
        assert!(
            complaints.len() == 1 && complaints[0].starts_with(complaint),
            "{complaints:?}"
        );
    }
    assert_eq!(
        clinician.get(&path).await.json::<PatientAnswer>().unwrap(),
        expected
    );
    let nobody = clinician
        .patch(&path::patient(Uuid::now_v7()), &json!({ "city": "X" }))
        .await;
    assert_eq!(nobody.status, 404);
}

#[tokio::test]
async fn whoever_is_in_the_list_can_still_have_a_closed_chart() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, elsewhere] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let (near, far) = (
        newcomer(&demo, here).await,
        newcomer(&demo, elsewhere).await,
    );
    // Whoever looks for somebody sees those who were registered at their own site.
    let query = PatientQuery {
        family: Some("Newcomer".to_owned()),
        ..PatientQuery::default()
    };
    let before = demo.trail().await.unwrap().len();
    let page = clinician
        .get(&with_query(path::PATIENTS, &query).unwrap())
        .await;
    let page: Page<PatientAnswer> = page.json().unwrap();
    assert_eq!((page.page.total, page.data[0].id), (1, near.id));
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["phi.read"]);
    assert_eq!(entries[0].metadata.as_ref().unwrap()["targetCount"], 1);

    // Neither of them is their patient, and the answer is the one for somebody who does not exist.
    let change = json!({ "city": "Elsewhere" });
    let nobody = clinician
        .get(&path::patient(Uuid::now_v7()))
        .await
        .problem()
        .unwrap();
    for patient in [near.id, far.id] {
        for refused in [
            clinician.get(&path::patient(patient)).await,
            clinician.patch(&path::patient(patient), &change).await,
        ] {
            let problem = refused.problem().unwrap();
            assert_eq!((problem.status, &problem.detail), (404, &nobody.detail));
        }
    }
    let rows = demo
        .rows::<Patient>(&Filter::default().is("id", far.id))
        .await
        .unwrap();
    assert_eq!(rows, [far]);
}

/// A page that has a visit or a bill needs the name, wherever the patient was registered. A search stays with the patients of
/// the site.
#[tokio::test]
async fn somebody_named_by_number_is_found_wherever_they_were_registered() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, elsewhere] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let near = newcomer(&demo, here).await;
    let (stranger, booked, seen) = (
        newcomer(&demo, elsewhere).await,
        newcomer(&demo, elsewhere).await,
        newcomer(&demo, elsewhere).await,
    );
    let colleague = demo.id_of::<User>("email", "b.testberg@demo.invalid").await;
    let colleague = colleague.unwrap();
    let days = |days: i64| moment(SignedDuration::from_hours(24 * days));
    let booking = json!({
        "patientId": booked.id,
        "providerId": colleague,
        "facilityId": here,
        "typeCode": "check-up",
        "typeDisplay": "Check-up",
        "start": days(1),
        "end": days(2),
        "durationMinutes": 30,
    });
    demo.insert::<Appointment>(&booking).await.unwrap();
    let visit = json!({
        "patientId": seen.id,
        "providerId": colleague,
        "facilityId": here,
        "class": "AMBULATORY",
        "status": "COMPLETED",
        "startedAt": days(-1_000),
    });
    demo.insert::<Encounter>(&visit).await.unwrap();

    let found = async |query: PatientQuery| {
        let page = clinician
            .get(&with_query(path::PATIENTS, &query).unwrap())
            .await;
        let page: Page<PatientAnswer> = page.json().unwrap();
        let mut found: Vec<_> = page.iter().map(|patient| patient.id).collect();
        assert_eq!(page.page.total, found.len() as u64);
        found.sort_unstable();
        found
    };
    let everybody = vec![near.id, stranger.id, booked.id, seen.id];
    let before = demo.trail().await.unwrap().len();
    let named = found(PatientQuery {
        ids: Some(Ids(everybody)),
        ..PatientQuery::default()
    });
    let mut expected = vec![near.id, booked.id, seen.id];
    expected.sort_unstable();
    assert_eq!(named.await, expected);
    // Nobody has opened a chart by that.
    assert_eq!(actions(&trail_since(&demo, before).await), ["phi.read"]);

    let searched = found(PatientQuery {
        family: Some("Newcomer".to_owned()),
        ..PatientQuery::default()
    });
    assert_eq!(searched.await, [near.id]);
}
