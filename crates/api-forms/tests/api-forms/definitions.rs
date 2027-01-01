//! Drawing up a form, publishing a version of it and retiring it.

use openrunic_api_core::{
    Page,
    testing::{Answered, Demo, Person},
};
use openrunic_api_forms::{definitions::DefinitionAnswer, path, submissions::SubmissionAnswer};
use openrunic_database::tables::forms::{FormDefinition, FormStatus};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    complaints, confined_to, entries, everything, finds, form, in_the_portal, listed, new_form,
    noted, only_at, practice, program, refused, row, rows, says, sorts, submission, testina, text,
    told, with, wrong,
};

/// The least that has to be said to publish this form.
fn publication(id: Uuid) -> Value {
    json!({ "formDefinitionId": id, "compiled": {} })
}

#[tokio::test]
async fn a_list_is_narrowed_and_sorted_by_everything_it_offers() {
    let demo = practice().await;
    for (key, version, status, bind_to) in [
        ("sleep-diary", 3, "DRAFT", "ENCOUNTER"),
        ("consent", 2, "PUBLISHED", "PATIENT"),
        ("sleep-diary", 1, "RETIRED", "PORTAL"),
        ("sleep-diary", 2, "PUBLISHED", "PORTAL"),
    ] {
        let said = json!({ "key": key, "version": version, "status": status, "bindTo": bind_to });
        form(&demo, said).await;
    }
    let rows = rows::<FormDefinition>(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let list = path::DEFINITIONS;
    for (column, value) in [
        ("key", "sleep-diary"),
        ("status", "PUBLISHED"),
        ("bindTo", "PORTAL"),
    ] {
        let question = format!("{list}?{column}={value}");
        finds(&clinician, &question, &rows, |row| row[column] == value).await;
    }
    let all = format!("{list}?key=sleep-diary&status=PUBLISHED&bindTo=PORTAL");
    let is_it = |row: &Value| row["key"] == "sleep-diary" && row["version"] == 2;
    finds(&clinician, &all, &rows, is_it).await;

    let version = |row: &Value| row["version"].as_i64().unwrap();
    let key = |row: &Value| (text("key")(row), version(row));
    sorts(&clinician, list, "key", &rows, key).await;
    sorts(&clinician, list, "version", &rows, version).await;
    sorts(&clinician, list, "createdAt", &rows, text("createdAt")).await;
    let by_key = clinician.get(&format!("{list}?sort=key")).await;
    assert_eq!(clinician.get(list).await.body, by_key.body);

    let second = clinician.get(&format!("{list}?page=2&pageSize=2")).await;
    let second: Page<DefinitionAnswer> = told(&second, 200);
    assert_eq!((second.len(), second.page.total), (2, 5));
}

/// The database only promises that these columns hold JSON.
#[tokio::test]
async fn a_form_that_was_kept_in_another_way_does_not_break_the_list() {
    let demo = practice().await;
    let odd = json!({ "definition": [], "compiled": "elsewhere", "promotionManifest": 3 });
    let id = form(&demo, odd).await.id;
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&path::definition(id)).await;
    let form: DefinitionAnswer = told(&answer, 200);
    assert!(form.definition.is_empty());
    assert_eq!((form.compiled, form.promotion_manifest), (None, None));
}

#[tokio::test]
async fn a_form_is_recorded_as_it_was_sent() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.post(path::DEFINITIONS, &new_form()).await;
    let form: DefinitionAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::definition(form.id));
    assert_eq!(form.status, FormStatus::Draft);
    assert_eq!((form.description, form.compiled), (None, None));
    assert_eq!((form.published_at, form.published_by_id), (None, None));
    let read = clinician.get(answer.header("location")).await;
    assert_eq!(read.body, answer.body);

    let everything = with(
        new_form(),
        json!({
            "key": "sleep-diary",
            "version": 7,
            "status": "RETIRED",
            "description": "How somebody slept.",
            "compiled": { "generator": "test" },
            "promotionManifest": {
                "definitionKey": "sleep-diary",
                "definitionVersion": 7,
                "fields": [{
                    "fieldKey": "hours",
                    "type": "quantity",
                    "codeSystem": "http://loinc.org",
                    "unit": "h",
                    "repeating": false,
                }],
            },
        }),
    );
    let answer = clinician.post(path::DEFINITIONS, &everything).await;
    let form: Value = told(&answer, 201);
    says(&form, &everything);
    let entry = noted(&demo, "form.definition.created").await;
    let about = json!({
        "table": "FormDefinition",
        "id": form["id"],
        "chart": null,
        "by": clinician.user.to_string(),
    });
    says(&entry, &about);
    let about = json!({ "key": "sleep-diary", "version": 7, "status": "RETIRED" });
    says(&entry["noted"], &about);
}

