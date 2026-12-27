//! Who finds what: their own practice, their own sites, the patients they look after, and in the portal
//! one chart. All of it holds on every route, also on those that change something.

use openrunic_api_clinical::{path, problems::ProblemAnswer};
use openrunic_api_core::{Actor, Method, Page, Principal};
use openrunic_database::tables::clinical::{Condition, Encounter};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Ask, Chart, actions, days_ago, demo, entries_of, exampla, join_care_team, last_entry, newcomer,
    site, testberg, testina,
};

const LISTS: [&str; 6] = [
    path::ENCOUNTERS,
    path::NOTES,
    path::PROBLEMS,
    path::ALLERGIES,
    path::IMMUNISATIONS,
    path::OBSERVATIONS,
];

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    demo().await.check_gates().await.unwrap();
}

#[tokio::test]
async fn what_is_not_there_is_not_there_on_any_route() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let nothing = Chart {
        site: site(&demo, "SPR").await,
        patient: Uuid::now_v7(),
        provider: testberg(&demo).await,
        visit: Uuid::now_v7(),
        draft: Uuid::now_v7(),
        signed: Uuid::now_v7(),
        problem: Uuid::now_v7(),
        allergy: Uuid::now_v7(),
        dose: Uuid::now_v7(),
        observation: Uuid::now_v7(),
    };
    for ask in nothing.every_route().iter().filter(|ask| !ask.lists()) {
        let answer = ask.by(&clinician).await;
        assert_eq!(answer.status, 404, "{ask}: {answer}");
        let detail = answer.problem().unwrap().detail;
        assert_eq!(detail, format!("No such {}.", ask.what()), "{ask}");
    }
    assert_eq!(nothing.contents(&demo).await["notes"], json!([]));
}

/// The answer is the one for something that is not there, so nobody learns from it that there is a record.
#[tokio::test]
async fn a_chart_is_closed_until_there_is_a_reason_to_open_it() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let chart = Chart::of(&demo, newcomer(&demo).await, clinician.user).await;
    let before = chart.contents(&demo).await;
    for ask in chart.every_route().iter().filter(|ask| !ask.records()) {
        let answer = ask.by(&clinician).await;
        assert_eq!(answer.status, 404, "{ask}: {answer}");
        let detail = answer.problem().unwrap().detail;
        assert_eq!(detail, format!("No such {}.", ask.what()), "{ask}");
        let last = last_entry(&demo).await;
        assert_eq!(last.action, "chart.access.denied", "{ask}");
        assert_eq!(last.patient_id, Some(chart.patient), "{ask}");
    }
    assert_eq!(chart.contents(&demo).await, before);

    join_care_team(&demo, chart.patient, clinician.user).await;
    for ask in chart.every_route() {
        let answer = ask.by(&clinician).await;
        assert!([200, 201].contains(&answer.status), "{ask}: {answer}");
    }
}

/// Whoever types in what came by post does not look after the patient, and what they typed must not be
/// lost. It does not open the chart to them.
#[tokio::test]
async fn something_can_be_added_to_the_chart_of_a_patient_one_does_not_know() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let chart = Chart::of(&demo, newcomer(&demo).await, clinician.user).await;
    for ask in chart.every_route().iter().filter(|ask| ask.records()) {
        let (answer, entries) = entries_of(&demo, ask.by(&clinician)).await;
        assert_eq!(answer.status, 201, "{ask}: {answer}");
        assert_eq!(entries.len(), 1, "{ask}: {:?}", actions(&entries));
        assert!(
            entries[0].action.ends_with(".created"),
            "{ask}: {:?}",
            actions(&entries)
        );
        assert_eq!(entries[0].patient_id, Some(chart.patient), "{ask}");
        let there = clinician.get(answer.header("location")).await;
        assert_eq!(there.status, 404, "{ask}: {there}");
    }
}

