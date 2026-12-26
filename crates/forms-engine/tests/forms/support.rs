//! Forms to test with. Nobody in them exists.

use openrunic_forms_engine::{Answers, CompileError, Definition, Form};
use serde_json::{Value, json};

/// A form with nothing but these fields that matters.
pub fn definition(fields: Value) -> Definition {
    let definition = json!({
        "key": "fixture", "version": 1, "title": "Fixture form", "bindTo": "ENCOUNTER",
        "fields": fields,
    });
    serde_json::from_value(definition).unwrap()
}

pub fn form(fields: Value) -> Form {
    Form::compile(definition(fields)).unwrap()
}

/// What is wrong with a form of these fields.
pub fn mistakes(fields: Value) -> Vec<CompileError> {
    Form::compile(definition(fields)).unwrap_err()
}

pub fn answers(answers: Value) -> Answers {
    match answers {
        Value::Object(answers) => answers,
        other => panic!("answers are one object, not {other}"),
    }
}

/// These answers with some of them changed. Changing one to nothing at all takes it out.
pub fn but(mut answers: Answers, changed: Value) -> Answers {
    answers.extend(self::answers(changed));
    answers
}

/// A rule that shows a field while another one has an answer.
pub fn while_answered(field: &str) -> Value {
    json!([{ "effect": "show", "when":
        { "kind": "presence", "field": field, "operator": "isNotEmpty" } }])
}

/// A rule that shows a field while another one is ticked.
pub fn while_ticked(field: &str) -> Value {
    json!([{ "effect": "show", "when": ticked(field) }])
}

pub fn ticked(field: &str) -> Value {
    json!({ "kind": "compare", "field": field, "operator": "equals", "value": true })
}

/// Every kind of field there is, and one that is indexed of every kind that can be.
pub fn intake() -> Value {
    json!({
        "key": "adult_intake", "version": 3, "title": "Adult intake", "bindTo": "PORTAL",
        "description": "Invented for these tests.",
        "fields": [
            { "key": "about_you", "label": "About you", "type": "sectionHeader", "level": 1 },
            { "key": "intro", "label": "Before you start", "type": "staticText",
              "text": "Answer what you can. Nothing here is compulsory unless it is marked." },
            { "key": "preferred_name", "label": "Preferred name", "required": true,
              "layout": { "columnSpan": 6.0, "density": "compact" },
              "promote": { "searchable": true },
              "type": "shortText", "maxLength": 40, "placeholder": "Testina" },
            { "key": "reason_for_visit", "label": "Reason for visit",
              "type": "longText", "maxLength": 500, "rows": 4 },
            { "key": "weight", "label": "Weight", "helpText": "Without shoes.",
              "promote": { "graphable": true },
              "type": "number", "unit": "kg", "min": 0.0, "max": 400.0, "step": 0.1 },
            { "key": "children", "label": "Children in the household",
              "promote": { "reportable": true },
              "type": "number", "min": 0.0, "max": 20.0, "integer": true },
            { "key": "last_tetanus", "label": "Date of last tetanus booster",
              "promote": { "graphable": true }, "type": "date" },
            { "key": "symptom_onset", "label": "When the symptoms started",
              "promote": { "graphable": true }, "type": "datetime" },
            { "key": "smoking", "label": "Smoking status", "promote": { "searchable": true },
              "type": "singleSelect", "options": [
                  { "value": "never", "label": "Never smoked" },
                  { "value": "former", "label": "Former smoker" },
                  { "value": "current", "label": "Current smoker" }] },
            { "key": "symptoms", "label": "Symptoms in the last week",
              "promote": { "searchable": true },
              "type": "multiSelect", "maxSelected": 3, "options": [
                  { "value": "cough", "label": "Cough" },
                  { "value": "fever", "label": "Fever" },
                  { "value": "breathless", "label": "Shortness of breath" }] },
            { "key": "pregnant", "label": "Currently pregnant",
              "promote": { "searchable": true }, "type": "boolean" },
            { "key": "pain", "label": "Pain right now", "promote": { "graphable": true },
              "type": "scale", "min": 0, "max": 10,
              "minLabel": "None", "maxLabel": "Worst imaginable" },
            { "key": "primary_problem", "label": "Primary problem",
              "promote": { "graphable": true },
              "type": "codedValue", "system": "http://hl7.org/fhir/sid/icd-10-cm",
              "valueSet": "https://openrunic.org/fhir/ValueSet/intake-problems",
              "options": [
                  { "value": "E11.9", "label": "Type 2 diabetes mellitus without complications" },
                  { "value": "J45.909", "label": "Unspecified asthma, uncomplicated" }] },
            { "key": "insurance_card", "label": "Photo of your insurance card",
              "type": "fileReference", "accept": ["image/png", "image/jpeg"] },
            { "key": "consent_signature", "label": "Your signature",
              "layout": { "pageBreakBefore": true },
              "type": "signature", "signerRole": "patient" },
            { "key": "medications", "label": "Current medications",
              "type": "repeatingGroup", "minRepeats": 0, "maxRepeats": 5, "fields": [
                  { "key": "med_name", "label": "Medication", "required": true,
                    "promote": { "searchable": true }, "type": "shortText" },
                  { "key": "med_dose", "label": "Dose", "promote": { "graphable": true },
                    "type": "number", "unit": "mg" },
                  { "key": "med_prn", "label": "Taken as needed", "type": "boolean" }] },
        ],
    })
}

pub fn intake_form() -> Form {
    Form::compile(serde_json::from_value(intake()).unwrap()).unwrap()
}

/// Every question of that form answered.
pub fn filled_in() -> Answers {
    answers(json!({
        "preferred_name": "Testina Patientsson",
        "reason_for_visit": "Annual review",
        "weight": 71.5,
        "children": 2,
        "last_tetanus": "2019-04-12",
        "symptom_onset": "2026-08-01T09:30:00.000Z",
        "smoking": "never",
        "symptoms": ["cough", "fever"],
        "pregnant": false,
        "pain": 3,
        "primary_problem": { "code": "E11.9", "system": "http://hl7.org/fhir/sid/icd-10-cm" },
        "insurance_card": "object://cards/2f1c",
        "consent_signature": "object://signatures/2f1c",
        "med_name": ["Cardiozine", "Pulmovex"],
        "med_dose": [500, 250],
        "med_prn": [false, true],
    }))
}

/// One question opens a second, and that one a third.
pub fn branching() -> Value {
    json!([
        { "type": "boolean", "key": "pregnant", "label": "Currently pregnant" },
        { "type": "shortText", "key": "due_date_note", "label": "Expected due date",
          "required": true, "conditions": while_ticked("pregnant") },
        { "type": "shortText", "key": "midwife", "label": "Midwife",
          "conditions": while_answered("due_date_note") },
    ])
}

/// A list of medicines in which some lines ask for more than others.
pub fn medicines() -> Value {
    json!([
        { "type": "boolean", "key": "reviewing", "label": "Reviewing medications" },
        { "type": "repeatingGroup", "key": "meds", "label": "Medications", "fields": [
            { "type": "boolean", "key": "is_prn", "label": "As needed" },
            { "type": "shortText", "key": "prn_reason", "label": "Reason it is taken as needed",
              "required": true, "conditions": while_ticked("is_prn") },
            { "type": "shortText", "key": "reviewer_note", "label": "Reviewer note",
              "conditions": while_ticked("reviewing") }] },
    ])
}
