//! Who looks after a patient together.

use openrunic_database::{
    Filter,
    tables::{
        care::{CareTeam, CareTeamParticipant},
        registration::Patient,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{demo, found, get};

/// When the many in one team leave no room for whoever is in the next, that one reads as if nobody looked
/// after the patient.
#[tokio::test]
async fn a_crowded_team_has_everybody_and_takes_nobody_from_another() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let team = async |name: &str| {
        let row = json!({ "patientId": patient.id, "status": "ACTIVE", "name": name });
        demo.insert::<CareTeam>(&row).await.unwrap().id
    };
    let join = async |team: Uuid, minute: u32, left: Option<&str>| {
        let row = json!({
            "careTeamId": team,
            "patientId": patient.id,
            "memberType": "USER",
            "memberUserId": clinician.user,
            "roleCode": "17561000",
            "roleSystem": "http://snomed.info/sct",
            "roleText": format!("Number {minute}"),
            "periodEnd": left,
            "createdAt": format!("2026-08-10T10:{minute:02}:00.000Z"),
        });
        demo.insert::<CareTeamParticipant>(&row).await.unwrap();
    };
    let [crowded, small, empty] = [
        team("Crowded").await,
        team("Small").await,
        team("Empty").await,
    ];
    // The last one is there first, and the first one has left.
    for minute in (1..45).rev() {
        join(crowded, minute, None).await;
    }
    join(crowded, 0, Some("2026-08-20T10:00:00.000Z")).await;
    join(small, 45, None).await;

    let page = found(&get(&clinician, "/fhir/CareTeam?_count=100").await);
    assert_eq!(page.len(), 3);
    for (team, numbers) in [(crowded, 0..45), (small, 45..46), (empty, 0..0)] {
        let read = get(&clinician, &format!("/fhir/CareTeam/{team}")).await;
        let members = read["participant"].as_array().into_iter().flatten();
        let role = |member: &Value| member["role"][0]["text"].as_str().unwrap().to_owned();
        let roles: Vec<String> = members.map(role).collect();
        let expected: Vec<String> = numbers.map(|number| format!("Number {number}")).collect();
        assert_eq!(roles, expected);
        assert!(page.contains(&read), "{team} is another one in the search");
    }
    let read = get(&clinician, &format!("/fhir/CareTeam/{crowded}")).await;
    let left = &read["participant"][0]["period"]["end"];
    assert_eq!(left, "2026-08-20T10:00:00.000Z");
}

/// A program that has asked before wants to know what is new since then.
#[tokio::test]
async fn a_team_changed_when_it_did_or_the_last_of_its_members() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let at = |hour: u32| format!("2026-08-10T{hour}:00:00.000Z");
    // When the team was changed, when its members were in the order they joined, and which of these it says.
    for (team, members, expected) in [
        (10, vec![11, 14, 12], 14),
        (15, vec![11, 14, 12], 15),
        (13, vec![], 13),
    ] {
        let row = json!({ "patientId": patient.id, "status": "ACTIVE", "updatedAt": at(team) });
        let team: CareTeam = demo.insert(&row).await.unwrap();
        for (place, hour) in members.into_iter().enumerate() {
            let row = json!({
                "careTeamId": team.id,
                "patientId": patient.id,
                "memberType": "PATIENT",
                "roleCode": "116154003",
                "roleSystem": "http://snomed.info/sct",
                "createdAt": format!("2026-08-10T0{place}:00:00.000Z"),
                "updatedAt": at(hour),
            });
            demo.insert::<CareTeamParticipant>(&row).await.unwrap();
        }
        let read = get(&clinician, &format!("/fhir/CareTeam/{}", team.id)).await;
        assert_eq!(read["meta"]["lastUpdated"], at(expected));
    }
}