#[tokio::test]
async fn a_form_has_a_name_that_can_be_an_address_and_a_version_that_is_a_number() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let broken = json!({ "key": "Sleep Diary", "version": 0, "title": "" });
    let answer = clinician
        .post(path::DEFINITIONS, &with(new_form(), broken))
        .await;
    let wrong = wrong(&answer);
    let fields: Vec<_> = wrong
        .iter()
        .map(|issue| issue.split_once(": ").unwrap().0)
        .collect();
    assert_eq!(fields, ["key", "version", "title"], "{wrong:?}");

    let largest = i64::from(i32::MAX);
    for (version, status) in [(largest, 201), (largest + 1, 422)] {
        let new = with(new_form(), json!({ "version": version }));
        let answer = clinician.post(path::DEFINITIONS, &new).await;
        assert_eq!(answer.status, status, "{answer}");
    }
}

#[tokio::test]
async fn a_manifest_names_every_field_once_and_every_quantity_with_its_unit() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let manifest = |fields: Value| json!({ "definitionKey": "sleep-diary", "definitionVersion": 1, "fields": fields });
    let twice = manifest(json!([
        { "fieldKey": "hours", "type": "number" },
        { "fieldKey": "weight", "type": "quantity" },
        { "fieldKey": "hours", "type": "text" },
    ]));
    let expected = [
        "promotionManifest.fields.1.unit: a promoted quantity field must declare a default unit",
        "promotionManifest.fields: a field may appear in the promotion manifest only once",
    ];
    let new = with(new_form(), json!({ "promotionManifest": twice }));
    let answer = clinician.post(path::DEFINITIONS, &new).await;
    assert_eq!(wrong(&answer), expected);

    let draft = form(&demo, json!({})).await.id;
    let publication = with(publication(draft), json!({ "promotionManifest": twice }));
    let answer = clinician
        .post(&path::publish_definition(draft), &publication)
        .await;
    assert_eq!(wrong(&answer), expected);

    let one_of = json!([{ "fieldKey": "weight", "type": "quantity", "unit": "kg" }]);
    let new = with(new_form(), json!({ "promotionManifest": manifest(one_of) }));
    let answer = clinician.post(path::DEFINITIONS, &new).await;
    told::<DefinitionAnswer>(&answer, 201);
}

#[tokio::test]
async fn a_version_of_a_form_is_there_once() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let new = with(new_form(), json!({ "key": "sleep-diary" }));
    told::<DefinitionAnswer>(&clinician.post(path::DEFINITIONS, &new).await, 201);
    let again = clinician.post(path::DEFINITIONS, &new).await;
    let taken = "Version 1 of the form sleep-diary already exists.";
    assert_eq!(refused(&again, 409), taken);
    let next = with(new, json!({ "version": 2 }));
    told::<DefinitionAnswer>(&clinician.post(path::DEFINITIONS, &next).await, 201);

    // A draft cannot take the name of another form either.
    let other = form(&demo, json!({})).await.id;
    let renamed = json!({ "key": "sleep-diary" });
    let answer = clinician.patch(&path::definition(other), &renamed).await;
    assert_eq!(refused(&answer, 409), taken);
}

