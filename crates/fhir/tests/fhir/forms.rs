use std::{cmp::Ordering, collections::HashSet};

use openrunic_database::tables::forms as tables;
use openrunic_fhir::{Coded, FormError, Gap, form, questionnaire, questionnaire_response};
use openrunic_forms_engine::{Form, Indexed, Typed};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};

use crate::support::{
    CHANGED, CLINICIAN, PATIENT, ROW, SOMETHING, VISIT, lost, read, row, sent, sparse, to, with,
};

const BASE: &str = "https://ehr.example.org/fhir";
const ICD: &str = "http://hl7.org/fhir/sid/icd-10-cm";
const SCT: &str = "http://snomed.info/sct";

/// A form with a field of every kind.
fn a_form() -> Value {
    row(json!({
        "key": "first-visit",
        "version": 3,
        "status": "PUBLISHED",
        "title": "First visit",
        "description": "Filled in before somebody is seen for the first time.",
        "bindTo": "PORTAL",
        "definition": { "fields": [
            { "type": "sectionHeader", "key": "about", "label": "About you", "level": 1 },
            { "type": "staticText", "key": "intro", "label": "Introduction",
              "text": "Answer what you can." },
            { "type": "shortText", "key": "called", "label": "What should we call you?",
              "required": true, "maxLength": 40, "placeholder": "Testina" },
            { "type": "longText", "key": "reason", "label": "Why are you coming?",
              "helpText": "In your own words.", "maxLength": 500, "rows": 4 },
            { "type": "number", "key": "weight", "label": "Weight", "unit": "kg", "min": 1,
              "max": 400, "step": 0.1 },
            { "type": "number", "key": "children", "label": "Children", "integer": true },
            { "type": "date", "key": "tetanus", "label": "Last tetanus shot" },
            { "type": "datetime", "key": "began", "label": "When did it begin?" },
            { "type": "singleSelect", "key": "smoking", "label": "Do you smoke?", "options": [
                { "value": "never", "label": "Never" },
                { "value": "daily", "label": "Every day" }] },
            { "type": "multiSelect", "key": "symptoms", "label": "Symptoms", "minSelected": 1,
              "maxSelected": 2, "options": [
                { "value": "cough", "label": "Cough" }, { "value": "fever", "label": "Fever" }] },
            { "type": "boolean", "key": "pregnant", "label": "Are you pregnant?" },
            { "type": "scale", "key": "pain", "label": "Pain today", "min": 0, "max": 10,
              "step": 1, "minLabel": "None", "maxLabel": "The worst there is" },
            { "type": "codedValue", "key": "problem", "label": "Main problem", "system": ICD,
              "valueSet": "https://example.org/fhir/ValueSet/problems", "options": [
                { "value": "E11.9", "label": "Type 2 diabetes mellitus" }] },
            { "type": "codedValue", "key": "allergy", "label": "Allergic to", "system": SCT,
              "valueSet": "https://example.org/fhir/ValueSet/allergens" },
            { "type": "repeatingGroup", "key": "medicines", "label": "Medicines",
              "minRepeats": 0, "maxRepeats": 3, "fields": [
                { "type": "shortText", "key": "medicine", "label": "Name", "required": true },
                { "type": "number", "key": "dose", "label": "Dose", "unit": "mg" }] },
            { "type": "fileReference", "key": "card", "label": "Insurance card",
              "accept": ["image/png"] },
            { "type": "signature", "key": "consent", "label": "Your signature", "required": true,
              "signerRole": "patient" }] },
        "compiled": { "note": "What was made of it when it was published." },
        "promotionManifest": { "fields": [] },
        "publishedAt": "2026-08-01T08:00:00.000Z",
        "publishedById": CLINICIAN,
        "retiredAt": "2026-09-01T08:00:00.000Z",
    }))
}

/// Somebody who had something to say to every question of [`a_form`].
fn a_submission() -> Value {
    row(json!({
        "formDefinitionId": SOMETHING,
        "patientId": PATIENT,
        "encounterId": VISIT,
        "status": "SIGNED",
        "values": {
            "called": "Testina",
            "reason": "A cough that\ndoes not go away.",
            "weight": 71.5,
            "children": 2,
            "tetanus": "2019-03-04",
            "began": "2026-08-14T21:30:00+02:00",
            "smoking": "never",
            "symptoms": ["cough", "fever"],
            "pregnant": false,
            "pain": 0,
            "problem": "E11.9",
            "allergy": { "code": "91936005", "display": "Allergy to penicillin" },
            "medicine": ["Cardiozine", "Painaway"],
            "dose": [null, 500],
            "card": "object://uploads/7f3a",
            "consent": "object://signatures/2f1c",
        },
        "completedByType": "USER",
        "completedByUserId": CLINICIAN,
        "completedAt": "2026-08-16T08:30:00.000Z",
        "signedAt": "2026-08-16T08:35:00.000Z",
        "signedById": SOMETHING,
        "effectiveAt": "2026-08-16T08:00:00.000Z",
    }))
}

/// A form row with these fields.
fn with_fields(fields: Value) -> Value {
    with(&a_form(), json!({ "definition": { "fields": fields } }))
}

fn compiled(row: &Value) -> Form {
    form(&read(row)).unwrap()
}

/// The `Questionnaire` of a row and what it does not say. It always keeps the rules of the standard.
fn asked(row: &Value) -> (Value, Vec<Gap>) {
    let row = read(row);
    let (resource, gaps) = questionnaire(&row, &form(&row).unwrap(), BASE);
    let resource = sent(resource);
    assert_eq!(broken(&resource), [""; 0], "{resource}");
    let gap = |gap: &Gap| (json!(gap)["fieldKey"].clone(), json!(gap.to_string()));
    let said: Vec<_> = gaps.iter().map(gap).collect();
    assert_eq!(unsaid(&resource["item"]), said, "{resource}");
    (resource, gaps)
}

/// The questions that say of themselves that FHIR has no way to say something about them, and what it is.
fn unsaid(items: &Value) -> Vec<(Value, Value)> {
    let url = "https://openrunic.org/fhir/StructureDefinition/form-gap";
    let mut found = Vec::new();
    for item in items.as_array().into_iter().flatten() {
        let own = item["extension"].as_array().into_iter().flatten();
        let own = own.filter(|one| one["url"] == url);
        found.extend(own.map(|one| (item["linkId"].clone(), one["valueString"].clone())));
        found.extend(unsaid(&item["item"]));
    }
    found
}

/// The `QuestionnaireResponse` of answers to a form. It always fits the `Questionnaire`.
fn answered(form_row: &Value, answers: Value) -> Value {
    said(&compiled(form_row), &asked(form_row).0, answers)
}

fn said(form: &Form, asked: &Value, answers: Value) -> Value {
    let row = read(&with(&a_submission(), json!({ "values": answers })));
    let response = sent(questionnaire_response(&row, form, BASE));
    assert_answers(asked, &response);
    response
}

/// Everything in a list of items and below it.
fn items(resource: &Value) -> Vec<&Value> {
    let own = resource["item"].as_array().into_iter().flatten();
    own.flat_map(|item| std::iter::once(item).chain(items(item)))
        .collect()
}

fn item<'a>(resource: &'a Value, key: &str) -> &'a Value {
    let found = items(resource)
        .into_iter()
        .find(|item| item["linkId"] == key);
    found.unwrap_or(&Value::Null)
}