#[tokio::test]
async fn nothing_of_another_practice_is_there() {
    let (demo, other) = (demo().await, demo().await);
    let clinician = demo.signed_in_as("clinician");
    let namesake = other.signed_in_as("clinician");
    let theirs = Chart::of(&other, testina(&other).await, namesake.user).await;
    let before = theirs.contents(&other).await;
    for ask in theirs.every_route() {
        let answer = ask.by(&clinician).await;
        if ask.lists() {
            let page: Page<Value> = answer.json().unwrap();
            assert_eq!((page.data.len(), page.page.total), (0, 0), "{ask}");
        } else if ask.route() == "POST /bff/v0/encounters" {
            // The site comes first, and is one that this clinician was not granted.
            assert_eq!(answer.status, 403, "{ask}: {answer}");
        } else {
            assert_eq!(answer.status, 404, "{ask}: {answer}");
        }
    }
    assert_eq!(theirs.contents(&other).await, before);
}

#[tokio::test]
async fn a_patient_sees_their_own_chart_and_no_other() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = demo.signed_in_as("patient-portal");
    let own = Chart::of(&demo, patient.user, clinician.user).await;
    for ask in own.every_route() {
        let answer = ask.by(&patient).await;
        let expected = if ask.method == Method::GET { 200 } else { 403 };
        assert_eq!(answer.status, expected, "{ask}: {answer}");
    }

    let other = Chart::of(&demo, exampla(&demo).await, clinician.user).await;
    for ask in other
        .every_route()
        .iter()
        .filter(|ask| ask.method == Method::GET)
    {
        let answer = ask.by(&patient).await;
        if ask.lists() {
            let page: Page<Value> = answer.json().unwrap();
            assert_eq!((page.data.len(), page.page.total), (0, 0), "{ask}");
        } else {
            assert_eq!(answer.status, 404, "{ask}: {answer}");
        }
    }

    for list in LISTS {
        let page: Page<Value> = patient.get(list).await.json().unwrap();
        assert!(!page.data.is_empty(), "{list}");
        let theirs = |row: &Value| row["patientId"] == json!(patient.user);
        assert!(page.data.iter().all(theirs), "{list}: {:?}", page.data);
    }
}

/// A program can have a token that is good for one chart, whatever it may do there.
#[tokio::test]
async fn whoever_is_confined_to_one_chart_changes_nothing_in_another() {
    let demo = demo().await;
    let clinician = demo.principal("clinician");
    let cosigner = Uuid::parse_str(&clinician.subject).unwrap();
    let own = Chart::of(&demo, testina(&demo).await, cosigner).await;
    let other = Chart::of(&demo, exampla(&demo).await, cosigner).await;
    let confined = demo.signed_in(Principal {
        own_chart: Some(own.patient),
        ..clinician
    });

    let before = other.contents(&demo).await;
    for ask in other
        .every_route()
        .iter()
        .filter(|ask| ask.method != Method::GET)
    {
        let answer = ask.by(&confined).await;
        assert_eq!(answer.status, 404, "{ask}: {answer}");
    }
    assert_eq!(other.contents(&demo).await, before);

    // A name under something is that of somebody who works here, also in the one chart.
    for ask in own.every_route() {
        let answer = ask.by(&confined).await;
        let expected: &[u16] = if ask.signs() { &[403] } else { &[200, 201] };
        assert!(expected.contains(&answer.status), "{ask}: {answer}");
    }
}

/// A signature is for somebody who can be asked about it later.
#[tokio::test]
async fn a_program_puts_no_name_under_anything() {
    let demo = demo().await;
    let clinician = demo.principal("clinician");
    let cosigner = Uuid::parse_str(&clinician.subject).unwrap();
    let chart = Chart::of(&demo, testina(&demo).await, cosigner).await;
    let program = demo.signed_in(Principal {
        actor: Actor::Service,
        ..clinician
    });

    let before = chart.contents(&demo).await;
    let mut signed = 0;
    for ask in chart.every_route().iter().filter(|ask| ask.signs()) {
        let (answer, entries) = entries_of(&demo, ask.by(&program)).await;
        assert_eq!(answer.status, 403, "{ask}: {answer}");
        assert!(actions(&entries).contains(&"authorisation.denied"), "{ask}");
        signed += 1;
    }
    assert_eq!(signed, 4);
    assert_eq!(chart.contents(&demo).await, before);
}

