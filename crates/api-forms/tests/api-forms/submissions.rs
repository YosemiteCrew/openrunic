//! Filling a form in: beginning it, finishing it, signing it, and what can still be done about it then.

use openrunic_api_core::testing::{Answered, Demo};
use openrunic_api_forms::{path, submissions::SubmissionAnswer};
use openrunic_database::{
    Filter,
    tables::{
        forms::{FormCompletedByType, FormSubmission, FormSubmissionStatus},
        inbox::{Task, TaskAssigneeType, TaskType},
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    acting_for, complaints, entries, everything, finds, form, her_visit, in_the_portal, intake,
    listed, new_submission, noted, practice, program, refused, row, rows, says, sorts, submission,
    testina, text, told, with, wrong,
};

#[tokio::test]
async fn a_list_is_narrowed_and_sorted_by_everything_it_offers() {
    let demo = practice().await;
    let (testina, visit) = (testina(&demo).await, her_visit(&demo).await);
    let other = form(&demo, json!({ "status": "PUBLISHED" })).await.id;
    for (form, status, at) in [
        (Some(other), "SIGNED", "2026-08-20T09:00:00.000Z"),
        (None, "SIGNED", "2026-08-18T09:00:00.000Z"),
        (Some(other), "IN_PROGRESS", "2026-08-19T09:00:00.000Z"),
    ] {
        let mut said = json!({ "status": status, "effectiveAt": at });
        if let Some(form) = form {
            said = with(
                said,
                json!({ "formDefinitionId": form, "encounterId": visit }),
            );
        }
        submission(&demo, testina, said).await;
    }
    let rows = rows::<FormSubmission>(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let list = path::SUBMISSIONS;
    for (column, value) in [
        ("patientId", testina.to_string()),
        ("encounterId", visit.to_string()),
        ("formDefinitionId", other.to_string()),
        ("status", "SIGNED".to_owned()),
    ] {
        let question = format!("{list}?{column}={value}");
        finds(&clinician, &question, &rows, |row| row[column] == value).await;
    }
    let every = format!(
        "{list}?patientId={testina}&encounterId={visit}&formDefinitionId={other}&status=SIGNED\
         &from=2026-08-20T00:00:00Z&to=2026-08-21T00:00:00Z"
    );
    let is_it = |row: &Value| row["formDefinitionId"] == json!(other) && row["status"] == "SIGNED";
    finds(&clinician, &every, &rows, is_it).await;

    sorts(&clinician, list, "effectiveAt", &rows, text("effectiveAt")).await;
    sorts(&clinician, list, "createdAt", &rows, text("createdAt")).await;
    let by_the_moment = clinician.get(&format!("{list}?sort=effectiveAt")).await;
    assert_eq!(clinician.get(list).await.body, by_the_moment.body);
}

/// What ends at noon and what begins at noon are never the same, so two windows next to each other show
/// nothing twice.
#[tokio::test]
async fn a_window_begins_with_its_first_moment_and_ends_before_its_last() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let (noon, one) = ("2026-08-20T12:00:00.000Z", "2026-08-20T13:00:00.000Z");
    let clinician = demo.signed_in_as("clinician");
    let at = async |moment: &str| {
        let said = json!({ "effectiveAt": moment });
        submission(&demo, testina, said).await.id
    };
    let (first, last) = (at(noon).await, at(one).await);
    let list = path::SUBMISSIONS;
    for (window, expected) in [
        (format!("from={noon}&to={one}"), vec![first]),
        (format!("from={noon}"), vec![first, last]),
        (format!("from={one}"), vec![last]),
        (format!("from=2026-08-20T00:00:00Z&to={noon}"), vec![]),
    ] {
        let page = clinician.get(&format!("{list}?{window}")).await;
        assert_eq!(listed(&page), expected, "{window}");
    }
}

#[tokio::test]
async fn a_form_is_begun_with_what_there_is_to_say() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let new = new_submission(&demo, testina).await;
    let before = Instant::now();
    let answer = clinician.post(path::SUBMISSIONS, &new).await;
    let begun: SubmissionAnswer = told(&answer, 201);
    says(&json!(begun), &new);
    assert_eq!(answer.header("location"), path::submission(begun.id));
    assert_eq!(begun.status, FormSubmissionStatus::InProgress);
    assert_eq!(begun.completed_by_type, FormCompletedByType::User);
    assert!((before..=Instant::now()).contains(&begun.effective_at));
    assert_eq!((begun.completed_at, begun.signed_at), (None, None));
    assert_eq!((begun.encounter_id, begun.signed_by_id), (None, None));
    let read = clinician.get(answer.header("location")).await;
    assert_eq!(read.body, answer.body);

    let entry = noted(&demo, "form.submission.created").await;
    let about = json!({
        "table": "FormSubmission",
        "id": begun.id,
        "chart": testina,
        "by": clinician.user.to_string(),
    });
    says(&entry, &about);
    let about = json!({ "formDefinitionId": new["formDefinitionId"], "status": "IN_PROGRESS" });
    says(&entry["noted"], &about);
    // What somebody answered is nobody's business who reads the audit trail.
    assert!(!entry.to_string().contains("painScore"));

    let said = json!({
        "encounterId": her_visit(&demo).await,
        "status": "COMPLETED",
        "completedByType": "USER",
        "completedByUserId": clinician.user,
        "completedAt": "2026-08-17T08:30:00.000Z",
        "effectiveAt": "2026-08-16T20:00:00.000Z",
    });
    let everything = with(new, said);
    let answer = clinician.post(path::SUBMISSIONS, &everything).await;
    says(&told(&answer, 201), &everything);
}