/// The rules of the standard that a `Questionnaire` breaks, by the names they have there.
fn broken(questionnaire: &Value) -> Vec<&'static str> {
    let mut broken = Vec::new();
    let mut check = |rule, holds: bool| {
        if !holds {
            broken.push(rule);
        }
    };
    let is_name = |name: &str| {
        let is_rest = |rest: &str| {
            rest.chars()
                .all(|one| one.is_ascii_alphanumeric() || one == '_')
        };
        name.starts_with(|one: char| one.is_ascii_uppercase()) && is_rest(name) && name.len() < 256
    };
    check("que-0", questionnaire["name"].as_str().is_none_or(is_name));

    let items = items(questionnaire);
    let keys: HashSet<_> = items.iter().map(|item| &item["linkId"]).collect();
    check("que-2", keys.len() == items.len());
    for item in items {
        let has = |name: &str| item.get(name).is_some();
        let kind = item["type"].as_str().unwrap();
        let is = |kinds: &[&str]| kinds.contains(&kind);
        let is_display = kind == "display";
        check("que-1", kind != "group" || has("item"));
        check("que-1", !is_display || !has("item"));
        check("que-3", !is_display || !has("code"));
        check("que-4", !has("answerOption") || !has("answerValueSet"));
        check(
            "que-5",
            is(&["choice", "open-choice"]) || !has("answerValueSet"),
        );
        check("que-6", !is_display || !has("required") && !has("repeats"));
        check("que-8", !is(&["group", "display"]) || !has("initial"));
        check("que-9", !is_display || !has("readOnly"));
        let has_length = is(&[
            "boolean",
            "decimal",
            "integer",
            "string",
            "text",
            "url",
            "open-choice",
        ]);
        check("que-10", has_length || !has("maxLength"));
        check("que-11", !has("answerOption") || !has("initial"));
        let several = item["initial"].as_array().is_some_and(|all| all.len() > 1);
        check("que-13", !several || item["repeats"] == true);
        let conditions = item["enableWhen"].as_array().map_or(&[][..], Vec::as_slice);
        check("que-12", conditions.len() < 2 || has("enableBehavior"));
        for one in conditions {
            let of_boolean = one["answerBoolean"].is_boolean();
            check("que-7", one["operator"] != "exists" || of_boolean);
        }
    }
    broken
}

/// A response has the items of its form, each where it belongs, with answers of the right type, and
/// never both answers and items (qrs-1).
fn assert_answers(asked: &Value, answered: &Value) {
    for item in answered["item"].as_array().into_iter().flatten() {
        let mut questions = asked["item"].as_array().into_iter().flatten();
        let question = questions.find(|question| question["linkId"] == item["linkId"]);
        let question = question.unwrap_or_else(|| panic!("{item} is not asked"));
        assert!(
            item.get("answer").is_none() || item.get("item").is_none(),
            "{item}"
        );
        for answer in item["answer"].as_array().into_iter().flatten() {
            let kinds: Vec<_> = answer.as_object().unwrap().keys().collect();
            let allowed: &[&str] = match question["type"].as_str().unwrap() {
                "string" | "text" => &["valueString"],
                "decimal" => &["valueDecimal"],
                "quantity" => &["valueQuantity"],
                "date" => &["valueDate"],
                "dateTime" => &["valueDateTime"],
                "boolean" => &["valueBoolean"],
                "integer" => &["valueInteger"],
                "attachment" => &["valueAttachment"],
                "choice" => &["valueString", "valueCoding"],
                other => panic!("nobody answers a {other}"),
            };
            assert!(
                kinds.len() == 1 && allowed.contains(&kinds[0].as_str()),
                "{item}"
            );
        }
        assert_answers(question, item);
    }
}

#[test]
fn a_form_is_a_questionnaire() {
    let row = a_form();

    let (resource, gaps) = asked(&row);
    assert_eq!(gaps, []);
    assert_eq!(
        resource,
        json!({
            "resourceType": "Questionnaire",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "url": "https://ehr.example.org/fhir/Questionnaire/first-visit",
            "version": "3",
            "name": "FirstVisit",
            "title": "First visit",
            "status": "active",
            "subjectType": ["Patient"],
            "description": "Filled in before somebody is seen for the first time.",
            "item": [
                { "linkId": "about", "text": "About you", "type": "display" },
                { "linkId": "intro", "text": "Answer what you can.", "type": "display" },
                { "linkId": "called", "text": "What should we call you?", "type": "string",
                  "required": true, "maxLength": 40 },
                { "linkId": "reason", "text": "Why are you coming?", "type": "text",
                  "required": false, "maxLength": 500 },
                { "linkId": "weight", "text": "Weight", "type": "quantity", "required": false },
                { "linkId": "children", "text": "Children", "type": "decimal", "required": false },
                { "linkId": "tetanus", "text": "Last tetanus shot", "type": "date",
                  "required": false },
                { "linkId": "began", "text": "When did it begin?", "type": "dateTime",
                  "required": false },
                { "linkId": "smoking", "text": "Do you smoke?", "type": "choice",
                  "required": false,
                  "answerOption": [{ "valueString": "never" }, { "valueString": "daily" }] },
                { "linkId": "symptoms", "text": "Symptoms", "type": "choice", "required": false,
                  "repeats": true,
                  "answerOption": [{ "valueString": "cough" }, { "valueString": "fever" }] },
                { "linkId": "pregnant", "text": "Are you pregnant?", "type": "boolean",
                  "required": false },
                { "linkId": "pain", "text": "Pain today", "type": "integer", "required": false },
                { "linkId": "problem", "text": "Main problem", "type": "choice",
                  "required": false,
                  "answerOption": [{ "valueCoding": {
                      "system": ICD, "code": "E11.9",
                      "display": "Type 2 diabetes mellitus" } }] },
                { "linkId": "allergy", "text": "Allergic to", "type": "choice", "required": false,
                  "answerValueSet": "https://example.org/fhir/ValueSet/allergens" },
                { "linkId": "medicines", "text": "Medicines", "type": "group", "repeats": true,
                  "item": [
                    { "linkId": "medicine", "text": "Name", "type": "string", "required": true },
                    { "linkId": "dose", "text": "Dose", "type": "quantity", "required": false }] },
                { "linkId": "card", "text": "Insurance card", "type": "attachment",
                  "required": false },
                { "linkId": "consent", "text": "Your signature", "type": "attachment",
                  "required": true },
            ],
        })
    );

    let (without, _) = asked(&with(&row, json!({ "description": null })));
    assert_eq!(without.get("description"), None);

    let write = |row: &tables::FormDefinition| match form(row) {
        Ok(form) => questionnaire(row, &form, BASE).0,
        Err(error) => json!(error.to_string()),
    };
    let expected = [
        "bindTo",
        "compiled",
        "createdAt",
        "definition",
        "promotionManifest",
        "publishedAt",
        "publishedById",
        "retiredAt",
        "tenantId",
    ];
    assert_eq!(lost(&row, write), expected);
    assert_eq!(
        lost(&sparse::<tables::FormDefinition>(&row), write),
        expected
    );
}