#[tokio::test]
async fn everything_about_a_draft_can_be_changed() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let draft = form(&demo, json!({ "description": "Nights." })).await;
    let address = path::definition(draft.id);
    let title = json!({ "title": "Nights" });
    let form: DefinitionAnswer = told(&clinician.patch(&address, &title).await, 200);
    assert_eq!((form.title.as_str(), &form.key), ("Nights", &draft.key));
    assert_eq!(form.description.as_deref(), Some("Nights."));
    assert!(form.updated_at >= draft.updated_at);

    let change = json!({
        "key": "nights",
        "title": "Nights and naps",
        "description": "How somebody slept.",
        "bindTo": "REFERRAL",
        "definition": { "fields": [{ "key": "naps", "type": "boolean", "label": "Naps?" }] },
    });
    let form: Value = told(&clinician.patch(&address, &change).await, 200);
    says(&form, &change);
    let entry = noted(&demo, "form.definition.updated").await;
    let fields = ["key", "title", "description", "bindTo", "definition"];
    assert_eq!(entry["noted"], json!({ "fields": fields }));

    for never in ["status", "version", "publishedAt", "compiled"] {
        let answer = clinician
            .patch(&address, &with(change.clone(), json!({ never: 1 })))
            .await;
        let unknown = format!(": Unrecognized key: \"{never}\"");
        assert_eq!(wrong(&answer), [unknown]);
    }
    assert_eq!(
        wrong(&clinician.patch(&address, &json!({})).await),
        [": the patch must change at least one field"]
    );
}

/// A change replaces every question, so the second of two people would throw away what the first has added.
#[tokio::test]
async fn whoever_has_read_an_older_draft_does_not_write_over_the_newer_one() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let draft = form(&demo, json!({ "status": "DRAFT" })).await;
    let seen = |at: Instant| format!("{}?unchangedSince={at}", path::definition(draft.id));
    let named = |title: &str| json!({ "title": title });

    let first = admin.patch(&seen(draft.updated_at), &named("Nights")).await;
    let first: DefinitionAnswer = told(&first, 200);
    let second = admin.patch(&seen(draft.updated_at), &named("Days")).await;
    assert_eq!(
        refused(&second, 409),
        "Somebody has changed this form since it was read. Read it again first."
    );
    assert_eq!(row::<FormDefinition>(&demo, draft.id).await.title, "Nights");

    let third = admin.patch(&seen(first.updated_at), &named("Days")).await;
    assert_eq!(told::<DefinitionAnswer>(&third, 200).title, "Days");
}

/// Nobody can take a publication back, so it is of the questions that somebody has read.
#[tokio::test]
async fn whoever_has_read_an_older_draft_does_not_publish_the_newer_one() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let draft = form(&demo, json!({})).await;
    let title = json!({ "title": "Nights" });
    let changed = admin.patch(&path::definition(draft.id), &title).await;
    let changed: DefinitionAnswer = told(&changed, 200);
    let publish = async |seen: Instant| {
        let address = path::publish_definition(draft.id);
        let address = format!("{address}?unchangedSince={seen}");
        admin.post(&address, &publication(draft.id)).await
    };
    let why = "Somebody has changed this form since it was read. Read it again first.";
    assert_eq!(refused(&publish(draft.updated_at).await, 409), why);
    let kept: FormDefinition = row(&demo, draft.id).await;
    assert_eq!(kept.status, FormStatus::Draft);
    told::<DefinitionAnswer>(&publish(changed.updated_at).await, 200);
}