#[tokio::test]
async fn only_a_published_form_is_filled_in() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let new = new_submission(&demo, testina).await;
    for status in ["DRAFT", "RETIRED"] {
        let said = json!({ "key": status.to_lowercase(), "version": 3, "status": status });
        let id = form(&demo, said).await.id;
        let before = everything(&demo).await;
        let new = with(new.clone(), json!({ "formDefinitionId": id }));
        let answer = clinician.post(path::SUBMISSIONS, &new).await;
        let why = format!(
            "Version 3 of the form {} is {status}. A submission may only be recorded against a \
             PUBLISHED definition.",
            status.to_lowercase()
        );
        assert_eq!(refused(&answer, 409), why);
        assert!(everything(&demo).await == before);
    }
    let nothing = with(new, json!({ "formDefinitionId": Uuid::now_v7() }));
    let answer = clinician.post(path::SUBMISSIONS, &nothing).await;
    let why = "formDefinitionId: no such form definition in this organisation";
    assert_eq!(wrong(&answer), [why]);
}

/// Every answer belongs to a field, so a list of them says nothing.
#[tokio::test]
async fn answers_have_the_name_of_their_field() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let id = submission(&demo, testina, json!({})).await.id;
    let list = json!({ "values": [1, 2] });
    let new = with(new_submission(&demo, testina).await, list.clone());
    for answer in [
        clinician.post(path::SUBMISSIONS, &new).await,
        clinician.patch(&path::submission(id), &list).await,
    ] {
        let expected = "values: Invalid input: expected record, received array";
        assert_eq!(wrong(&answer), [expected]);
    }
}

#[tokio::test]
async fn a_form_says_who_finished_it_and_when() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let nobody = "completedByUserId: a staff-completed submission must name the user";
    let never = "completedAt: a completed submission must record when it was completed";
    // Nothing is looked up for a request that contradicts itself.
    let said = json!({
        "formDefinitionId": Uuid::now_v7(),
        "status": "COMPLETED",
        "completedByType": "USER",
    });
    let new = with(new_submission(&demo, testina).await, said);
    let answer = clinician.post(path::SUBMISSIONS, &new).await;
    assert_eq!(wrong(&answer), [nobody, never]);

    let id = submission(&demo, testina, json!({})).await.id;
    let by_the_staff = json!({ "completedByType": "USER" });
    for answer in [
        clinician.patch(&path::submission(id), &by_the_staff).await,
        clinician
            .post(&path::complete_submission(id), &by_the_staff)
            .await,
    ] {
        assert_eq!(wrong(&answer), [nobody]);
    }
}