#[test]
fn what_a_questionnaire_does_not_say_about_a_field_is_known() {
    let row = a_form();
    let (resource, _) = asked(&row);
    let fields = row["definition"]["fields"].as_array().unwrap();
    let paths = fields.iter().enumerate().flat_map(|(at, field)| {
        let own = (format!("/definition/fields/{at}"), field.clone());
        let children = field["fields"].as_array().into_iter().flatten();
        let children = children.enumerate().map(move |(child, field)| {
            let path = format!("/definition/fields/{at}/fields/{child}");
            (path, field.clone())
        });
        std::iter::once(own).chain(children)
    });

    // Each member of each field is changed to something else that it could be.
    let mut lost = HashSet::new();
    for (path, field) in paths {
        let changed = |name: &str| match (name, &field[name]) {
            ("options", options) => json!([options[0], { "value": "new", "label": "New" }]),
            ("fields" | "accept", _) => json!([{
                "type": "shortText", "key": "new", "label": "New" }]),
            (_, Value::Number(number)) => json!(number.as_i64().unwrap_or_default() + 2),
            (_, Value::Bool(flag)) => json!(!flag),
            _ => json!("new"),
        };
        for name in field
            .as_object()
            .unwrap()
            .keys()
            .filter(|one| *one != "type")
        {
            let mut row = row.clone();
            let place = row.pointer_mut(&path).unwrap();
            place[name] = if name == "accept" {
                json!(["image/jpeg"])
            } else {
                changed(name)
            };
            let kind = field["type"].as_str().unwrap();
            if asked(&row).0 == resource {
                lost.insert(format!("{kind}.{name}"));
            }
        }
        // What every field can have, and none of these do.
        for (name, value) in [
            ("helpText", json!("Without shoes.")),
            ("promote", json!({ "graphable": true })),
            ("layout", json!({ "columnSpan": 6 })),
        ] {
            let mut row = row.clone();
            row.pointer_mut(&path).unwrap()[name] = value;
            if let Ok(form) = form(&read(&row)) {
                let (changed, gaps) = questionnaire(&read(&row), &form, BASE);
                assert_eq!((sent(changed), gaps), (resource.clone(), Vec::new()));
            }
        }
    }
    let mut lost: Vec<_> = lost.into_iter().collect();
    lost.sort();
    assert_eq!(
        lost,
        [
            // A value set has a system of its own, and it is not named where the form lists the codes.
            "codedValue.system",
            "codedValue.valueSet",
            "fileReference.accept",
            "longText.helpText",
            "longText.rows",
            "multiSelect.maxSelected",
            "multiSelect.minSelected",
            "number.integer",
            "number.max",
            "number.min",
            "number.step",
            // It is said with every answer.
            "number.unit",
            "repeatingGroup.maxRepeats",
            "repeatingGroup.minRepeats",
            "scale.max",
            "scale.maxLabel",
            "scale.min",
            "scale.minLabel",
            "scale.step",
            "sectionHeader.level",
            "shortText.placeholder",
            "signature.signerRole",
            // On the page only the text can be read.
            "staticText.label",
        ]
    );
}

#[test]
fn what_somebody_filled_in_is_a_questionnaire_response() {
    let row = a_submission();
    let form = compiled(&a_form());
    let write = |row: &tables::FormSubmission| questionnaire_response(row, &form, BASE);

    let response = sent(write(&read(&row)));
    assert_answers(&asked(&a_form()).0, &response);
    assert_eq!(
        response,
        json!({
            "resourceType": "QuestionnaireResponse",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "https://openrunic.org/fhir/StructureDefinition/local-status",
                "valueCode": "SIGNED",
            }],
            "questionnaire": "https://ehr.example.org/fhir/Questionnaire/first-visit|3",
            "status": "completed",
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "authored": "2026-08-16T08:30:00.000Z",
            "author": to("Practitioner", CLINICIAN),
            "item": [
                { "linkId": "called", "text": "What should we call you?",
                  "answer": [{ "valueString": "Testina" }] },
                { "linkId": "reason", "text": "Why are you coming?",
                  "answer": [{ "valueString": "A cough that\ndoes not go away." }] },
                { "linkId": "weight", "text": "Weight", "answer": [{ "valueQuantity": {
                    "value": 71.5, "unit": "kg", "system": "http://unitsofmeasure.org",
                    "code": "kg" } }] },
                { "linkId": "children", "text": "Children", "answer": [{ "valueDecimal": 2 }] },
                { "linkId": "tetanus", "text": "Last tetanus shot",
                  "answer": [{ "valueDate": "2019-03-04" }] },
                { "linkId": "began", "text": "When did it begin?",
                  "answer": [{ "valueDateTime": "2026-08-14T21:30:00+02:00" }] },
                { "linkId": "smoking", "text": "Do you smoke?",
                  "answer": [{ "valueString": "never" }] },
                { "linkId": "symptoms", "text": "Symptoms",
                  "answer": [{ "valueString": "cough" }, { "valueString": "fever" }] },
                { "linkId": "pregnant", "text": "Are you pregnant?",
                  "answer": [{ "valueBoolean": false }] },
                { "linkId": "pain", "text": "Pain today", "answer": [{ "valueInteger": 0 }] },
                // It is a code of the field's system, and the field knows what it means.
                { "linkId": "problem", "text": "Main problem", "answer": [{ "valueCoding": {
                    "system": ICD, "code": "E11.9",
                    "display": "Type 2 diabetes mellitus" } }] },
                { "linkId": "allergy", "text": "Allergic to", "answer": [{ "valueCoding": {
                    "system": SCT, "code": "91936005",
                    "display": "Allergy to penicillin" } }] },
                { "linkId": "medicines", "text": "Medicines", "item": [
                    { "linkId": "medicine", "text": "Name",
                      "answer": [{ "valueString": "Cardiozine" }] }] },
                { "linkId": "medicines", "text": "Medicines", "item": [
                    { "linkId": "medicine", "text": "Name",
                      "answer": [{ "valueString": "Painaway" }] },
                    { "linkId": "dose", "text": "Dose", "answer": [{ "valueQuantity": {
                        "value": 500, "unit": "mg", "system": "http://unitsofmeasure.org",
                        "code": "mg" } }] }] },
                // There is a card and a signature. Where they are kept is not said.
                { "linkId": "card", "text": "Insurance card",
                  "answer": [{ "valueAttachment": { "title": "Insurance card" } }] },
                { "linkId": "consent", "text": "Your signature",
                  "answer": [{ "valueAttachment": { "title": "Your signature" } }] },
            ],
        })
    );

    // One that is not finished goes by the time it is about.
    let unfinished = with(
        &row,
        json!({ "status": "IN_PROGRESS", "completedAt": null }),
    );
    let unfinished = sent(write(&read(&unfinished)));
    assert_eq!(unfinished["authored"], row["effectiveAt"]);

    // The form is named by its address, and answers can be to something it does not ask.
    let rest = [
        "completedByType",
        "createdAt",
        "formDefinitionId",
        "signedAt",
        "signedById",
        "tenantId",
        "values",
    ];
    let mut when_finished = rest.to_vec();
    when_finished.insert(2, "effectiveAt");
    assert_eq!(lost(&row, write), when_finished);
    assert_eq!(lost(&sparse::<tables::FormSubmission>(&row), write), rest);
}

#[test]
fn a_status_is_one_that_fhir_has() {
    let forms = ["draft", "active", "retired", "unknown"];
    let responses = [
        "in-progress",
        "completed",
        "amended",
        "entered-in-error",
        "stopped",
    ];
    for status in tables::FormStatus::ALL {
        let (resource, _) = asked(&with(&a_form(), json!({ "status": status })));
        assert!(forms.contains(&resource["status"].as_str().unwrap()));
        assert_eq!(status.unsaid(), None);
    }
    let form = compiled(&a_form());
    for status in tables::FormSubmissionStatus::ALL {
        let row = with(&a_submission(), json!({ "status": status }));
        let response = sent(questionnaire_response(&read(&row), &form, BASE));
        assert!(responses.contains(&response["status"].as_str().unwrap()));
        // Signing one changes nothing about its answers, and FHIR has no word for it here.
        let is_signed = *status == tables::FormSubmissionStatus::Signed;
        assert_eq!(response.get("extension").is_some(), is_signed);
    }
    let code = |status: tables::FormSubmissionStatus| status.code();
    assert_eq!(
        code(tables::FormSubmissionStatus::InProgress),
        "in-progress"
    );
    assert_eq!(code(tables::FormSubmissionStatus::Amended), "amended");
    let error = tables::FormSubmissionStatus::EnteredInError;
    assert_eq!(code(error), "entered-in-error");
    assert_eq!(tables::FormStatus::Draft.code(), "draft");
    assert_eq!(tables::FormStatus::Retired.code(), "retired");
}

