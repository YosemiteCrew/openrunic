use openrunic_database::tables::care as tables;
use openrunic_fhir::{care_plan, care_team, device, goal};
use serde_json::{Value, json};

use crate::support::{
    ANOTHER_ROW, CHANGED, CLINICIAN, PATIENT, ROW, SOMETHING, VISIT, lost, read, row, sent, sparse,
    to, with,
};

fn a_team() -> Value {
    row(json!({
        "patientId": PATIENT,
        "status": "ACTIVE",
        "name": "Blood pressure team",
        "periodStart": "2026-01-01T00:00:00.000Z",
        "periodEnd": "2026-12-31T00:00:00.000Z",
    }))
}

fn a_member() -> Value {
    row(json!({
        "careTeamId": SOMETHING,
        "patientId": PATIENT,
        "memberType": "USER",
        "memberUserId": CLINICIAN,
        "memberRelatedPersonId": VISIT,
        "roleCode": "17561000",
        "roleSystem": "http://snomed.info/sct",
        "roleText": "Cardiologist",
        "periodStart": "2026-02-01T00:00:00.000Z",
        "periodEnd": "2026-11-30T00:00:00.000Z",
    }))
}

fn a_plan() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "status": "ACTIVE",
        "intent": "PLAN",
        "title": "Assessment and plan",
        "narrative": "Hypertension, not controlled.\nIncrease lisinopril.\n\nRecheck in 4 weeks.",
        "periodStart": "2026-08-17T09:50:00.000Z",
        "periodEnd": "2026-09-14T09:50:00.000Z",
        "authorId": CLINICIAN,
    }))
}

fn a_goal() -> Value {
    row(json!({
        "patientId": PATIENT,
        "carePlanId": SOMETHING,
        "lifecycleStatus": "ACTIVE",
        "achievementStatus": "IMPROVING",
        "priority": "HIGH",
        "description": "Blood pressure below 130",
        "descriptionCode": "BP-130",
        "descriptionSystem": "https://goals.example.org",
        "targetMeasureCode": "BP-SYS",
        "targetMeasureSystem": "https://measures.example.org",
        "targetValue": null,
        "targetLow": 110,
        "targetHigh": 130,
        "targetUnit": "mm[Hg]",
        "startDate": "2026-08-17",
        "dueDate": "2026-11-17",
        "statusReason": "Started the new dose",
        "expressedByUserId": CLINICIAN,
    }))
}

fn an_implant() -> Value {
    row(json!({
        "patientId": PATIENT,
        "status": "ACTIVE",
        "typeCode": "PACE-1",
        "typeSystem": "https://devices.example.org",
        "typeText": "Cardiac pacemaker",
        "deviceIdentifier": "00844588003288",
        "udiCarrierHrf": "(01)00844588003288(17)290101(10)L1(21)S1",
        "distinctIdentifier": "D-1",
        "lotNumber": "L1",
        "serialNumber": "S1",
        "manufacturer": "Example Devices",
        "modelNumber": "M-1",
        "manufactureDate": "2024-01-01",
        "expirationDate": "2029-01-01",
    }))
}

#[test]
fn a_team_is_a_care_team() {
    let row = a_team();
    let alone = |row: &tables::CareTeam| care_team(row, &[]);

    assert_eq!(
        sent(care_team(&read(&row), &[read(&a_member())])),
        json!({
            "resourceType": "CareTeam",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "active",
            "name": "Blood pressure team",
            "subject": to("Patient", PATIENT),
            "period": { "start": "2026-01-01T00:00:00.000Z", "end": "2026-12-31T00:00:00.000Z" },
            "participant": [{
                "id": ROW,
                "role": [{
                    "coding": [{ "system": "http://snomed.info/sct", "code": "17561000" }],
                    "text": "Cardiologist",
                }],
                "member": to("Practitioner", CLINICIAN),
                "period": {
                    "start": "2026-02-01T00:00:00.000Z",
                    "end": "2026-11-30T00:00:00.000Z",
                },
            }],
        })
    );
    assert_eq!(lost(&row, alone), ["createdAt", "tenantId"]);
    assert_eq!(
        lost(&sparse::<tables::CareTeam>(&row), alone),
        ["createdAt", "tenantId"]
    );
}