#[tokio::test]
async fn a_visit_is_for_whoever_was_granted_its_site() {
    let demo = demo().await;
    let (springfield, riverbend) = (site(&demo, "SPR").await, site(&demo, "RIV").await);
    let elsewhere = Principal {
        facilities: vec![riverbend],
        ..demo.principal("clinician")
    };
    let elsewhere = demo.signed_in(elsewhere);
    let chart = Chart::of(&demo, newcomer(&demo).await, elsewhere.user).await;
    // They look after the patient, so it is the site alone that is in the way.
    join_care_team(&demo, chart.patient, elsewhere.user).await;

    let before = chart.contents(&demo).await;
    let visits = |ask: &Ask| ask.path.starts_with(path::ENCOUNTERS);
    for ask in chart.every_route().into_iter().filter(visits) {
        let answer = ask.by(&elsewhere).await;
        if ask.lists() {
            let page: Page<Value> = answer.json().unwrap();
            assert_eq!((page.data.len(), page.page.total), (0, 0), "{ask}");
            continue;
        }
        assert_eq!(answer.status, 403, "{ask}: {answer}");
        let detail = answer.problem().unwrap().detail;
        assert_eq!(
            detail, "This principal has no grant for that facility.",
            "{ask}"
        );
        let last = last_entry(&demo).await;
        assert_eq!(last.action, "authorisation.denied", "{ask}");
        assert_eq!(last.facility_id, Some(springfield), "{ask}");
        assert_eq!(last.metadata.unwrap()["reason"], "facility", "{ask}");
    }
    let there = format!("{}?facilityId={springfield}", path::ENCOUNTERS);
    assert_eq!(elsewhere.get(&there).await.status, 403);
    assert_eq!(chart.contents(&demo).await, before);

    // What else is in the chart is at no site.
    for ask in chart.every_route().into_iter().filter(|ask| !visits(ask)) {
        let answer = ask.by(&elsewhere).await;
        assert!([200, 201].contains(&answer.status), "{ask}: {answer}");
    }
    // Whoever sees to the whole practice has every site, and still needs a reason to open the chart.
    let admin = Principal {
        facilities: vec![],
        ..demo.principal("admin")
    };
    let admin = demo.signed_in(admin);
    assert_eq!(admin.get(&path::encounter(chart.visit)).await.status, 200);
}

#[tokio::test]
async fn a_list_of_visits_is_that_of_the_sites_somebody_was_granted() {
    let demo = demo().await;
    let (springfield, riverbend) = (site(&demo, "SPR").await, site(&demo, "RIV").await);
    let visit = |site: Uuid, patient: Uuid, provider: Uuid| {
        json!({
            "facilityId": site,
            "patientId": patient,
            "providerId": provider,
            "startedAt": days_ago(1),
        })
    };
    let provider = testberg(&demo).await;
    let there = visit(riverbend, exampla(&demo).await, provider);
    let there: Encounter = demo.insert(&there).await.unwrap();

    let sites = async |facilities: Vec<Uuid>, path: &str| {
        let person = Principal {
            facilities,
            ..demo.principal("clinician")
        };
        let page = demo.signed_in(person).get(path).await;
        let page: Page<Value> = page.json().unwrap();
        let mut sites: Vec<_> = page
            .data
            .iter()
            .map(|visit| visit["facilityId"].clone())
            .collect();
        sites.dedup();
        (sites, page.page.total)
    };
    let (springfields, all) = ([json!(springfield)], [springfield, riverbend]);
    assert_eq!(
        sites(vec![springfield], path::ENCOUNTERS).await,
        (springfields.to_vec(), 10)
    );
    assert_eq!(
        sites(vec![riverbend], path::ENCOUNTERS).await,
        (vec![json!(riverbend)], 1)
    );
    assert_eq!(sites(all.to_vec(), path::ENCOUNTERS).await.1, 11);
    assert_eq!(sites(vec![], path::ENCOUNTERS).await, (vec![], 0));
    let narrowed = format!("{}?facilityId={springfield}", path::ENCOUNTERS);
    assert_eq!(
        sites(all.to_vec(), &narrowed).await,
        (springfields.to_vec(), 10)
    );
    assert_eq!(there.facility_id, riverbend);
}