#[test]
fn a_form_has_one_address_for_all_its_versions() {
    let read_form = read(&a_form());
    let form = compiled(&a_form());
    for base in [
        "https://ehr.example.org/fhir",
        "https://ehr.example.org/fhir/",
    ] {
        let address = "https://ehr.example.org/fhir/Questionnaire/first-visit";
        let (resource, _) = questionnaire(&read_form, &form, base);
        assert_eq!(resource["url"], address);
        let response = questionnaire_response(&read(&a_submission()), &form, base);
        assert_eq!(response["questionnaire"], format!("{address}|3"));
    }

    // The name is what a program could call it.
    for (key, name) in [
        ("phq-9", json!("Phq9")),
        ("a", json!("A")),
        ("adult_intake-2", json!("AdultIntake2")),
        ("9-lives", Value::Null),
    ] {
        let (resource, _) = asked(&with(&a_form(), json!({ "key": key })));
        assert_eq!(resource["name"], name);
        assert!(resource["url"].as_str().unwrap().ends_with(key));
    }
}

#[test]
fn a_form_is_put_together_from_its_columns_and_its_fields() {
    let row = a_form();
    let form = compiled(&row);
    let definition = sent(form.definition());
    for (member, column) in [
        ("key", "key"),
        ("version", "version"),
        ("title", "title"),
        ("description", "description"),
        ("bindTo", "bindTo"),
    ] {
        assert_eq!(definition[member], row[column]);
    }
    assert_eq!(definition["fields"].as_array().unwrap().len(), 17);
    for bind_to in ["PATIENT", "ENCOUNTER", "PORTAL", "REFERRAL"] {
        let form = compiled(&with(&row, json!({ "bindTo": bind_to })));
        assert_eq!(sent(form.definition())["bindTo"], bind_to);
    }

    // Somebody has just begun with these. They ask nothing yet.
    for nothing in [json!({}), json!({ "fields": null }), Value::Null] {
        let (resource, gaps) = asked(&with(&row, json!({ "definition": nothing })));
        assert_eq!((resource.get("item"), gaps), (None, Vec::new()));
    }
}

#[test]
fn a_form_that_cannot_be_used_says_which_one_and_why() {
    let refused = |definition: Value| {
        let row = with(&a_form(), json!({ "definition": definition }));
        form(&read(&row)).unwrap_err()
    };

    let unreadable = refused(json!({ "fields": [{ "type": "code", "key": "a", "label": "A" }] }));
    assert!(matches!(unreadable, FormError::Unreadable { .. }));
    let said = unreadable.to_string();
    assert!(
        said.starts_with("The form first-visit v3 cannot be read: unknown variant `code`"),
        "{said}"
    );
    assert_eq!(
        refused(json!(7)).to_string(),
        "The form first-visit v3 cannot be read: invalid type: integer `7`, expected the fields of \
         a form."
    );

    let wrong = refused(json!({ "fields": [
        { "type": "boolean", "key": "1st", "label": "First" },
        { "type": "singleSelect", "key": "second", "label": "Second", "options": [] }] }));
    assert_eq!(
        wrong.to_string(),
        "The form first-visit v3 does not compile. 1st: A field key must start with a letter and \
         contain only letters, digits and underscores, up to 64 characters. second: A select with \
         no options is a question nobody can answer."
    );
    let FormError::Refused { errors, .. } = wrong else {
        panic!("{wrong}")
    };
    assert_eq!(errors.len(), 2);
}

/// A form that asks one question of every kind, and then has these fields.
fn questions_and(fields: Vec<Value>) -> Value {
    let options = json!([{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }]);
    let mut questions = vec![
        json!({ "type": "shortText", "key": "text", "label": "Text" }),
        json!({ "type": "number", "key": "number", "label": "Number" }),
        json!({ "type": "number", "key": "weight", "label": "Weight", "unit": "kg" }),
        json!({ "type": "scale", "key": "scale", "label": "Scale", "min": 0, "max": 10 }),
        json!({ "type": "boolean", "key": "flag", "label": "Flag" }),
        json!({ "type": "date", "key": "day", "label": "Day" }),
        json!({ "type": "datetime", "key": "moment", "label": "Moment" }),
        json!({ "type": "singleSelect", "key": "one", "label": "One", "options": options }),
        json!({ "type": "multiSelect", "key": "several", "label": "Several", "options": options }),
        json!({ "type": "codedValue", "key": "code", "label": "Code", "system": ICD,
                "options": [{ "value": "E11.9", "label": "Type 2 diabetes mellitus" }] }),
        json!({ "type": "signature", "key": "file", "label": "File" }),
    ];
    questions.extend(fields);
    with_fields(json!(questions))
}

/// When a field with these rules is shown, as FHIR says it, and what it cannot say.
fn ruled(rules: Value) -> (Value, Vec<Gap>) {
    let target = json!({ "type": "boolean", "key": "target", "label": "T", "conditions": rules });
    let (resource, gaps) = asked(&questions_and(vec![target]));
    let item = item(&resource, "target");
    let said = json!([item["enableBehavior"], item["enableWhen"]]);
    (said, gaps)
}

fn shown_when(condition: &Value) -> (Value, Vec<Gap>) {
    ruled(json!([{ "effect": "show", "when": condition }]))
}

fn hidden_when(condition: &Value) -> (Value, Vec<Gap>) {
    ruled(json!([{ "effect": "hide", "when": condition }]))
}

fn compare(field: &str, operator: &str, value: impl Into<Value>) -> Value {
    json!({ "kind": "compare", "field": field, "operator": operator, "value": value.into() })
}

fn one_of(field: &str, operator: &str, values: Value) -> Value {
    json!({ "kind": "membership", "field": field, "operator": operator, "values": values })
}

fn order(field: &str, operator: &str, value: impl Into<Value>) -> Value {
    json!({ "kind": "ordering", "field": field, "operator": operator, "value": value.into() })
}

fn presence(field: &str, operator: &str) -> Value {
    json!({ "kind": "presence", "field": field, "operator": operator })
}

fn not(condition: &Value) -> Value {
    json!({ "kind": "not", "of": condition })
}

/// One entry of an `enableWhen`.
fn clause(question: &str, operator: &str, answer: &str, value: impl Into<Value>) -> Value {
    json!({ "question": question, "operator": operator, answer: value.into() })
}

fn no_way_to_say_it() -> (Value, Vec<Gap>) {
    let field_key = "target".to_owned();
    let gap = Gap::ConditionNotRepresentable { field_key };
    (json!([null, null]), vec![gap])
}