/// Whoever filled in a version has to find the questions they answered, for as long as the answers are
/// there.
#[tokio::test]
async fn what_somebody_could_have_answered_never_changes_again() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    for status in ["PUBLISHED", "RETIRED"] {
        let id = form(&demo, json!({ "status": status })).await.id;
        let address = path::definition(id);
        let before = everything(&demo).await;
        let change = json!({
            "title": "Nights",
            "definition": {},
            "bindTo": "PATIENT",
            "key": "nights",
        });
        let answer = clinician.patch(&address, &change).await;
        let why = format!(
            "A {status} form definition is frozen. Publish a new version instead of changing key, \
             bindTo, definition."
        );
        assert_eq!(refused(&answer, 409), why);
        let frozen = ["key", "bindTo", "definition"];
        let frozen = frozen.map(|name| format!("{name}: frozen once the version is published"));
        assert_eq!(complaints(&answer), frozen);
        for name in ["key", "bindTo", "definition"] {
            let answer = clinician
                .patch(&address, &json!({ name: change[name] }))
                .await;
            let why = format!(
                "A {status} form definition is frozen. Publish a new version instead of changing \
                 {name}."
            );
            assert_eq!(refused(&answer, 409), why);
        }
        assert!(everything(&demo).await == before);

        // What it is called on the page is not what was answered.
        let words = json!({ "title": "Nights", "description": "How somebody slept." });
        says(&told(&clinician.patch(&address, &words).await, 200), &words);
    }
}

#[tokio::test]
async fn publishing_and_retiring_write_down_when_and_by_whom() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let draft = form(&demo, json!({})).await.id;
    let manifest = json!({
        "definitionKey": "sleep-diary",
        "definitionVersion": 1,
        "fields": [{ "fieldKey": "hours", "type": "number", "repeating": false }],
    });
    let said = json!({ "compiled": { "generator": "test" }, "promotionManifest": manifest });
    let before = Instant::now();
    let answer = clinician
        .post(
            &path::publish_definition(draft),
            &with(publication(draft), said.clone()),
        )
        .await;
    let form: DefinitionAnswer = told(&answer, 200);
    assert_eq!(form.status, FormStatus::Published);
    assert_eq!(form.published_by_id, Some(clinician.user));
    let published_at = form.published_at.unwrap();
    assert!((before..=Instant::now()).contains(&published_at));
    says(&json!(form), &said);
    let entry = noted(&demo, "form.definition.updated").await;
    let expected = json!({
        "fields": ["status", "compiled", "promotionManifest", "publishedAt", "publishedById"],
        "statusFrom": "DRAFT",
        "statusTo": "PUBLISHED",
    });
    assert_eq!(entry["noted"], expected);

    let answer = clinician
        .post(&path::retire_definition(draft), &json!({}))
        .await;
    let form: DefinitionAnswer = told(&answer, 200);
    assert_eq!(form.status, FormStatus::Retired);
    assert_eq!(form.published_at, Some(published_at));
    assert!(form.retired_at.unwrap() >= published_at);
    let entry = noted(&demo, "form.definition.updated").await;
    let expected = json!({
        "fields": ["status", "retiredAt"],
        "statusFrom": "PUBLISHED",
        "statusTo": "RETIRED",
    });
    assert_eq!(entry["noted"], expected);
}

#[tokio::test]
async fn somebody_can_say_when_it_was() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let id = form(&demo, json!({})).await.id;
    let (then, later) = ("2026-01-02T03:04:05.678Z", "2026-02-03T04:05:06.789Z");
    let publication = with(publication(id), json!({ "publishedAt": then }));
    let answer = clinician
        .post(&path::publish_definition(id), &publication)
        .await;
    says(&told(&answer, 200), &json!({ "publishedAt": then }));
    let answer = clinician
        .post(&path::retire_definition(id), &json!({ "retiredAt": later }))
        .await;
    let both = json!({ "publishedAt": then, "retiredAt": later });
    says(&told(&answer, 200), &both);
}

/// Makes sure that one of the two came first and that the other one was told so.
#[track_caller]
fn came_first(one: &Answered, other: &Answered, status: u16) {
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [status, 409], "{one}\n{other}");
}

#[tokio::test]
async fn at_the_same_moment_a_version_is_recorded_once_and_published_once() {
    let demo = practice().await;
    let (clinician, admin) = (demo.signed_in_as("clinician"), demo.signed_in_as("admin"));
    let (list, new) = (path::DEFINITIONS, new_form());
    let (one, other) = tokio::join!(clinician.post(list, &new), admin.post(list, &new));
    came_first(&one, &other, 201);

    let id = form(&demo, json!({})).await.id;
    let (address, publication) = (path::publish_definition(id), publication(id));
    let (one, other) = tokio::join!(
        clinician.post(&address, &publication),
        admin.post(&address, &publication)
    );
    came_first(&one, &other, 200);
    let publisher = if one.status == 200 {
        clinician.user
    } else {
        admin.user
    };
    let kept: FormDefinition = row(&demo, id).await;
    assert_eq!(kept.published_by_id, Some(publisher));
}