/// One closed chart on a page closes the page. Leaving it out would show a list that looks complete.
#[tokio::test]
async fn a_list_with_a_closed_chart_on_it_is_not_shown() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for list in LISTS {
        assert_eq!(
            clinician.get(&format!("{list}?pageSize=100")).await.status,
            200,
            "{list}"
        );
    }
    let chart = Chart::of(&demo, newcomer(&demo).await, clinician.user).await;
    for list in LISTS {
        let (answer, entries) =
            entries_of(&demo, clinician.get(&format!("{list}?pageSize=100"))).await;
        assert_eq!(answer.status, 404, "{list}: {answer}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "No such patient.",
            "{list}"
        );
        let (denied, before) = entries.split_last().unwrap();
        assert_eq!(denied.action, "chart.access.denied", "{list}");
        assert_eq!(denied.patient_id, Some(chart.patient), "{list}");
        // Nothing was read.
        assert!(
            before.iter().all(|entry| entry.action == "chart.access"),
            "{list}"
        );
    }
}

/// The charts of a page are decided one after another as they stand on it, and the first that is closed
/// is the last that anything is written about.
#[tokio::test]
async fn the_trail_says_which_charts_were_opened_before_the_one_that_was_closed() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let first = testina(&demo).await;
    let closed = newcomer(&demo).await;
    let last = exampla(&demo).await;
    for (patient, day) in [(first, 1), (closed, 2), (last, 3)] {
        let problem = json!({
            "patientId": patient,
            "code": "Z00.00",
            "display": "General examination",
            "recordedAt": days_ago(day),
        });
        demo.insert::<Condition>(&problem).await.unwrap();
    }
    let list = format!("{}?code=Z00.00&sort=recordedAt&order=desc", path::PROBLEMS);
    let told = async || {
        let (answer, entries) = entries_of(&demo, clinician.get(&list)).await;
        let told = entries
            .into_iter()
            .map(|entry| (entry.action, entry.patient_id));
        (answer.status, told.collect::<Vec<_>>())
    };
    let opened = |patient| ("chart.access".to_owned(), Some(patient));
    let refused = ("chart.access.denied".to_owned(), Some(closed));
    assert_eq!(told().await, (404, vec![opened(first), refused]));

    join_care_team(&demo, closed, clinician.user).await;
    let read = ("phi.read".to_owned(), None);
    let all = vec![opened(first), opened(closed), opened(last), read];
    assert_eq!(told().await, (200, all));
}

#[tokio::test]
async fn looking_for_a_reason_is_not_written_down_as_reading() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let chart = Chart::of(&demo, newcomer(&demo).await, clinician.user).await;
    join_care_team(&demo, chart.patient, clinician.user).await;
    let (answer, entries) = entries_of(&demo, clinician.get(&path::problem(chart.problem))).await;
    assert_eq!(answer.json::<ProblemAnswer>().unwrap().id, chart.problem);
    assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
    assert_eq!(
        entries[0].metadata.as_ref().unwrap()["relationship"],
        "care-team"
    );
    let targets = &entries[1].metadata.as_ref().unwrap()["targets"];
    let problem = json!({ "type": "Condition", "id": chart.problem, "patientId": chart.patient });
    assert_eq!(targets, &json!([problem]));
}