#[test]
fn a_condition_is_a_list_of_comparisons() {
    let is_a = clause("text", "=", "answerString", "a");
    let is_b = clause("text", "=", "answerString", "b");
    let is_not_a = clause("text", "!=", "answerString", "a");
    let is_not_b = clause("text", "!=", "answerString", "b");
    let has_one = clause("text", "exists", "answerBoolean", true);
    let has_none = clause("text", "exists", "answerBoolean", false);
    let (equals_a, equals_b) = (
        compare("text", "equals", "a"),
        compare("text", "equals", "b"),
    );
    let in_both = one_of("text", "in", json!(["a", "b"]));
    let in_neither = one_of("text", "notIn", json!(["a", "b"]));

    for (condition, when_met, when_not) in [
        (
            equals_a.clone(),
            json!([null, [is_a]]),
            json!([null, [is_not_a]]),
        ),
        (
            compare("text", "notEquals", "a"),
            json!([null, [is_not_a]]),
            json!([null, [is_a]]),
        ),
        (
            in_both.clone(),
            json!(["any", [is_a, is_b]]),
            json!(["all", [is_not_a, is_not_b]]),
        ),
        (
            in_neither,
            json!(["all", [is_not_a, is_not_b]]),
            json!(["any", [is_a, is_b]]),
        ),
        (
            presence("text", "isNotEmpty"),
            json!([null, [has_one]]),
            json!([null, [has_none]]),
        ),
        (
            presence("text", "isEmpty"),
            json!([null, [has_none]]),
            json!([null, [has_one]]),
        ),
        (
            json!({ "kind": "all", "of": [equals_a, presence("text", "isNotEmpty")] }),
            json!(["all", [is_a, has_one]]),
            json!(["any", [is_not_a, has_none]]),
        ),
        (
            json!({ "kind": "any", "of": [equals_a, equals_b] }),
            json!(["any", [is_a, is_b]]),
            json!(["all", [is_not_a, is_not_b]]),
        ),
        // Joining one thing is not joining, so what is inside keeps its own way.
        (
            json!({ "kind": "all", "of": [in_both] }),
            json!(["any", [is_a, is_b]]),
            json!(["all", [is_not_a, is_not_b]]),
        ),
        (
            json!({ "kind": "all", "of": [{ "kind": "any", "of": [equals_a] }, equals_b] }),
            json!(["all", [is_a, is_b]]),
            json!(["any", [is_not_a, is_not_b]]),
        ),
    ] {
        assert_eq!(
            shown_when(&condition),
            (when_met.clone(), vec![]),
            "{condition}"
        );
        assert_eq!(
            hidden_when(&condition),
            (when_not.clone(), vec![]),
            "{condition}"
        );
        assert_eq!(shown_when(&not(&condition)), (when_not, vec![]));
        assert_eq!(hidden_when(&not(&condition)), (when_met, vec![]));
    }

    // Every rule has to hold, whether it shows the field or hides it.
    let rules = json!([
        { "effect": "show", "when": equals_a }, { "effect": "hide", "when": equals_b }]);
    assert_eq!(ruled(rules), (json!(["all", [is_a, is_not_b]]), vec![]));
    assert_eq!(ruled(json!([])), (json!([null, null]), vec![]));
}

#[test]
fn what_is_not_more_can_also_be_unanswered() {
    let unanswered = clause("number", "exists", "answerBoolean", false);
    for (operator, sign, opposite) in [
        ("greaterThan", ">", "<="),
        ("greaterThanOrEqual", ">=", "<"),
        ("lessThan", "<", ">="),
        ("lessThanOrEqual", "<=", ">"),
    ] {
        let condition = order("number", operator, 5);
        let is_met = clause("number", sign, "answerDecimal", 5);
        let is_not = clause("number", opposite, "answerDecimal", 5);
        assert_eq!(shown_when(&condition), (json!([null, [is_met]]), vec![]));
        assert_eq!(
            hidden_when(&condition),
            (json!(["any", [is_not, unanswered]]), vec![])
        );
        // Two of them are four comparisons, joined in both ways at once.
        let both = json!({ "kind": "any", "of": [condition, order("weight", operator, 5)] });
        assert_eq!(shown_when(&both).1, []);
        assert_eq!(hidden_when(&both), no_way_to_say_it());
    }
}

#[test]
fn a_condition_that_is_no_list_is_a_gap() {
    let equals = |value: &str| compare("text", "equals", value);
    let either = json!({ "kind": "any", "of": [equals("a"), equals("b")] });
    let both = json!({ "kind": "all", "of": [equals("a"), presence("one", "isEmpty")] });
    for condition in [
        json!({ "kind": "all", "of": [either, presence("one", "isEmpty")] }),
        json!({ "kind": "any", "of": [both, presence("one", "isEmpty")] }),
        json!({ "kind": "all", "of": [one_of("text", "in", json!(["a", "b"])), either] }),
        // One that is further in is not left out of the rest.
        json!({ "kind": "any", "of": [presence("flag", "isEmpty"),
            { "kind": "all", "of": [either, presence("one", "isEmpty")] }] }),
        // None of nothing is always true, and one of nothing never.
        one_of("text", "in", json!([])),
        one_of("text", "notIn", json!([])),
    ] {
        assert_eq!(shown_when(&condition), no_way_to_say_it(), "{condition}");
        assert_eq!(hidden_when(&condition), no_way_to_say_it(), "{condition}");
    }
    // Two rules are joined as well, and each by itself could be said.
    let rules = json!([
        { "effect": "show", "when": either },
        { "effect": "show", "when": presence("one", "isEmpty") }]);
    assert_eq!(ruled(rules), no_way_to_say_it());
}

#[test]
fn a_field_that_is_required_only_sometimes_is_a_gap() {
    let field_key = "target".to_owned();
    let gap = Gap::ConditionalRequirement { field_key };
    let when = compare("text", "equals", "a");
    let is_a = clause("text", "=", "answerString", "a");
    for effect in ["require", "optional"] {
        let rules = json!([{ "effect": effect, "when": when }]);
        assert_eq!(ruled(rules), (json!([null, null]), vec![gap.clone()]));
    }
    // What can be said is said all the same, and one field has at most one gap of a kind.
    let rules = json!([
        { "effect": "require", "when": when }, { "effect": "show", "when": when },
        { "effect": "optional", "when": when }]);
    assert_eq!(ruled(rules), (json!([null, [is_a]]), vec![gap.clone()]));

    let no_list = one_of("text", "in", json!([]));
    let grouped = json!({ "type": "repeatingGroup", "key": "group", "label": "Group",
        "conditions": [{ "effect": "show", "when": no_list }], "fields": [
            { "type": "boolean", "key": "target", "label": "T",
              "conditions": [{ "effect": "require", "when": when }] }] });
    let (_, gaps) = asked(&questions_and(vec![grouped]));
    let field_key = "group".to_owned();
    let group = Gap::ConditionNotRepresentable { field_key };
    assert_eq!(gaps, [group.clone(), gap.clone()]);
    assert_eq!(
        json!(gaps),
        json!([
            { "kind": "conditionNotRepresentable", "fieldKey": "group" },
            { "kind": "conditionalRequirement", "fieldKey": "target" }])
    );
    // A heading cannot be answered, whatever its author asked for.
    let heading = json!({ "type": "sectionHeader", "key": "target", "label": "T",
        "conditions": [{ "effect": "require", "when": when }] });
    assert_eq!(asked(&questions_and(vec![heading])).1, []);

    assert!(group.to_string().contains("when this field is shown"));
    assert!(gap.to_string().contains("in some cases only"));
}