#[test]
fn a_member_of_a_team_is_somebody_in_a_role_for_a_time() {
    let write =
        |row: &tables::CareTeamParticipant| care_team(&read(&a_team()), std::slice::from_ref(row));

    // A clinician is a member by one column and somebody the patient knows by another.
    assert_eq!(
        lost(&a_member(), write),
        [
            "careTeamId",
            "createdAt",
            "memberRelatedPersonId",
            "patientId",
            "tenantId",
        ]
    );
}

#[test]
fn a_member_goes_by_what_they_are() {
    let member_of = |kind: &str| {
        let member = read(&with(&a_member(), json!({ "memberType": kind })));
        sent(care_team(&read(&a_team()), &[member]))["participant"][0]["member"].clone()
    };

    assert_eq!(member_of("USER"), to("Practitioner", CLINICIAN));
    assert_eq!(member_of("RELATED_PERSON"), to("RelatedPerson", VISIT));
    assert_eq!(member_of("PATIENT"), to("Patient", PATIENT));
}

#[test]
fn somebody_who_cannot_be_named_is_not_a_member() {
    let nobody = read(&with(&a_member(), json!({ "memberUserId": null })));
    let somebody = read(&with(&a_member(), json!({ "id": ANOTHER_ROW })));
    let team = sent(care_team(&read(&a_team()), &[nobody, somebody]));

    assert_eq!(team["participant"].as_array().unwrap().len(), 1);
    assert_eq!(team["participant"][0]["id"], ANOTHER_ROW);
}

#[test]
fn a_plan_is_a_care_plan_with_its_goals() {
    let row = a_plan();
    let alone = |row: &tables::CarePlan| care_plan(row, &[]);

    assert_eq!(
        sent(care_plan(&read(&row), &[read(&a_goal())])),
        json!({
            "resourceType": "CarePlan",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "text": {
                "status": "additional",
                "div": "<div xmlns=\"http://www.w3.org/1999/xhtml\"><p>Hypertension, not controlled.\nIncrease lisinopril.</p><p>Recheck in 4 weeks.</p></div>",
            },
            "status": "active",
            "intent": "plan",
            "category": [{
                "coding": [{
                    "system": "http://hl7.org/fhir/us/core/CodeSystem/careplan-category",
                    "code": "assess-plan",
                }],
            }],
            "title": "Assessment and plan",
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "period": { "start": "2026-08-17T09:50:00.000Z", "end": "2026-09-14T09:50:00.000Z" },
            "author": to("Practitioner", CLINICIAN),
            "goal": [to("Goal", ROW)],
        })
    );
    assert_eq!(lost(&row, alone), ["createdAt", "tenantId"]);
    assert_eq!(
        lost(&sparse::<tables::CarePlan>(&row), alone),
        ["createdAt", "tenantId"]
    );
}

#[test]
fn members_and_goals_keep_their_order() {
    let ids = [ANOTHER_ROW, ROW];
    let members = ids.map(|id| read(&with(&a_member(), json!({ "id": id }))));
    let goals = ids.map(|id| read(&with(&a_goal(), json!({ "id": id }))));

    let team = sent(care_team(&read(&a_team()), &members));
    let plan = sent(care_plan(&read(&a_plan()), &goals));

    assert_eq!(team["participant"][0]["id"], ANOTHER_ROW);
    assert_eq!(team["participant"][1]["id"], ROW);
    assert_eq!(
        plan["goal"],
        json!([to("Goal", ANOTHER_ROW), to("Goal", ROW)])
    );
}

#[test]
fn a_team_can_have_nobody_in_it_and_a_plan_no_goals() {
    let team = sent(care_team(&read(&a_team()), &[]));
    let plan = sent(care_plan(&read(&a_plan()), &[]));

    assert_eq!(team["subject"], to("Patient", PATIENT));
    assert_eq!(team.get("participant"), None);
    assert_eq!(plan["subject"], to("Patient", PATIENT));
    assert_eq!(plan.get("goal"), None);
}

#[test]
fn a_team_and_a_plan_changed_when_the_last_part_of_them_did() {
    let later = json!({ "updatedAt": "2026-08-19T00:00:00.000Z" });
    let member = read(&with(&a_member(), later.clone()));
    let goal = read(&with(&a_goal(), later));

    let team = sent(care_team(&read(&a_team()), &[member]));
    let plan = sent(care_plan(&read(&a_plan()), &[goal]));

    assert_eq!(team["meta"]["lastUpdated"], "2026-08-19T00:00:00.000Z");
    assert_eq!(plan["meta"]["lastUpdated"], "2026-08-19T00:00:00.000Z");
}