#[tokio::test]
async fn a_form_can_be_changed_while_it_is_filled_in() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let begun = submission(&demo, testina, json!({})).await;
    let address = path::submission(begun.id);
    // The answers are replaced and not put next to those that were there.
    let answers = json!({ "values": { "smokingStatus": "266919005" } });
    let changed: SubmissionAnswer = told(&clinician.patch(&address, &answers).await, 200);
    says(&json!(changed), &answers);
    assert_eq!(changed.effective_at, begun.effective_at);

    let change = json!({
        "values": {},
        "encounterId": her_visit(&demo).await,
        "completedByType": "USER",
        "completedByUserId": clinician.user,
        "effectiveAt": "2026-08-16T20:00:00.000Z",
    });
    says(
        &told(&clinician.patch(&address, &change).await, 200),
        &change,
    );
    let entry = noted(&demo, "form.submission.updated").await;
    let fields: Vec<_> = change.as_object().unwrap().keys().collect();
    assert_eq!(entry["noted"], json!({ "fields": fields }));
    says(
        &entry,
        &json!({ "chart": testina, "visit": change["encounterId"] }),
    );

    for never in ["patientId", "formDefinitionId", "completedAt", "signedById"] {
        let answer = clinician
            .patch(&address, &with(answers.clone(), json!({ never: begun.id })))
            .await;
        let unknown = format!(": Unrecognized key: \"{never}\"");
        assert_eq!(wrong(&answer), [unknown]);
    }
    assert_eq!(
        wrong(&clinician.patch(&address, &json!({})).await),
        [": the patch must change at least one field"]
    );
}

/// Somebody stands by what is in a finished form. So nobody changes it without a trace.
#[tokio::test]
async fn the_answers_of_a_finished_form_are_not_changed_in_place() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    for status in ["COMPLETED", "SIGNED", "AMENDED", "ENTERED_IN_ERROR"] {
        let id = submission(&demo, testina, json!({ "status": status }))
            .await
            .id;
        let before = everything(&demo).await;
        let change = json!({ "values": { "painScore": 9 }, "completedByType": "PATIENT" });
        let answer = clinician.patch(&path::submission(id), &change).await;
        let why = format!("A {status} form submission is not edited in place. Amend it instead.");
        assert_eq!(refused(&answer, 409), why);
        let why = "values: only an IN_PROGRESS submission may be edited";
        assert_eq!(complaints(&answer), [why]);
        assert!(everything(&demo).await == before);

        // Which visit it belongs to is not what somebody answered.
        let visit = json!({ "encounterId": her_visit(&demo).await });
        let answer = clinician.patch(&path::submission(id), &visit).await;
        says(&told(&answer, 200), &visit);
    }
    // Not even together with the step that says that it should not be there.
    let id = submission(&demo, testina, json!({ "status": "SIGNED" }))
        .await
        .id;
    let change = json!({ "status": "ENTERED_IN_ERROR", "values": {} });
    let answer = clinician.patch(&path::submission(id), &change).await;
    let why = "A SIGNED form submission is not edited in place. Amend it instead.";
    assert_eq!(refused(&answer, 409), why);
}

/// Takes this step, whatever comes of it.
async fn step(demo: &Demo, id: Uuid, to: &str) -> Answered {
    let clinician = demo.signed_in_as("clinician");
    match to {
        "COMPLETED" => {
            let address = path::complete_submission(id);
            clinician.post(&address, &json!({})).await
        }
        "SIGNED" => {
            let address = path::sign_submission(id);
            clinician.post(&address, &json!({})).await
        }
        "AMENDED" => {
            let address = path::amend_submission(id);
            let answers = json!({ "values": { "painScore": 4 } });
            clinician.post(&address, &answers).await
        }
        _ => {
            let change = json!({ "status": to });
            clinician.patch(&path::submission(id), &change).await
        }
    }
}