#[test]
fn a_question_is_compared_with_what_could_be_its_answer() {
    let weight = json!({
        "value": 80, "unit": "kg", "system": "http://unitsofmeasure.org", "code": "kg" });
    let moment = "2026-08-17T09:30:00+02:00";
    // What each kind of question is compared with, how FHIR says it, and whether it has an order.
    for (question, value, answer, said, has_order) in [
        ("text", json!("a"), "answerString", json!("a"), true),
        ("one", json!("a"), "answerString", json!("a"), true),
        ("several", json!("a"), "answerString", json!("a"), false),
        ("number", json!(2.5), "answerDecimal", json!(2.5), true),
        ("weight", json!(80), "answerQuantity", weight, true),
        ("scale", json!(4), "answerInteger", json!(4), true),
        ("flag", json!(true), "answerBoolean", json!(true), false),
        (
            "day",
            json!("2026-08-17"),
            "answerDate",
            json!("2026-08-17"),
            true,
        ),
        (
            "moment",
            json!(moment),
            "answerDateTime",
            json!(moment),
            true,
        ),
        // What a code means says nothing about which one it is.
        (
            "code",
            json!("E11.9"),
            "answerCoding",
            json!({ "system": ICD, "code": "E11.9" }),
            false,
        ),
    ] {
        let expected = |sign: &str| {
            let one = clause(question, sign, answer, said.clone());
            (json!([null, [one]]), vec![])
        };
        let equals = compare(question, "equals", value.clone());
        assert_eq!(shown_when(&equals), expected("="), "{question}");
        let one = one_of(question, "notIn", json!([value]));
        assert_eq!(shown_when(&one), expected("!="), "{question}");
        let more = shown_when(&order(question, "greaterThan", value));
        if has_order {
            assert_eq!(more, expected(">"), "{question}");
        } else {
            assert_eq!(more, no_way_to_say_it(), "{question}");
        }
    }

    for (question, value) in [
        ("text", json!("")),
        ("text", json!(5)),
        ("text", json!(true)),
        ("one", json!(5)),
        ("several", json!("")),
        ("several", json!(5)),
        ("number", json!("5")),
        ("weight", json!("80")),
        ("scale", json!(4.5)),
        ("scale", json!(3_000_000_000_i64)),
        ("flag", json!("true")),
        ("day", json!("17/08/2026")),
        ("day", json!("2026-02-30")),
        ("day", json!(moment)),
        ("moment", json!("2026-08-17")),
        ("moment", json!("2026-08-17T09:30Z")),
        ("code", json!(11)),
        ("code", json!("")),
        ("file", json!("object://signatures/2f1c")),
    ] {
        for condition in [
            compare(question, "equals", value.clone()),
            compare(question, "notEquals", value.clone()),
            one_of(question, "in", json!([value])),
            order(question, "lessThan", value.clone()),
        ] {
            assert_eq!(shown_when(&condition), no_way_to_say_it(), "{condition}");
        }
    }
    // Whether there is one can be asked of every question.
    let there_is = clause("file", "exists", "answerBoolean", true);
    let expected = (json!([null, [there_is]]), vec![]);
    assert_eq!(shown_when(&presence("file", "isNotEmpty")), expected);
}

#[test]
fn only_what_was_asked_and_answered_is_said() {
    let form = a_form();
    let linked = |answers: Value| -> Vec<String> {
        let response = answered(&form, answers);
        let items = items(&response).into_iter();
        items
            .map(|item| item["linkId"].as_str().unwrap().to_owned())
            .collect()
    };
    // Nothing, an empty text and an empty list are no answers, and none of these is of its kind.
    let blank = json!({
        "called": "", "weight": null, "symptoms": [], "smoking": null, "consent": "", "card": null,
        "problem": "", "allergy": {} });
    assert_eq!(linked(blank), [""; 0]);
    let wrong = json!({
        "called": 7, "reason": ["a"], "weight": "80", "children": { "value": 2, "unit": "x" },
        "tetanus": "2026-02-30", "began": "yesterday", "smoking": true, "symptoms": "cough",
        "pregnant": "no", "pain": 2.5, "problem": { "display": "Diabetes" },
        "allergy": { "code": 7 }, "card": 7, "consent": true, "nobody_asked": "this" });
    assert_eq!(linked(wrong), [""; 0]);
    for nothing in [Value::Null, json!([]), json!("text"), json!({})] {
        assert_eq!(linked(nothing), [""; 0]);
    }
    // FHIR's whole numbers end where 32 bits do.
    let pain = |place: f64| linked(json!({ "pain": place }));
    assert_eq!(pain(2_147_483_647.0), ["pain"]);
    assert_eq!(pain(2_147_483_648.0), [""; 0]);

    // One that is out of range is still what somebody said, and a choice that is none does not take the
    // others with it.
    let response = answered(
        &form,
        json!({ "weight": 900, "smoking": "now and then", "symptoms": ["", "itch", 7, null] }),
    );
    assert_eq!(
        item(&response, "weight")["answer"][0]["valueQuantity"]["value"],
        900
    );
    assert_eq!(
        item(&response, "smoking")["answer"],
        json!([{ "valueString": "now and then" }])
    );
    assert_eq!(
        item(&response, "symptoms")["answer"],
        json!([{ "valueString": "itch" }])
    );
}

#[test]
fn a_code_says_what_system_it_is_from() {
    let said = |answer: Value| {
        let response = answered(&a_form(), json!({ "problem": answer }));
        item(&response, "problem")["answer"][0]["valueCoding"].clone()
    };
    let listed = json!({
        "system": ICD, "code": "E11.9", "display": "Type 2 diabetes mellitus" });
    assert_eq!(said(json!("E11.9")), listed);
    assert_eq!(said(json!({ "code": "E11.9" })), listed);
    assert_eq!(
        said(json!({ "code": "44054006", "system": SCT })),
        json!({ "system": SCT, "code": "44054006" })
    );
    assert_eq!(
        said(json!({ "code": "E11.9", "display": "Diabetes" })),
        json!({ "system": ICD, "code": "E11.9", "display": "Diabetes" })
    );
    // Whoever checks turns away the whole answer over one with blanks around it.
    assert_eq!(
        said(json!({ "code": " 44054006 ", "system": format!(" {SCT}") })),
        json!({ "system": SCT, "code": "44054006" })
    );
    // The same goes for the form and what can be chosen in it.
    let (questionnaire, _) = asked(&with_fields(json!([
        { "type": "codedValue", "key": "problem", "label": "Main problem",
          "system": format!("{ICD} "),
          "options": [{ "value": " E11.9 ", "label": "Type 2 diabetes mellitus" }] }])));
    let offered = &item(&questionnaire, "problem")["answerOption"][0]["valueCoding"];
    assert_eq!(*offered, listed);
}

#[test]
fn every_repetition_of_a_group_is_a_group() {
    let form = a_form();
    let response = answered(
        &form,
        json!({ "medicine": ["Cardiozine", null, "Painaway"], "dose": [10] }),
    );
    let groups = response["item"].as_array().unwrap();
    let counts: Vec<_> = groups.iter().map(|group| items(group).len()).collect();
    assert_eq!(counts, [2, 0, 1]);
    assert!(groups.iter().all(|group| group["linkId"] == "medicines"));
    // Without a list nobody can say which repetition it was.
    let response = answered(&form, json!({ "medicine": ["Cardiozine"], "dose": 10 }));
    assert_eq!(items(&response).len(), 2);
    assert_eq!(
        answered(&form, json!({ "medicine": "Cardiozine" })).get("item"),
        None
    );
}

#[test]
fn an_answer_nobody_can_see_is_not_said() {
    let ticked =
        |field: &str| json!([{ "effect": "show", "when": compare(field, "equals", true) }]);
    let form = with_fields(json!([
        { "type": "boolean", "key": "takes_any", "label": "Do you take any medicine?" },
        { "type": "repeatingGroup", "key": "medicines", "label": "Medicines",
          "conditions": ticked("takes_any"), "fields": [
            { "type": "boolean", "key": "as_needed", "label": "Only when needed" },
            { "type": "shortText", "key": "why", "label": "For what?",
              "conditions": ticked("as_needed") }] },
        { "type": "longText", "key": "more", "label": "Anything else?",
          "conditions": ticked("takes_any") }]));
    let said = |takes_any: bool| {
        answered(
            &form,
            json!({ "takes_any": takes_any, "more": "No", "as_needed": [true, false],
                    "why": ["Headache", "Sleep"] }),
        )
    };
    let open = said(true);
    assert_eq!(open["item"].as_array().unwrap().len(), 4);
    assert!(open.to_string().contains("Headache") && !open.to_string().contains("Sleep"));
    let closed = said(false);
    assert_eq!(
        closed["item"],
        json!([{ "linkId": "takes_any", "text": "Do you take any medicine?",
                 "answer": [{ "valueBoolean": false }] }])
    );
}

