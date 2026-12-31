//! When and where a patient was seen, and what for.

use openrunic_database::{
    Filter,
    tables::clinical::{Condition, Encounter},
};
use serde_json::{Value, json};

use crate::support::{copy, demo, found, get, ids, is_for_its_site, sites};

#[tokio::test]
async fn a_visit_is_there_for_those_who_work_where_it_was() {
    let demo = demo().await;
    let [here, elsewhere] = sites(&demo).await;
    let known = Filter::default().is("facilityId", here);
    let known: Encounter = demo.rows(&known).await.unwrap().remove(0);
    let changes = json!({ "facilityId": elsewhere, "appointmentId": null });
    let there = copy(&demo, &known, changes).await;
    is_for_its_site(&demo, "Encounter", known.patient_id, [known.id, there.id]).await;
}

/// Nobody closes every visit. One without an end would otherwise be found on every day since.
#[tokio::test]
async fn a_visit_is_found_by_the_day_it_began_on() {
    let demo = demo().await;
    let known: Encounter = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let mut visits = Vec::new();
    for end in [None, Some("2019-03-05T00:30:00Z")] {
        let changes = json!({
            "startedAt": "2019-03-04T23:30:00Z",
            "endedAt": end,
            "appointmentId": null,
        });
        visits.push(copy(&demo, &known, changes).await.id.to_string());
    }
    visits.sort_unstable();
    let person = demo.signed_in_as("clinician");
    let on = async |date: &str| {
        let patient = known.patient_id;
        let list = format!("/fhir/Encounter?patient={patient}&date={date}");
        let mut found = ids(&get(&person, &list).await);
        found.sort_unstable();
        found
    };
    assert_eq!(on("2019-03-04").await, visits);
    for date in ["2019-03-03", "2019-03-05", "lt2019-03-04"] {
        assert_eq!(on(date).await, [""; 0], "{date}");
    }
}

/// A problem has the code it is billed under and, where somebody chose one, the one that says it more
/// closely. The resource shows both, so both have to find it.
#[tokio::test]
async fn a_problem_is_found_by_either_of_its_codes() {
    let demo = demo().await;
    let both = Filter::default().is_set("snomedCode", true);
    let known: Condition = demo.rows(&both).await.unwrap().remove(0);
    let changes = json!({ "code": "Z99.8", "snomedCode": null });
    copy(&demo, &known, changes).await;
    let person = demo.signed_in_as("clinician");
    let patient = known.patient_id;
    let list = format!("/fhir/Condition?_count=100&patient={patient}");
    let all = found(&get(&person, &list).await);
    let codings = |condition: &Value| condition["code"]["coding"].as_array().unwrap().clone();
    let shown = all
        .iter()
        .find(|condition| condition["id"] == known.id.to_string());
    let shown = codings(shown.unwrap());
    assert_eq!(shown.len(), 2, "{shown:#?}");
    for coding in &shown {
        let [system, code] = ["system", "code"].map(|name| coding[name].as_str().unwrap());
        let have_it = all
            .iter()
            .filter(|condition| codings(condition).contains(coding));
        let expected: Vec<_> = have_it
            .map(|condition| condition["id"].as_str().unwrap())
            .collect();
        assert!(expected.len() < all.len(), "{all:#?}");
        for sought in [code.to_owned(), format!("{system}%7C{code}")] {
            let page = get(&person, &format!("{list}&code={sought}")).await;
            assert_eq!(ids(&page), expected, "{sought}");
        }
        // Under the name of the other system it is a code that nobody has.
        let others = shown.iter().filter(|other| *other != coding);
        for other in others.map(|other| other["system"].as_str().unwrap()) {
            let page = get(&person, &format!("{list}&code={other}%7C{code}")).await;
            assert_eq!(ids(&page), [""; 0], "{other}");
        }
    }
}