#[tokio::test]
async fn every_step_leads_from_where_it_should_and_from_nowhere_else() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let mut taken = Vec::new();
    for (status, allowed) in [
        ("IN_PROGRESS", "COMPLETED, ENTERED_IN_ERROR"),
        ("COMPLETED", "ENTERED_IN_ERROR, SIGNED"),
        ("SIGNED", "AMENDED, ENTERED_IN_ERROR"),
        ("AMENDED", "AMENDED, ENTERED_IN_ERROR"),
        ("ENTERED_IN_ERROR", "nothing"),
    ] {
        for to in ["COMPLETED", "SIGNED", "AMENDED", "ENTERED_IN_ERROR"] {
            let id = submission(&demo, testina, json!({ "status": status }))
                .await
                .id;
            let answer = step(&demo, id, to).await;
            let kept: FormSubmission = row(&demo, id).await;
            if allowed.split(", ").any(|state| state == to) {
                says(&told(&answer, 200), &json!({ "status": to }));
                assert_eq!(json!(kept.status), to);
                taken.push((status, to));
                continue;
            }
            let why = format!(
                "A form submission in {status} cannot move to {to}. It can move to: {allowed}."
            );
            assert_eq!(refused(&answer, 409), why);
            let expected = format!("status: expected one of {allowed}");
            assert_eq!(complaints(&answer), [expected]);
            assert_eq!(json!(kept.status), status);
            assert_eq!(kept.values, json!({ "painScore": 3 }));
        }
    }
    assert_eq!(taken.len(), 8, "{taken:?}");
}

#[tokio::test]
async fn every_step_writes_down_when_and_by_whom() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let begun = submission(&demo, testina, json!({})).await;
    let id = begun.id;
    let before = Instant::now();
    let is_now = |at: Option<Instant>| (before..=Instant::now()).contains(&at.unwrap());

    let completion = json!({ "completedByType": "USER", "completedByUserId": clinician.user });
    let address = path::complete_submission(id);
    let answer = clinician.post(&address, &completion).await;
    let completed: SubmissionAnswer = told(&answer, 200);
    says(&json!(completed), &completion);
    assert!(is_now(completed.completed_at));
    let entry = noted(&demo, "form.submission.updated").await;
    let expected = json!({ "statusFrom": "IN_PROGRESS", "statusTo": "COMPLETED" });
    says(&entry["noted"], &expected);

    let address = path::sign_submission(id);
    let signed: SubmissionAnswer = told(&clinician.post(&address, &json!({})).await, 200);
    assert_eq!(signed.signed_by_id, Some(clinician.user));
    assert!(is_now(signed.signed_at));
    assert_eq!(signed.completed_at, completed.completed_at);

    let address = path::amend_submission(id);
    let answers = json!({ "values": { "painScore": 4 } });
    let amended: SubmissionAnswer = told(&clinician.post(&address, &answers).await, 200);
    says(&json!(amended), &answers);
    // It is still the form that somebody signed, and the answers are about the same moment.
    assert_eq!(amended.signed_at, signed.signed_at);
    assert_eq!(amended.signed_by_id, signed.signed_by_id);
    assert_eq!(amended.effective_at, begun.effective_at);
    let again = json!({ "values": {}, "effectiveAt": "2026-08-16T20:00:00.000Z" });
    says(&told(&clinician.post(&address, &again).await, 200), &again);
}

#[tokio::test]
async fn somebody_can_say_when_it_was() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let said = json!({ "completedByType": "PATIENT" });
    let id = submission(&demo, testina, said.clone()).await.id;
    let completion = json!({ "completedAt": "2026-08-17T08:30:00.000Z" });
    let address = path::complete_submission(id);
    let completed: Value = told(&clinician.post(&address, &completion).await, 200);
    says(&completed, &completion);
    // Who filled it in stays as it was, unless somebody says so.
    says(&completed, &said);
    let signature = json!({ "signedAt": "2026-08-17T09:00:00.000Z" });
    let address = path::sign_submission(id);
    says(
        &told(&clinician.post(&address, &signature).await, 200),
        &signature,
    );
    // Nobody can sign with the name of somebody else.
    let forged = json!({ "signedById": Uuid::now_v7() });
    let answer = clinician.post(&address, &forged).await;
    assert_eq!(wrong(&answer), [": Unrecognized key: \"signedById\""]);
}