/// On which side of what is asked for an answer is, by the rules of FHIR. Nothing when they are not
/// alike.
fn side(answer: &Value, asked: &Value) -> Option<Ordering> {
    match (answer, asked) {
        (Value::Number(answer), Value::Number(asked)) => {
            answer.as_f64()?.partial_cmp(&asked.as_f64()?)
        }
        (Value::String(answer), Value::String(asked)) => {
            let moment = |text: &str| serde_json::from_value::<Instant>(json!(text)).ok();
            match (moment(answer), moment(asked)) {
                (Some(answer), Some(asked)) => Some(answer.cmp(&asked)),
                _ => Some(answer.cmp(asked)),
            }
        }
        (Value::Object(answer), Value::Object(asked)) if answer.contains_key("value") => {
            assert_eq!(answer["code"], asked["code"]);
            side(&answer["value"], &asked["value"])
        }
        (Value::Object(answer), Value::Object(asked)) => {
            let is_same = ["system", "code"]
                .iter()
                .all(|part| answer[*part] == asked[*part]);
            is_same.then_some(Ordering::Equal)
        }
        _ => (answer == asked).then_some(Ordering::Equal),
    }
}

/// Whether a program that has only the resources shows an item. It goes by what the standard says about
/// `enableWhen`, and looks for the nearest answer: in the same repetition first, then outside.
fn is_enabled(item: &Value, repetition: Option<&Value>, response: &Value) -> bool {
    let nearest = |question: &str| -> Vec<Value> {
        let near = repetition.map_or(&Value::Null, |group| self::item(group, question));
        let answers = if near.is_null() {
            let outside = response["item"].as_array().into_iter().flatten();
            let found = outside.into_iter().find(|item| item["linkId"] == question);
            found.unwrap_or(&Value::Null)
        } else {
            near
        };
        let answers = answers["answer"].as_array().into_iter().flatten();
        answers
            .map(|answer| answer.as_object().unwrap().values().next().unwrap().clone())
            .collect()
    };
    let holds = |clause: &Value| {
        let answers = nearest(clause["question"].as_str().unwrap());
        let asked = clause.as_object().unwrap().iter();
        let (_, asked) = asked
            .clone()
            .find(|(name, _)| name.starts_with("answer"))
            .unwrap();
        let any = |wanted: &[Ordering]| {
            let sides = answers.iter().filter_map(|answer| side(answer, asked));
            sides.into_iter().any(|side| wanted.contains(&side))
        };
        use Ordering::{Equal, Greater, Less};
        match clause["operator"].as_str().unwrap() {
            "exists" => json!(!answers.is_empty()) == *asked,
            "=" => any(&[Equal]),
            "!=" => !any(&[Equal]),
            ">" => any(&[Greater]),
            ">=" => any(&[Greater, Equal]),
            "<" => any(&[Less]),
            "<=" => any(&[Less, Equal]),
            other => panic!("FHIR has no {other}"),
        }
    };
    let clauses = item["enableWhen"].as_array();
    clauses.is_none_or(|clauses| match item["enableBehavior"].as_str() {
        Some("any") => clauses.iter().any(holds),
        _ => clauses.iter().all(holds),
    })
}

/// Every operator on every question, with a value that is an answer to it.
fn every_comparison() -> Vec<Value> {
    let questions = [
        ("text", json!(["b", "a"])),
        ("number", json!([5, 2.5])),
        ("weight", json!([80, 81])),
        ("scale", json!([4, 0])),
        ("flag", json!([true, false])),
        ("day", json!(["2026-08-17", "2026-01-01"])),
        (
            "moment",
            json!(["2026-08-17T09:30:00+02:00", "2026-08-17T07:30:00Z"]),
        ),
        ("one", json!(["a", "b"])),
        ("several", json!(["a", "b"])),
        ("code", json!(["E11.9", "I10"])),
        ("file", json!(["object://signatures/2f1c"])),
    ];
    let all = questions.iter().flat_map(|(question, values)| {
        let value = &values[0];
        vec![
            compare(question, "equals", value.clone()),
            compare(question, "notEquals", value.clone()),
            one_of(question, "in", values.clone()),
            one_of(question, "notIn", values.clone()),
            order(question, "greaterThan", value.clone()),
            order(question, "greaterThanOrEqual", value.clone()),
            order(question, "lessThan", value.clone()),
            order(question, "lessThanOrEqual", value.clone()),
            presence(question, "isEmpty"),
            presence(question, "isNotEmpty"),
        ]
    });
    all.collect()
}

#[test]
fn a_program_that_reads_the_resources_shows_what_the_form_shows() {
    let comparisons = every_comparison();
    let about = |question: &str| -> Vec<&Value> {
        let of = comparisons.iter();
        of.filter(|one| one["field"] == question).collect()
    };
    // Alone, in pairs joined in either way, and as two rules.
    let mut rules: Vec<Value> = Vec::new();
    for effect in ["show", "hide"] {
        for one in &comparisons {
            rules.push(json!([{ "effect": effect, "when": one }]));
            rules.push(json!([{ "effect": effect, "when": not(one) }]));
        }
        for first in about("number") {
            for second in about("several").into_iter().chain(about("text")) {
                for kind in ["all", "any"] {
                    let both = json!({ "kind": kind, "of": [first, second] });
                    rules.push(json!([{ "effect": effect, "when": both }]));
                }
                rules.push(json!([
                    { "effect": effect, "when": first }, { "effect": "hide", "when": second }]));
            }
        }
    }
    let targets = rules.iter().enumerate().map(|(at, rules)| {
        json!({ "type": "boolean", "key": format!("t{at}"), "label": "T", "conditions": rules })
    });
    let row = questions_and(targets.collect());
    let (resource, gaps) = asked(&row);
    let gaps: HashSet<_> = gaps
        .iter()
        .map(|gap| json!(gap)["fieldKey"].clone())
        .collect();
    let form = compiled(&row);

    let answers = [
        ("text", json!(["", "a", "b", "c"])),
        ("number", json!([null, 2.5, 5, 7])),
        ("weight", json!([null, 79, 80, 81])),
        ("scale", json!([null, 0, 4, 9])),
        ("flag", json!([null, true, false])),
        ("day", json!(["", "2026-01-01", "2026-08-17", "2027-01-01"])),
        (
            "moment",
            json!([
                null,
                "2026-08-17T07:30:00Z",
                "2026-08-17T09:30:00+02:00",
                "2026-08-17T09:30:00Z",
                "2025-08-17T09:30:00Z"
            ]),
        ),
        ("one", json!([null, "a", "b"])),
        (
            "several",
            json!([[], ["a"], ["b"], ["a", "b"], ["c"], ["c", "a"]]),
        ),
        ("code", json!([null, "E11.9", { "code": "I10" }, "Z00"])),
        ("file", json!([null, "object://signatures/2f1c"])),
    ];
    // Every answer to each question by itself, and every pair of answers to those that are joined.
    let mut documents: Vec<Value> = Vec::new();
    for (question, given) in &answers {
        let given = given.as_array().unwrap().iter();
        documents.extend(given.map(|answer| json!({ *question: answer })));
    }
    for number in answers[1].1.as_array().unwrap() {
        for text in answers[0].1.as_array().unwrap() {
            documents.push(json!({ "number": number, "text": text }));
        }
        for several in answers[8].1.as_array().unwrap() {
            documents.push(json!({ "number": number, "several": several }));
        }
    }

    let (mut agreed, mut shown) = (0, 0);
    for answers in &documents {
        let response = said(&form, &resource, answers.clone());
        let states = form.states(answers.as_object().unwrap());
        for item in resource["item"].as_array().unwrap() {
            if gaps.contains(&item["linkId"]) {
                assert!(item.get("enableWhen").is_none());
                continue;
            }
            let key = item["linkId"].as_str().unwrap();
            let expected = states.shows(key, 0);
            let enabled = is_enabled(item, None, &response);
            assert_eq!(enabled, expected, "{answers} and {item}");
            agreed += 1;
            shown += usize::from(expected);
        }
    }
    // It says something only if most conditions could be said, and are met as often as not.
    let share = |part: usize, whole: usize| 100 * part / whole;
    assert!(share(gaps.len(), rules.len()) < 45, "{}", gaps.len());
    assert!(
        (30..70).contains(&share(shown, agreed)),
        "{shown} of {agreed}"
    );
}

