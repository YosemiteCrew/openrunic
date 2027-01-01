//! The record of an invented patient, as the API gives it to the portal.

use openrunic_browser_tests::{Answer, Request};
use serde_json::{Value, json};

/// Everything the portal can ask for, by the last part of the address it is asked at.
pub fn record() -> Value {
    let patient = json!({
        "id": id(100482),
        "name": "Testina Patientsson",
        "mrn": "OR-100482",
        "dateOfBirth": "1984-03-11",
    });
    let next = json!({
        "id": id(2041),
        "startsAt": "2026-09-03T09:30:00.000Z",
        "durationMinutes": 20,
        "cancellationSupported": true,
        "rescheduleSupported": true,
        "reason": "Thyroid review",
        "clinician": "Dr. Okafor",
        "department": "Endocrinology",
        "mode": "video",
        "location": null,
        "joinUrl": "https://example.invalid/video/appt-2041",
        "directionsUrl": null,
        "cancelled": false,
        "cancelledReason": null,
    });
    json!({
        "patient": patient,
        "home": {
            "patient": patient,
            "nextAppointment": next,
            "balance": {
                "outstanding": pounds(8450),
                "dueOn": "2026-09-15",
                "statementCount": 2,
            },
            "unreadMessages": 1,
            "appointmentRequestsSupported": true,
            "actionItems": [
                {
                    "id": "action-form-1",
                    "title": "Before your thyroid review",
                    "detail": "Your answers go to Dr. Okafor before the appointment on 3 September.",
                    "href": "/forms",
                    "actionLabel": "Continue the form",
                },
                {
                    "id": "action-form-2",
                    "title": "Contact details check",
                    "detail": "Confirms the phone number and address the practice writes to.",
                    "href": "/forms",
                    "actionLabel": "Start the form",
                },
            ],
        },
        "health-record": health_record(),
        "messages": messages(),
        "appointments": {
            "requestsSupported": true,
            "upcoming": [
                next,
                {
                    "id": id(2052),
                    "startsAt": "2026-09-24T14:00:00.000Z",
                    "durationMinutes": 30,
                    "cancellationSupported": true,
                    "rescheduleSupported": true,
                    "reason": "Blood pressure check",
                    "clinician": "Exampla Testperson",
                    "department": "General practice",
                    "mode": "in-person",
                    "location": "Elmfield Practice, Room 4",
                    "joinUrl": null,
                    "directionsUrl": "https://example.invalid/directions/elmfield",
                    "cancelled": false,
                    "cancelledReason": null,
                },
            ],
            "past": [
                {
                    "id": id(1988),
                    "startsAt": "2026-06-11T11:15:00.000Z",
                    "durationMinutes": 20,
                    "cancellationSupported": true,
                    "rescheduleSupported": true,
                    "reason": "Thyroid review",
                    "clinician": "Dr. Okafor",
                    "department": "Endocrinology",
                    "mode": "in-person",
                    "location": "Elmfield Practice, Room 2",
                    "joinUrl": null,
                    "directionsUrl": null,
                    "cancelled": false,
                    "cancelledReason": null,
                },
                {
                    "id": id(1954),
                    "startsAt": "2026-03-02T08:45:00.000Z",
                    "durationMinutes": 15,
                    "cancellationSupported": true,
                    "rescheduleSupported": true,
                    "reason": "Blood test",
                    "clinician": "Demonstra Fixtureby",
                    "department": "Phlebotomy",
                    "mode": "in-person",
                    "location": "Elmfield Practice, Room 1",
                    "joinUrl": null,
                    "directionsUrl": null,
                    "cancelled": false,
                    "cancelledReason": null,
                },
            ],
        },
        "forms": forms(),
        "statements": statements(),
    })
}

/// What a request of the portal is answered from this record.
pub fn answer(record: &Value, request: &Request) -> Answer {
    // Whether the API can be used at all, which a portal may ask before it says that it cannot.
    if request.address == "/readyz" {
        return Answer::json(200, &json!({ "status": "ok" }));
    }
    let asked = request.address.strip_prefix("/bff/v0/portal/");
    match asked.and_then(|part| record.get(part)) {
        Some(part) => Answer::json(200, part),
        None => Answer::json(404, &json!({ "title": "not-found", "status": 404 })),
    }
}

/// An id as the API gives them.
fn id(number: u32) -> String {
    format!("0192f1a0-0000-7000-8000-{number:012}")
}

/// An amount in pence.
fn pounds(amount: i64) -> Value {
    json!({ "amountMinor": amount, "currency": "GBP" })
}