#[tokio::test]
async fn patients_sign_what_they_filled_in_and_a_program_signs_nothing() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let portal = in_the_portal(&demo, testina);
    let said = json!({ "completedByType": "PATIENT" });
    let new = with(new_submission(&demo, testina).await, said);
    let begun: SubmissionAnswer = told(&portal.post(path::SUBMISSIONS, &new).await, 201);
    let address = path::complete_submission(begun.id);
    told::<SubmissionAnswer>(&portal.post(&address, &json!({})).await, 200);
    let address = path::sign_submission(begun.id);
    let signed: SubmissionAnswer = told(&portal.post(&address, &json!({})).await, 200);
    assert_eq!(signed.signed_by_id, Some(testina));

    let id = submission(&demo, testina, json!({ "status": "COMPLETED" }))
        .await
        .id;
    let address = path::sign_submission(id);
    let answer = program(&demo).post(&address, &json!({})).await;
    let why = "This has to be done by a member of staff.";
    assert_eq!(refused(&answer, 403), why);
    let kept: FormSubmission = row(&demo, id).await;
    assert_eq!(kept.status, FormSubmissionStatus::Completed);
}

/// Nobody in the practice goes through every form to see whether somebody has sent one in.
#[tokio::test]
async fn what_a_patient_sends_in_waits_in_the_inbox_of_the_practice() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let portal = in_the_portal(&demo, testina);
    let clinician = demo.signed_in_as("clinician");
    let before = rows::<Task>(&demo).await;
    let sheet = form(&demo, json!({ "status": "PUBLISHED" })).await;
    let new = json!({ "formDefinitionId": sheet.id });
    let new = with(new_submission(&demo, testina).await, new);
    let begun: SubmissionAnswer = told(&portal.post(path::SUBMISSIONS, &new).await, 201);
    let answers = json!({ "values": { "hours": 6 } });
    let address = path::submission(begun.id);
    told::<SubmissionAnswer>(&portal.patch(&address, &answers).await, 200);
    // They are still at it.
    assert_eq!(rows::<Task>(&demo).await, before);

    let finish = path::complete_submission(begun.id);
    told::<SubmissionAnswer>(&portal.post(&finish, &json!({})).await, 200);
    let about = Filter::default().is("subjectId", begun.id);
    let [item] = &demo.rows::<Task>(&about).await.unwrap()[..] else {
        panic!("there is not one item");
    };
    assert_eq!(item.r#type, TaskType::General);
    assert_eq!(item.subject_type.as_deref(), Some("FormSubmission"));
    assert_eq!(item.patient_id, Some(testina));
    // It says which form it was. What is in it is there for whoever may read forms.
    assert_eq!((&*item.title, &item.description), ("Sleep diary", &None));
    let whose = (item.assignee_type, item.assignee_team_key.as_deref());
    assert_eq!(whose, (TaskAssigneeType::Team, Some("nursing")));
    assert_eq!((item.assigned_by_id, item.due_at), (None, None));
    let entry = noted(&demo, "task.created").await;
    let expected = json!({ "table": "Task", "id": item.id, "chart": testina });
    says(&entry, &expected);

    // It was sent once, whatever else happens to it.
    let waiting = rows::<Task>(&demo).await;
    refused(&portal.post(&finish, &json!({})).await, 409);
    let sign = path::sign_submission(begun.id);
    told::<SubmissionAnswer>(&portal.post(&sign, &json!({})).await, 200);
    // What the staff finish they have in front of them, also when they do it for somebody.
    let theirs = submission(&demo, testina, json!({})).await.id;
    let by_the_patient = json!({ "completedByType": "PATIENT" });
    let finish = path::complete_submission(theirs);
    told::<SubmissionAnswer>(&clinician.post(&finish, &by_the_patient).await, 200);
    assert_eq!(rows::<Task>(&demo).await, waiting);
}