#[test]
fn a_question_in_a_group_goes_by_its_own_repetition() {
    let form_row = with_fields(json!([
        { "type": "boolean", "key": "reviewing", "label": "Reviewing" },
        { "type": "repeatingGroup", "key": "medicines", "label": "Medicines", "fields": [
            { "type": "boolean", "key": "as_needed", "label": "Only when needed" },
            { "type": "shortText", "key": "why", "label": "For what?", "conditions": [
                { "effect": "show", "when": compare("as_needed", "equals", true) }] },
            { "type": "shortText", "key": "note", "label": "Note", "conditions": [
                { "effect": "hide", "when": compare("reviewing", "notEquals", true) }] }] }]));
    let (resource, gaps) = asked(&form_row);
    assert_eq!(gaps, []);
    let answers = json!({ "reviewing": true, "as_needed": [true, false, null],
                          "why": [null, "Sleep", "Pain"], "note": ["a", "b", null] });
    for reviewing in [true, false] {
        let mut answers = answers.clone();
        answers["reviewing"] = json!(reviewing);
        let response = answered(&form_row, answers.clone());
        let states = compiled(&form_row).states(answers.as_object().unwrap());
        let groups = response["item"].as_array().unwrap().iter().skip(1);
        let mut seen = 0;
        for (at, group) in groups.enumerate() {
            for key in ["as_needed", "why", "note"] {
                let enabled = is_enabled(item(&resource, key), Some(group), &response);
                assert_eq!(enabled, states.shows(key, at), "{key} {at}");
                seen += 1;
            }
        }
        assert_eq!(seen, 9);
    }
}

#[test]
fn a_rule_of_the_standard_that_is_broken_is_noticed() {
    let (whole, _) = asked(&a_form());
    let changed = |path: &str, name: &str, value: Value| {
        let mut resource = whole.clone();
        resource.pointer_mut(path).unwrap()[name] = value;
        broken(&resource)
    };
    for (rule, path, name, value) in [
        ("que-0", "", "name", json!("first-visit")),
        (
            "que-1",
            "/item/0",
            "item",
            json!([{ "linkId": "x", "type": "date" }]),
        ),
        ("que-2", "/item/0", "linkId", json!("intro")),
        ("que-3", "/item/0", "code", json!([{ "code": "x" }])),
        (
            "que-4",
            "/item/8",
            "answerValueSet",
            json!("https://example.org/x"),
        ),
        (
            "que-5",
            "/item/6",
            "answerValueSet",
            json!("https://example.org/x"),
        ),
        ("que-6", "/item/0", "required", json!(false)),
        (
            "que-7",
            "/item/3",
            "enableWhen",
            json!([{ "question": "called", "operator": "exists", "answerString": "x" }]),
        ),
        (
            "que-8",
            "/item/0",
            "initial",
            json!([{ "valueString": "x" }]),
        ),
        ("que-9", "/item/0", "readOnly", json!(true)),
        ("que-10", "/item/6", "maxLength", json!(5)),
        (
            "que-11",
            "/item/8",
            "initial",
            json!([{ "valueString": "never" }]),
        ),
        ("que-12", "/item/3", "enableWhen", json!([{}, {}])),
        (
            "que-13",
            "/item/6",
            "initial",
            json!([{ "valueDate": "2026-01-01" }, { "valueDate": "2026-01-02" }]),
        ),
    ] {
        assert_eq!(changed(path, name, value), [rule]);
    }
}

/// The practice that somebody finds who tries openrunic.
fn demo(table: &str) -> Vec<Value> {
    let file = include_str!("../../../database/seed/demo.jsonl");
    let lines = file.lines().map(|line| {
        let line: Value = serde_json::from_str(line).unwrap();
        line.get(table).cloned()
    });
    lines.flatten().collect()
}

/// An indexed answer as the columns that hold it.
fn columns(indexed: &Indexed) -> Map<String, Value> {
    let columns = match &indexed.value {
        Typed::Text(text) => json!({ "valueText": text }),
        Typed::Number(number) => json!({ "valueNumber": number }),
        Typed::Date(date) => json!({ "valueDate": date }),
        Typed::Boolean(flag) => json!({ "valueBoolean": flag }),
        Typed::Code { code, system } => json!({ "valueCode": code, "valueCodeSystem": system }),
        Typed::Quantity { value, unit } => json!({ "valueQuantity": value, "valueUnit": unit }),
    };
    let mut columns = sent(columns).as_object().unwrap().clone();
    columns.insert("fieldKey".to_owned(), json!(indexed.field_key));
    columns.insert("repeatIndex".to_owned(), json!(indexed.repeat_index));
    columns
}

#[test]
fn the_forms_of_the_demo_practice_work() {
    let definitions = demo("FormDefinition");
    let forms: Vec<(Value, Form)> = definitions
        .iter()
        .map(|definition| {
            let whole = row(definition.clone());
            let form = form(&read(&whole)).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(sent(form.manifest()), definition["promotionManifest"]);
            let (resource, gaps) = questionnaire(&read(&whole), &form, BASE);
            assert_eq!((broken(&sent(resource)), gaps), (vec![], vec![]));
            (definition.clone(), form)
        })
        .collect();

    let mut indexed = Vec::new();
    let submissions = demo("FormSubmission");
    for submission in &submissions {
        let (definition, form) = forms
            .iter()
            .find(|(definition, _)| definition["id"] == submission["formDefinitionId"])
            .unwrap();
        let answers = submission["values"].as_object().unwrap();
        assert_eq!(form.check(answers), Ok(()), "{submission}");
        let read = read(&row(submission.clone()));
        let response = sent(questionnaire_response(&read, form, BASE));
        assert_eq!(response["item"].as_array().unwrap().len(), answers.len());

        for one in form.promote(answers).unwrap() {
            let mut row = columns(&one);
            for (name, value) in [
                ("formSubmissionId", &submission["id"]),
                ("formDefinitionId", &definition["id"]),
                ("patientId", &submission["patientId"]),
                ("definitionKey", &definition["key"]),
                ("definitionVersion", &definition["version"]),
                ("effectiveAt", &submission["effectiveAt"]),
            ] {
                row.insert(name.to_owned(), value.clone());
            }
            indexed.push(Value::Object(row));
        }
    }

    let kept: Vec<_> = demo("FormPromotedValue")
        .into_iter()
        .map(|mut row| {
            // Which row it is and when it was written is not about the answer.
            row.as_object_mut()
                .unwrap()
                .retain(|name, _| !["id", "createdAt"].contains(&name.as_str()));
            row
        })
        .collect();
    assert_eq!(indexed, kept);
    assert!(!forms.is_empty() && submissions.len() >= 10 && kept.len() >= 30);
}