/// Otherwise a form could be changed after somebody looked at it and before it is published, and from then
/// on nobody could change it any more.
#[tokio::test]
async fn at_the_same_moment_a_form_is_changed_or_published_and_not_both() {
    let demo = practice().await;
    let (clinician, admin) = (demo.signed_in_as("clinician"), demo.signed_in_as("admin"));
    let id = form(&demo, json!({})).await.id;
    let (address, publication) = (path::publish_definition(id), publication(id));
    let (draft, broken) = (
        path::definition(id),
        json!({ "definition": { "fields": ["?"] } }),
    );
    let (published, changed) = tokio::join!(
        clinician.post(&address, &publication),
        admin.patch(&draft, &broken)
    );
    let statuses = (published.status, changed.status);
    assert!(
        matches!(statuses, (200, 409) | (422, 200)),
        "{published}\n{changed}"
    );
}

/// Nobody has to write down twice which answers are to be found again.
#[tokio::test]
async fn a_form_says_itself_which_answers_are_indexed() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let fields = json!([
        { "key": "hours", "type": "number", "label": "Hours", "promote": { "graphable": true } },
        { "key": "dreams", "type": "longText", "label": "Dreams" },
        { "key": "naps", "type": "repeatingGroup", "label": "Naps", "fields": [
            { "key": "nap", "type": "shortText", "label": "When?", "promote": { "searchable": true } },
        ] },
    ]);
    let said = json!({ "key": "sleep-diary", "version": 4, "definition": { "fields": fields } });
    let id = form(&demo, said).await.id;
    let answer = clinician
        .post(&path::publish_definition(id), &publication(id))
        .await;
    let expected = json!({
        "definitionKey": "sleep-diary",
        "definitionVersion": 4,
        "fields": [
            { "fieldKey": "hours", "type": "number" },
            { "fieldKey": "nap", "type": "text", "repeating": true },
        ],
    });
    let form: Value = told(&answer, 200);
    assert_eq!(form["promotionManifest"], expected);
}

/// Publishes this and says where it goes wrong. Nothing about the form is different afterwards.
async fn mistakes(demo: &Demo, definition: Value) -> Vec<String> {
    let id = form(demo, json!({ "definition": definition })).await.id;
    let clinician = demo.signed_in_as("clinician");
    let before = everything(demo).await;
    let answer = clinician
        .post(&path::publish_definition(id), &publication(id))
        .await;
    assert_eq!(refused(&answer, 422), "The form does not compile.");
    assert!(everything(demo).await == before);
    wrong(&answer)
}

#[tokio::test]
async fn a_form_that_does_not_compile_is_not_published() {
    let demo = practice().await;
    let hours = json!({ "key": "hours", "type": "number", "label": "Hours of sleep" });
    let when = json!({
        "kind": "compare", "field": "dreams", "operator": "equals", "value": true,
    });
    let fields = json!([
        hours,
        { "key": "naps", "type": "repeatingGroup", "label": "Naps", "fields": [
            hours,
            { "key": "nap?", "type": "shortText", "label": "When?" },
        ] },
        { "key": "bed", "type": "singleSelect", "label": "Which bed?", "options": [],
          "conditions": [{ "effect": "show", "when": when }] },
    ]);
    let expected = [
        "definition.fields.1.fields.0: Field keys must be unique across the whole definition, groups \
         included.",
        "definition.fields.1.fields.1: A field key must start with a letter and contain only letters, \
         digits and underscores, up to 64 characters.",
        "definition.fields.2: A select with no options is a question nobody can answer.",
        "definition.fields.2: The condition reads a field this definition does not declare.",
    ];
    assert_eq!(mistakes(&demo, json!({ "fields": fields })).await, expected);
}