/// Patients and staff write answers with the same permission. What else there is to say about a form is for the staff.
#[tokio::test]
async fn a_patient_answers_the_forms_of_the_portal_and_does_nothing_else_with_a_form() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let portal = in_the_portal(&demo, testina);
    let why =
        "Patients answer the forms of the portal. Everything else about a form is for the staff.";
    let said = json!({ "bindTo": "PATIENT", "status": "PUBLISHED" });
    let of_the_chart = form(&demo, said).await.id;
    let (nurse, visit) = (Uuid::now_v7(), her_visit(&demo).await);
    let then = "2026-08-01T09:00:00.000Z";
    let new = new_submission(&demo, testina).await;

    // It is not the staff who does this, whatever is left out, and it can be about another day.
    for (said, by) in [
        (json!({}), FormCompletedByType::Patient),
        (
            json!({ "status": "IN_PROGRESS", "completedByType": "PATIENT", "effectiveAt": then }),
            FormCompletedByType::Patient,
        ),
        (
            json!({ "completedByType": "RELATED_PERSON" }),
            FormCompletedByType::RelatedPerson,
        ),
    ] {
        let begun = portal
            .post(path::SUBMISSIONS, &with(new.clone(), said))
            .await;
        let begun: SubmissionAnswer = told(&begun, 201);
        assert_eq!(begun.completed_by_type, by);
        // They were shown one form, and it is looked at twice.
        let read = noted(&demo, "phi.read").await;
        says(&read["noted"], &json!({ "targetCount": 1 }));
    }
    let elsewhere = json!({ "status": "COMPLETED", "completedAt": then });
    for said in [
        json!({ "formDefinitionId": of_the_chart }),
        json!({ "encounterId": visit }),
        json!({ "completedByType": "SYSTEM" }),
        json!({ "completedByType": "USER", "completedByUserId": nurse }),
        json!({ "completedByUserId": nurse }),
        json!({ "completedAt": then }),
        json!({ "status": "SIGNED" }),
        elsewhere,
    ] {
        let answer = portal
            .post(path::SUBMISSIONS, &with(new.clone(), said.clone()))
            .await;
        assert_eq!(refused(&answer, 403), why, "{said}");
    }

    let hers = submission(&demo, testina, json!({})).await.id;
    let of_the_staff = json!({ "formDefinitionId": of_the_chart });
    let of_the_staff = submission(&demo, testina, of_the_staff).await.id;
    let answers = json!({ "values": { "painScore": 9 }, "effectiveAt": then });
    for (id, change) in [
        (of_the_staff, answers.clone()),
        (hers, json!({ "status": "ENTERED_IN_ERROR" })),
        (hers, json!({ "encounterId": visit })),
        (hers, json!({ "completedByUserId": nurse })),
    ] {
        let answer = portal.patch(&path::submission(id), &change).await;
        assert_eq!(refused(&answer, 403), why, "{change}");
    }
    let changed = portal.patch(&path::submission(hers), &answers).await;
    says(&told(&changed, 200), &answers);

    for (id, completion) in [
        (of_the_staff, json!({})),
        (hers, json!({ "completedAt": then })),
        (
            hers,
            json!({ "completedByType": "USER", "completedByUserId": nurse }),
        ),
        (hers, json!({ "completedByUserId": nurse })),
    ] {
        let address = path::complete_submission(id);
        let answer = portal.post(&address, &completion).await;
        assert_eq!(refused(&answer, 403), why, "{completion}");
    }
    let address = path::complete_submission(hers);
    let completed: SubmissionAnswer = told(&portal.post(&address, &json!({})).await, 200);
    assert_eq!(completed.completed_by_type, FormCompletedByType::Patient);

    // She signs what she has filled in, and not what a clinician has.
    let by_a_clinician = json!({ "status": "COMPLETED" });
    let by_a_clinician = submission(&demo, testina, by_a_clinician).await.id;
    let by_a_device = json!({ "status": "COMPLETED", "completedByType": "SYSTEM" });
    let by_a_device = submission(&demo, testina, by_a_device).await.id;
    for (id, signature) in [
        (by_a_clinician, json!({})),
        (by_a_device, json!({})),
        (hers, json!({ "signedAt": then })),
    ] {
        let answer = portal.post(&path::sign_submission(id), &signature).await;
        assert_eq!(refused(&answer, 403), why, "{signature}");
    }
    let signed = portal.post(&path::sign_submission(hers), &json!({})).await;
    told::<SubmissionAnswer>(&signed, 200);
    let amended = portal
        .post(&path::amend_submission(hers), &json!({ "values": {} }))
        .await;
    assert_eq!(refused(&amended, 403), why);
    // Each time it is written down that somebody has tried.
    assert_eq!(
        entries(&demo, "authorisation.denied").await.len(),
        8 + 4 + 4 + 3 + 1
    );

    // The staff write down for patients what they say, on every kind of form.
    let clinician = demo.signed_in_as("clinician");
    let taken_down = json!({
        "formDefinitionId": of_the_chart, "encounterId": visit, "completedByType": "RELATED_PERSON",
        "completedAt": then, "status": "COMPLETED",
    });
    let answer = clinician
        .post(path::SUBMISSIONS, &with(new, taken_down.clone()))
        .await;
    says(&told(&answer, 201), &taken_down);
}