/// What a plan says to a person who reads it.
fn narrative_of(text: &str) -> Value {
    let row = with(&a_plan(), json!({ "narrative": text }));
    sent(care_plan(&read(&row), &[]))["text"]["div"].clone()
}

#[test]
fn a_plan_reads_the_way_it_was_written() {
    assert_eq!(
        narrative_of("  One.\nStill one.  \n\n \n\t\nTwo.\n"),
        "<div xmlns=\"http://www.w3.org/1999/xhtml\"><p>One.\nStill one.</p><p>Two.</p></div>"
    );
    // Some programs put a mark that nobody sees in front of what is copied out of them.
    assert_eq!(
        narrative_of("\u{feff}One.\n\u{feff}\nTwo."),
        "<div xmlns=\"http://www.w3.org/1999/xhtml\"><p>One.</p><p>Two.</p></div>"
    );
}

#[test]
fn a_plan_cannot_say_anything_in_markup() {
    assert_eq!(
        narrative_of("<script>BP < 140 & \"stable\" isn't &lt;</script>"),
        "<div xmlns=\"http://www.w3.org/1999/xhtml\"><p>&lt;script&gt;BP &lt; 140 &amp; \
         &quot;stable&quot; isn&apos;t &amp;lt;&lt;/script&gt;</p></div>"
    );
}

#[test]
fn characters_that_xml_cannot_carry_are_left_out_of_a_plan() {
    assert_eq!(
        narrative_of("\u{0}Low\u{1}er \u{b}the\u{fffe} dose \u{1f48a}\t(half)\r\u{ffff}"),
        "<div xmlns=\"http://www.w3.org/1999/xhtml\"><p>Lower the dose \u{1f48a}\t(half)</p></div>"
    );
}

#[test]
fn a_plan_with_nothing_to_read_has_no_text() {
    for nothing in ["", " \n\n\t", "\u{1}", "\u{feff}"] {
        assert_eq!(narrative_of(nothing), Value::Null, "{nothing:?}");
    }
}

#[test]
fn a_hundred_thousand_blank_lines_take_no_time() {
    let started = std::time::Instant::now();
    narrative_of(&format!("One.{}Two.", "\n ".repeat(100_000)));

    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn a_goal_is_a_goal() {
    let row = a_goal();

    assert_eq!(
        sent(goal(&read(&row))),
        json!({
            "resourceType": "Goal",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "lifecycleStatus": "active",
            "achievementStatus": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/goal-achievement",
                    "code": "improving",
                }],
            },
            "priority": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/goal-priority",
                    "code": "high-priority",
                }],
            },
            "description": {
                "coding": [{ "system": "https://goals.example.org", "code": "BP-130" }],
                "text": "Blood pressure below 130",
            },
            "subject": to("Patient", PATIENT),
            "startDate": "2026-08-17",
            "target": [{
                "measure": {
                    "coding": [{ "system": "https://measures.example.org", "code": "BP-SYS" }],
                },
                "detailRange": {
                    "low": {
                        "value": 110,
                        "unit": "mm[Hg]",
                        "system": "http://unitsofmeasure.org",
                        "code": "mm[Hg]",
                    },
                    "high": {
                        "value": 130,
                        "unit": "mm[Hg]",
                        "system": "http://unitsofmeasure.org",
                        "code": "mm[Hg]",
                    },
                },
                "dueDate": "2026-11-17",
            }],
            "statusReason": "Started the new dose",
            "expressedBy": to("Practitioner", CLINICIAN),
        })
    );
    assert_eq!(lost(&row, goal), ["carePlanId", "createdAt", "tenantId"]);
    // Without a code there is nothing for its system to say, nor for a unit without a number.
    assert_eq!(
        lost(&sparse::<tables::Goal>(&row), goal),
        [
            "carePlanId",
            "createdAt",
            "descriptionSystem",
            "targetMeasureSystem",
            "targetUnit",
            "tenantId",
        ]
    );
}