/// The same key can be there any number of times, and also where nobody looks for it: a group in a group is
/// a mistake itself, and nothing is said about what is in it.
#[tokio::test]
async fn a_mistake_is_said_of_the_field_that_has_it() {
    let demo = practice().await;
    let bed = json!({ "key": "bed", "type": "singleSelect", "label": "Which bed?", "options": [] });
    let nights = json!({ "key": "bed", "type": "scale", "label": "Nights", "min": 7, "max": 1 });
    let fields = json!([
        { "key": "naps", "type": "repeatingGroup", "label": "Naps", "fields": [
            { "key": "places", "type": "repeatingGroup", "label": "Places", "fields": [bed] },
        ] },
        bed,
        nights,
        bed,
    ]);
    let (none, taken) = (
        "A select with no options is a question nobody can answer.",
        "Field keys must be unique across the whole definition, groups included.",
    );
    let expected = [
        "definition.fields.0.fields.0: A repeating group may not contain another one; repeatIndex would \
         have to become a path."
            .to_owned(),
        format!("definition.fields.1: {none}"),
        format!("definition.fields.2: {taken}"),
        "definition.fields.2: A scale needs min < max, otherwise it has no positions.".to_owned(),
        format!("definition.fields.3: {taken}"),
        format!("definition.fields.3: {none}"),
    ];
    assert_eq!(mistakes(&demo, json!({ "fields": fields })).await, expected);
}

#[tokio::test]
async fn everything_that_is_no_field_is_named_at_once() {
    let demo = practice().await;
    let fields = json!([
        { "key": "hours", "type": "number", "label": "Hours of sleep" },
        { "key": "dreams", "type": "crystalBall", "label": "Dreams" },
        { "key": "naps", "type": "repeatingGroup", "label": "Naps", "fields": [
            { "key": "nap", "type": "shortText" },
            { "key": "where", "type": "shortText", "label": "Where?" },
        ] },
        { "key": "beds", "type": "repeatingGroup", "fields": [{ "key": "bed", "type": "couch" }] },
        "a question",
    ]);
    let found = mistakes(&demo, json!({ "fields": fields })).await;
    let places: Vec<_> = found
        .iter()
        .map(|issue| issue.split_once(": ").unwrap().0)
        .collect();
    let expected = [
        "definition.fields.1",
        "definition.fields.2.fields.0",
        "definition.fields.3",
        "definition.fields.3.fields.0",
        "definition.fields.4",
    ];
    assert_eq!(places, expected, "{found:?}");
    assert!(found[0].contains("crystalBall"), "{found:?}");
    assert!(found[1].contains("label"), "{found:?}");
    assert!(found[2].contains("label"), "{found:?}");

    for definition in [json!({ "fields": "hours" }), json!([1])] {
        let found = mistakes(&demo, definition).await;
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("definition.fields: "), "{found:?}");
    }
}

/// It can be recorded as a published one at once, and there is no other moment to look at it.
#[tokio::test]
async fn a_form_that_does_not_compile_is_not_recorded_as_a_published_one() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let bed = json!({ "key": "bed", "type": "singleSelect", "label": "Which bed?", "options": [] });
    let broken = json!({ "definition": { "fields": [bed] } });
    let before = everything(&demo).await;
    let published = with(broken.clone(), json!({ "status": "PUBLISHED" }));
    let answer = clinician
        .post(path::DEFINITIONS, &with(new_form(), published))
        .await;
    let why = "definition.fields.0: A select with no options is a question nobody can answer.";
    assert_eq!(wrong(&answer), [why]);
    assert!(everything(&demo).await == before);
    assert!(entries(&demo, "form.definition.created").await.is_empty());

    // A draft is not finished yet, and nobody has to finish it in one go.
    let answer = clinician
        .post(path::DEFINITIONS, &with(new_form(), broken))
        .await;
    told::<DefinitionAnswer>(&answer, 201);
    let whole = with(new_form(), json!({ "status": "PUBLISHED" }));
    let answer = clinician.post(path::DEFINITIONS, &whole).await;
    let form: DefinitionAnswer = told(&answer, 201);
    assert_eq!(form.status, FormStatus::Published);
}

