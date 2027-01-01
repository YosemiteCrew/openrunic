//! What is planned for a patient.

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{
        care::{CarePlan, Goal},
        registration::Patient,
    },
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{demo, found, get, ids, newcomer, sites};

async fn plan(demo: &Demo, patient: Uuid) -> Uuid {
    let row = json!({
        "patientId": patient,
        "status": "ACTIVE",
        "intent": "PLAN",
        "narrative": "Walk more",
    });
    demo.insert::<CarePlan>(&row).await.unwrap().id
}

/// Something this patient wants to get to, written down in this minute. What a plan calls it.
async fn goal(demo: &Demo, patient: Uuid, plan: Option<Uuid>, minute: u32) -> String {
    let row = json!({
        "patientId": patient,
        "carePlanId": plan,
        "lifecycleStatus": "ACTIVE",
        "description": "Walk to the shop",
        "createdAt": format!("2026-08-10T10:{minute:02}:00.000Z"),
    });
    let goal: Goal = demo.insert(&row).await.unwrap();
    format!("Goal/{}", goal.id)
}

/// A goal that is in no plan or in another one would be a promise that nobody made. Nothing in the database
/// keeps the goal of one patient out of the plan of another, and whoever sees the plan may not see that one.
#[tokio::test]
async fn a_plan_names_all_of_its_own_goals_and_no_others() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patients: Vec<Patient> = demo.rows(&Filter::default()).await.unwrap();
    let [patient, another] = [patients[0].id, patients[1].id];
    let [site, _] = sites(&demo).await;
    let nobodys = newcomer(&demo, site).await.id;
    let crowded = plan(&demo, patient).await;
    let beside = plan(&demo, patient).await;
    let without = plan(&demo, patient).await;
    let anothers = plan(&demo, another).await;
    let mut many = Vec::new();
    // The last one is there first.
    for minute in (0..30).rev() {
        many.insert(0, goal(&demo, patient, Some(crowded), minute).await);
    }
    let one = goal(&demo, patient, Some(beside), 30).await;
    goal(&demo, patient, None, 31).await;
    goal(&demo, another, Some(crowded), 32).await;
    goal(&demo, nobodys, Some(crowded), 33).await;

    let page = found(&get(&clinician, "/fhir/CarePlan?_count=100").await);
    assert_eq!(page.len(), 4);
    for (id, expected) in [
        (crowded, many),
        (beside, vec![one]),
        (without, Vec::new()),
        (anothers, Vec::new()),
    ] {
        let read = get(&clinician, &format!("/fhir/CarePlan/{id}")).await;
        let named = read["goal"].as_array().into_iter().flatten();
        let named: Vec<&str> = named
            .map(|goal| goal["reference"].as_str().unwrap())
            .collect();
        assert_eq!(named, expected);
        assert!(page.contains(&read), "{id} is another one in the search");
    }
}

/// Every plan has the same category. Whoever asks for another one and gets all of them would believe that
/// they are of that one.
#[tokio::test]
async fn a_plan_is_found_by_the_category_it_has_and_by_no_other() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let plan = plan(&demo, patient.id).await;
    let read = get(&clinician, &format!("/fhir/CarePlan/{plan}")).await;
    let system = read["category"][0]["coding"][0]["system"].as_str().unwrap();
    for (category, is_found) in [
        ("assess-plan", true),
        (&format!("{system}|assess-plan"), true),
        (&format!("{system}|"), true),
        ("careteam", false),
        ("ASSESS-PLAN", false),
        (&format!("{system}|careteam"), false),
        ("urn:example:elsewhere|assess-plan", false),
        ("|assess-plan", false),
        ("|", false),
        ("careteam,assess-plan", true),
        ("careteam,ASSESS-PLAN", false),
    ] {
        let page = get(&clinician, &format!("/fhir/CarePlan?category={category}")).await;
        let expected = if is_found {
            vec![plan.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(ids(&page), expected, "{category}");
        assert_eq!(page["total"], expected.len(), "{category}");
    }
}