fn health_record() -> Value {
    json!({
        "problems": [
            {
                "id": id(1),
                "term": "Hypothyroidism",
                "code": "E03.9",
                "plain": "Underactive thyroid",
                "recordedOn": "2023-11-04T00:00:00.000Z",
                "status": "active",
                "isConfirmed": true,
            },
            {
                "id": id(2),
                "term": "Essential hypertension",
                "code": "I10",
                "plain": "High blood pressure with no single known cause",
                "recordedOn": "2024-05-19T00:00:00.000Z",
                "status": "active",
                "isConfirmed": false,
            },
            {
                "id": id(3),
                "term": "Iron deficiency anaemia",
                "code": "D50.9",
                "plain": "Low iron, which can leave you tired",
                "recordedOn": "2022-01-27T00:00:00.000Z",
                "status": "resolved",
                "isConfirmed": true,
            },
        ],
        "medications": [
            {
                "id": id(11),
                "name": "Levothyroxine",
                "plain": "Replaces the thyroid hormone your body makes too little of",
                "strength": 75.0,
                "unit": "micrograms",
                "instruction": "Take one tablet each morning, before food.",
                "prescribedBy": "Dr. Okafor",
                "startedOn": "2023-11-08T00:00:00.000Z",
                "status": "active",
                "endsOn": null,
            },
            {
                "id": id(12),
                "name": "Amlodipine",
                "plain": "Relaxes blood vessels to lower blood pressure",
                "strength": 5.0,
                "unit": "milligrams",
                "instruction": "Take one tablet each evening.",
                "prescribedBy": "Exampla Testperson",
                "startedOn": "2024-05-19T00:00:00.000Z",
                "status": "stopped",
                "endsOn": "2026-03-04",
            },
        ],
        "allergies": [
            {
                "id": id(21),
                "substance": "Penicillin",
                "isCurrent": true,
                "plain": "A common antibiotic",
                "reaction": "Rash and swelling",
                "severity": "severe",
                "recordedOn": "2016-08-02T00:00:00.000Z",
            },
            {
                "id": id(22),
                "substance": "Pollen",
                "isCurrent": false,
                "plain": "Grass and tree pollen in spring and summer",
                "reaction": "Sneezing and itchy eyes",
                "severity": "mild",
                "recordedOn": "2015-04-30T00:00:00.000Z",
            },
        ],
        "immunisations": [
            {
                "id": id(31),
                "vaccine": "Influenza",
                "plain": "Seasonal flu",
                "givenOn": "2025-10-09T00:00:00.000Z",
                "doseQuantity": 0.5,
                "doseUnit": "millilitres",
            },
            {
                "id": id(32),
                "vaccine": "Tetanus, diphtheria and polio",
                "plain": "Three-in-one booster",
                "givenOn": "2019-02-14T00:00:00.000Z",
                "doseQuantity": 1.0,
                "doseUnit": "dose",
            },
        ],
        "documents": [
            {
                "id": id(41),
                "title": "Endocrinology clinic letter",
                "plain": "A summary of your thyroid appointment, written for your GP",
                "addedOn": "2026-06-13T00:00:00.000Z",
                "contentType": "application/pdf",
                "byteSize": 184_320,
            },
            {
                "id": id(42),
                "title": "Blood test report",
                "plain": "The full laboratory report behind your results",
                "addedOn": "2026-06-09T00:00:00.000Z",
                "contentType": "application/pdf",
                "byteSize": 20_480,
            },
        ],
        "results": [
            {
                "id": id(51),
                "name": "Thyroid stimulating hormone",
                "plain": "How hard your body is asking the thyroid to work",
                "value": 6.8,
                "written": null,
                "unit": "mIU/L",
                "referenceRange": "0.4 to 4.0 mIU/L",
                "range": "out-of-range",
                "takenOn": "2026-06-09T00:00:00.000Z",
            },
            {
                "id": id(52),
                "name": "Haemoglobin",
                "plain": "The protein that carries oxygen in your blood",
                "value": 131.0,
                "written": null,
                "unit": "g/L",
                "referenceRange": "120 to 150 g/L",
                "range": "in-range",
                "takenOn": "2026-06-09T00:00:00.000Z",
            },
            {
                "id": id(53),
                "name": "Vitamin D",
                "plain": "Helps your body use calcium for bone strength",
                "value": 20.0,
                "written": "<20",
                "unit": "nmol/L",
                "referenceRange": "",
                "range": "unknown",
                "takenOn": "2026-06-09T00:00:00.000Z",
            },
        ],
    })
}