/// Whoever opens it would have nothing to do there. A draft can be like that, because nobody begins with everything.
#[tokio::test]
async fn a_form_that_asks_nothing_stays_a_draft() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let why = "definition.fields: A form needs at least one question that somebody can answer.";
    let text =
        json!({ "key": "hello", "type": "staticText", "label": "Hello", "text": "Welcome." });
    for (version, fields) in [(1, json!([])), (2, json!([text]))] {
        let new = json!({ "version": version, "definition": { "fields": fields } });
        let new = with(new_form(), new);
        let before = everything(&demo).await;
        let published = with(new.clone(), json!({ "status": "PUBLISHED" }));
        let answer = clinician.post(path::DEFINITIONS, &published).await;
        assert_eq!(refused(&answer, 422), "The form asks nothing.");
        assert_eq!(wrong(&answer), [why]);
        assert!(everything(&demo).await == before);

        let draft: DefinitionAnswer = told(&clinician.post(path::DEFINITIONS, &new).await, 201);
        let before = everything(&demo).await;
        let answer = clinician
            .post(&path::publish_definition(draft.id), &publication(draft.id))
            .await;
        assert_eq!(refused(&answer, 422), "The form asks nothing.");
        assert_eq!(wrong(&answer), [why]);
        assert!(everything(&demo).await == before);
    }
}

/// Up to 0.6.0 a form like that could be published. It is left as it is, with everything that was sent in on it, until
/// somebody retires it.
#[tokio::test]
async fn a_form_that_asks_nothing_and_is_published_already_can_be_read_and_retired() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let nothing = json!({ "status": "PUBLISHED", "definition": { "fields": [] } });
    let old = form(&demo, nothing).await;
    let sent = json!({ "formDefinitionId": old.id, "status": "COMPLETED", "values": {} });
    let sent = submission(&demo, testina(&demo).await, sent).await.id;
    for status in [FormStatus::Published, FormStatus::Retired] {
        if status == FormStatus::Retired {
            let address = path::retire_definition(old.id);
            told::<DefinitionAnswer>(&clinician.post(&address, &json!({})).await, 200);
        }
        let named = format!("{}?key={}", path::DEFINITIONS, old.key);
        assert_eq!(listed(&clinician.get(&named).await), [old.id]);
        let form: DefinitionAnswer = told(&clinician.get(&path::definition(old.id)).await, 200);
        assert_eq!(
            (form.status, json!(form.definition)),
            (status, old.definition.clone())
        );
        let read: SubmissionAnswer = told(&clinician.get(&path::submission(sent)).await, 200);
        assert_eq!(read.form_definition_id, old.id);
    }
}

#[tokio::test]
async fn a_version_is_drawn_up_then_published_then_retired_and_never_goes_back() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    for (status, step, allowed) in [
        ("DRAFT", "RETIRED", "PUBLISHED"),
        ("PUBLISHED", "PUBLISHED", "RETIRED"),
        ("RETIRED", "PUBLISHED", "nothing"),
        ("RETIRED", "RETIRED", "nothing"),
    ] {
        let id = form(&demo, json!({ "status": status })).await.id;
        let answer = if step == "PUBLISHED" {
            let address = path::publish_definition(id);
            clinician.post(&address, &publication(id)).await
        } else {
            let address = path::retire_definition(id);
            clinician.post(&address, &json!({})).await
        };
        let why = format!(
            "A form definition in {status} cannot move to {step}. It can move to: {allowed}."
        );
        assert_eq!(refused(&answer, 409), why);
        let expected = format!("status: expected one of {allowed}");
        assert_eq!(complaints(&answer), [expected]);
        let kept: FormDefinition = row(&demo, id).await;
        assert_eq!(json!(kept.status), status);
    }
}