#[test]
fn a_goal_aims_for_a_number_or_for_between_two() {
    let target_of = |columns: Value| {
        let row = with(&sparse::<tables::Goal>(&a_goal()), columns);
        sent(goal(&read(&row)))["target"].clone()
    };
    let millimetres = |value: i32| {
        json!({
            "value": value,
            "unit": "mm[Hg]",
            "system": "http://unitsofmeasure.org",
            "code": "mm[Hg]",
        })
    };
    let itself = json!({ "text": "Blood pressure below 130" });

    // Nobody said what is measured, and a number needs to be told. The goal says it in words.
    assert_eq!(
        target_of(json!({ "targetValue": 130, "targetUnit": "mm[Hg]" })),
        json!([{ "measure": itself, "detailQuantity": millimetres(130) }])
    );
    assert_eq!(
        target_of(json!({ "targetLow": 110, "targetUnit": "mm[Hg]" })),
        json!([{ "measure": itself, "detailRange": { "low": millimetres(110) } }])
    );
    assert_eq!(
        target_of(json!({ "targetHigh": 130, "targetUnit": "mm[Hg]" })),
        json!([{ "measure": itself, "detailRange": { "high": millimetres(130) } }])
    );
    // An empty code says no more than none does.
    assert_eq!(
        target_of(json!({
            "targetMeasureCode": "",
            "targetValue": 130,
            "targetUnit": "mm[Hg]",
        })),
        json!([{ "measure": itself, "detailQuantity": millimetres(130) }])
    );
    // Without a number, a day is all there is to aim for.
    assert_eq!(
        target_of(json!({ "dueDate": "2026-11-17" })),
        json!([{ "dueDate": "2026-11-17" }])
    );
    assert_eq!(target_of(json!({})), Value::Null);
}

#[test]
fn a_code_without_a_system_is_from_the_usual_one() {
    for nothing in [json!(null), json!("")] {
        let goal = sent(goal(&read(&with(
            &a_goal(),
            json!({ "descriptionSystem": nothing, "targetMeasureSystem": nothing }),
        ))));
        let device = sent(device(&read(&with(
            &an_implant(),
            json!({ "typeSystem": nothing }),
        ))));

        assert_eq!(
            goal["description"]["coding"][0]["system"],
            "http://snomed.info/sct"
        );
        assert_eq!(
            goal["target"][0]["measure"]["coding"][0]["system"],
            "http://loinc.org"
        );
        assert_eq!(
            device["type"]["coding"][0]["system"],
            "http://snomed.info/sct"
        );
    }
}

#[test]
fn what_nobody_coded_is_said_in_words() {
    let goal = sent(goal(&read(&sparse::<tables::Goal>(&a_goal()))));
    let device = sent(device(&read(&sparse::<tables::Device>(&an_implant()))));

    assert_eq!(
        goal["description"],
        json!({ "text": "Blood pressure below 130" })
    );
    assert_eq!(device["type"], json!({ "text": "Cardiac pacemaker" }));
    // Nor did anybody scan the implant, so it has no barcode.
    assert_eq!(device.get("udiCarrier"), None);
}

#[test]
fn an_implant_is_a_device() {
    let row = an_implant();

    assert_eq!(
        sent(device(&read(&row))),
        json!({
            "resourceType": "Device",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "udiCarrier": [{
                "deviceIdentifier": "00844588003288",
                "carrierHRF": "(01)00844588003288(17)290101(10)L1(21)S1",
            }],
            "status": "active",
            "distinctIdentifier": "D-1",
            "manufacturer": "Example Devices",
            "manufactureDate": "2024-01-01",
            "expirationDate": "2029-01-01",
            "lotNumber": "L1",
            "serialNumber": "S1",
            "modelNumber": "M-1",
            "type": {
                "coding": [{ "system": "https://devices.example.org", "code": "PACE-1" }],
                "text": "Cardiac pacemaker",
            },
            "patient": to("Patient", PATIENT),
        })
    );
    assert_eq!(lost(&row, device), ["createdAt", "tenantId"]);
    // Without a code there is nothing for its system to say.
    assert_eq!(
        lost(&sparse::<tables::Device>(&row), device),
        ["createdAt", "tenantId", "typeSystem"]
    );
}

#[test]
fn a_barcode_is_never_put_together_from_its_parts() {
    let row = with(&an_implant(), json!({ "udiCarrierHrf": null }));

    assert_eq!(
        sent(device(&read(&row)))["udiCarrier"],
        json!([{ "deviceIdentifier": "00844588003288" }])
    );
}