/// Whoever signs for a child has the chart of the child open, and is not the child.
#[tokio::test]
async fn a_signature_is_of_whoever_is_asking_and_not_of_the_chart_that_is_open() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let finished = async || {
        let said = json!({ "status": "COMPLETED", "completedByType": "PATIENT" });
        submission(&demo, testina, said).await.id
    };
    let parent = Uuid::now_v7().to_string();
    let address = path::sign_submission(finished().await);
    let answer = acting_for(&demo, &parent, testina)
        .post(&address, &json!({}))
        .await;
    says(&told(&answer, 200), &json!({ "signedById": parent }));
    let entry = noted(&demo, "form.submission.updated").await;
    says(&entry, &json!({ "by": parent, "chart": testina }));

    // Whoever has no identifier cannot be named, and nothing is signed without a name.
    let id = finished().await;
    let answer = acting_for(&demo, "a parent", testina)
        .post(&path::sign_submission(id), &json!({}))
        .await;
    let why = "This has to be done by a member of staff.";
    assert_eq!(refused(&answer, 403), why);
    let kept: FormSubmission = row(&demo, id).await;
    assert_eq!(kept.status, FormSubmissionStatus::Completed);
}

/// Whoever is second waits for the first, and then finds that there is nothing left to sign.
#[tokio::test]
async fn at_the_same_moment_a_form_is_signed_once() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let (clinician, portal) = (
        demo.signed_in_as("clinician"),
        in_the_portal(&demo, testina),
    );
    let said = json!({ "status": "COMPLETED", "completedByType": "PATIENT" });
    let id = submission(&demo, testina, said).await.id;
    let (address, nothing) = (path::sign_submission(id), json!({}));
    let (one, other) = tokio::join!(
        clinician.post(&address, &nothing),
        portal.post(&address, &nothing)
    );
    let (signer, late) = if one.status == 200 {
        (clinician.user, other)
    } else {
        assert_eq!(other.status, 200, "{one}\n{other}");
        (testina, one)
    };
    let why = "A form submission in SIGNED cannot move to SIGNED. It can move to: AMENDED, \
               ENTERED_IN_ERROR.";
    assert_eq!(refused(&late, 409), why);
    let kept: FormSubmission = row(&demo, id).await;
    assert_eq!(kept.signed_by_id, Some(signer));
}

#[tokio::test]
async fn a_form_that_is_not_there_is_found_by_nobody() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let nobody = Uuid::now_v7();
    let answers = json!({ "values": {} });
    for answer in [
        clinician.get(&path::submission(nobody)).await,
        clinician.patch(&path::submission(nobody), &answers).await,
        step(&demo, nobody, "COMPLETED").await,
        step(&demo, nobody, "SIGNED").await,
        step(&demo, nobody, "AMENDED").await,
    ] {
        assert_eq!(refused(&answer, 404), "No such form submission.");
    }
}

/// What was filled in keeps the version it was filled in on, also when nobody is offered that one any
/// more.
#[tokio::test]
async fn a_form_that_was_begun_can_be_finished_after_its_version_was_retired() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let id = submission(&demo, testina, json!({})).await.id;
    let form = intake(&demo).await;
    let answer = clinician
        .post(&path::retire_definition(form), &json!({}))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let completed: SubmissionAnswer = told(&step(&demo, id, "COMPLETED").await, 200);
    assert_eq!(completed.form_definition_id, form);
}