/// Whoever publishes a form hands over what was made of it.
#[tokio::test]
async fn a_form_is_not_published_without_what_was_compiled() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let id = form(&demo, json!({ "key": "sleep-diary" })).await.id;
    let publication = json!({ "formDefinitionId": id });
    let answer = clinician
        .post(&path::publish_definition(id), &publication)
        .await;
    let expected = "compiled: Invalid input: expected record, received undefined";
    assert_eq!(wrong(&answer), [expected]);
}

#[tokio::test]
async fn only_the_form_in_the_address_is_published() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let (one, other) = (
        form(&demo, json!({})).await.id,
        form(&demo, json!({})).await.id,
    );
    let before = everything(&demo).await;
    let answer = clinician
        .post(&path::publish_definition(one), &publication(other))
        .await;
    let why = "formDefinitionId: must be the definition named in the path";
    assert_eq!(wrong(&answer), [why]);
    assert!(everything(&demo).await == before);
}

#[tokio::test]
async fn a_form_that_is_not_there_can_neither_be_changed_nor_published_nor_retired() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let nobody = Uuid::now_v7();
    let title = json!({ "title": "Nights" });
    for answer in [
        clinician.get(&path::definition(nobody)).await,
        clinician.patch(&path::definition(nobody), &title).await,
        clinician
            .post(&path::publish_definition(nobody), &publication(nobody))
            .await,
        clinician
            .post(&path::retire_definition(nobody), &json!({}))
            .await,
    ] {
        assert_eq!(refused(&answer, 404), "No such form definition.");
    }
}

/// Every way to change a form or to add one.
async fn tried_by(demo: &Demo, person: &Person<'_>) -> [u16; 4] {
    let (draft, published) = (
        form(demo, json!({})).await.id,
        form(demo, json!({ "status": "PUBLISHED" })).await.id,
    );
    let title = json!({ "title": "Nights" });
    [
        person.post(path::DEFINITIONS, &new_form()).await,
        person.patch(&path::definition(draft), &title).await,
        person
            .post(&path::publish_definition(draft), &publication(draft))
            .await,
        person
            .post(&path::retire_definition(published), &json!({}))
            .await,
    ]
    .map(|answer| answer.status)
}

#[tokio::test]
async fn patients_fill_forms_in_and_do_not_draw_them_up() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let portal = in_the_portal(&demo, testina);
    let before = rows::<FormDefinition>(&demo).await.len();
    assert_eq!(tried_by(&demo, &portal).await, [403; 4]);
    // The two that the test made are as they were, and there is no third.
    let forms = rows::<FormDefinition>(&demo).await;
    assert_eq!(forms.len(), before + 2);
    assert!(forms.iter().all(|form| form["title"] != "Nights"));
    assert!(forms.iter().all(|form| form["retiredAt"].is_null()));
    let refusals = entries(&demo, "authorisation.denied").await;
    assert_eq!(refusals.len(), 4);
    let of_them = |by: &str| by == testina.to_string();
    assert!(refusals.iter().all(|entry| of_them(&entry.actor_id)));

    let answer = portal.get(path::DEFINITIONS).await;
    assert_eq!(
        told::<Page<DefinitionAnswer>>(&answer, 200).len(),
        before + 2
    );

    // It is the chart that says so, and not who holds the token.
    let confined = confined_to(&demo, testina);
    assert_eq!(tried_by(&demo, &confined).await, [403; 4]);
}

/// A form is nobody's chart: where somebody works, and whom they look after, has nothing to do with it.
#[tokio::test]
async fn a_form_belongs_to_the_whole_practice() {
    let demo = practice().await;
    let annex = only_at(&demo, "RIV").await;
    assert_eq!(tried_by(&demo, &annex).await, [201, 200, 200, 200]);
    assert!(entries(&demo, "chart.access").await.is_empty());
    // A program can do the same, only not stand for a form that others are going to fill in.
    let program = program(&demo);
    assert_eq!(tried_by(&demo, &program).await, [201, 200, 403, 200]);
}