fn messages() -> Value {
    json!([
        {
            "id": id(61),
            "subject": "Thyroid result",
            "correspondent": "Dr. Okafor",
            "lastMessageAt": "2026-06-14T10:02:00.000Z",
            "unread": true,
            "replySupported": true,
            "messages": [{
                "id": id(71),
                "author": "care-team",
                "authorName": "Dr. Okafor",
                "sentAt": "2026-06-14T10:02:00.000Z",
                "body": "Your thyroid result is a little above the usual range. Your dose may need a \
                         small change. Bring any symptoms you have noticed to the review on 3 \
                         September.",
                "unread": true,
            }],
        },
        {
            "id": id(62),
            "subject": "Repeat prescription",
            "correspondent": "Exampla Testperson",
            "lastMessageAt": "2026-05-28T15:40:00.000Z",
            "unread": false,
            "replySupported": true,
            "messages": [
                {
                    "id": id(72),
                    "author": "patient",
                    "authorName": "Testina Patientsson",
                    "sentAt": "2026-05-27T09:12:00.000Z",
                    "body": "I have two weeks of amlodipine left. Can the repeat be sent to the \
                             pharmacy on Elm Row?",
                    "unread": false,
                },
                {
                    "id": id(73),
                    "author": "care-team",
                    "authorName": "Exampla Testperson",
                    "sentAt": "2026-05-28T15:40:00.000Z",
                    "body": "The repeat has gone to the pharmacy on Elm Row. It is usually ready two \
                             working days later.",
                    "unread": false,
                },
            ],
        },
    ])
}

fn forms() -> Value {
    json!([
        {
            "id": id(81),
            "title": "Before your thyroid review",
            "purpose": "Your answers go to Dr. Okafor before the appointment on 3 September.",
            "dueOn": "2026-09-01",
            "status": "in-progress",
            "editable": true,
            "answers": { "q-1": "Some days" },
            "questions": [
                {
                    "id": "q-1",
                    "prompt": "How often have you felt unusually tired in the last two weeks?",
                    "help": "Pick the answer closest to your experience.",
                    "kind": "single-choice",
                    "options": ["Not at all", "Some days", "Most days", "Every day"],
                },
                {
                    "id": "q-2",
                    "prompt": "Have you missed any doses of levothyroxine?",
                    "kind": "yes-no",
                },
                {
                    "id": "q-3",
                    "prompt": "Is there anything else you want to raise at the appointment?",
                    "help": "Leave this blank if there is nothing.",
                    "kind": "text",
                },
            ],
        },
        {
            "id": id(82),
            "title": "Contact details check",
            "purpose": "Confirms the phone number and address the practice writes to.",
            "dueOn": "2026-09-10",
            "status": "not-started",
            "editable": true,
            "answers": {},
            "questions": [
                {
                    "id": "q-4",
                    "prompt": "Is the phone number ending 4471 still the best number for you?",
                    "kind": "yes-no",
                },
                {
                    "id": "q-5",
                    "prompt": "What address should letters go to?",
                    "help": "Leave this blank to keep the address already on file.",
                    "kind": "text",
                },
            ],
        },
    ])
}

fn statements() -> Value {
    json!([
        {
            "id": id(91),
            "reference": "ST-2026-0418",
            "issuedOn": "2026-06-15T00:00:00.000Z",
            "dueOn": "2026-09-15",
            "status": "due",
            "detailsAvailable": true,
            "paymentAvailable": true,
            "total": pounds(8450),
            "balance": pounds(8450),
            "lines": [
                {
                    "id": "line-1",
                    "description": "Endocrinology appointment with Dr. Okafor",
                    "code": "CONS-30",
                    "quantity": 1.0,
                    "amount": pounds(6500),
                },
                {
                    "id": "line-2",
                    "description": "Blood test, thyroid and full blood count",
                    "code": "LAB-114",
                    "quantity": 1.0,
                    "amount": pounds(1950),
                },
            ],
        },
        {
            "id": id(92),
            "reference": "ST-2026-0233",
            "issuedOn": "2026-03-04T00:00:00.000Z",
            "dueOn": "2026-04-04",
            "status": "credit",
            "detailsAvailable": true,
            "paymentAvailable": true,
            "total": pounds(-1200),
            "balance": pounds(-1200),
            "lines": [{
                "id": "line-3",
                "description": "Refund for an appointment the practice moved",
                "code": "ADJ-02",
                "quantity": 1.0,
                "amount": pounds(-1200),
            }],
        },
    ])
}
