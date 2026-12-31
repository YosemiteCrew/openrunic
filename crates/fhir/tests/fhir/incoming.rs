use openrunic_fhir::{PatientError, read_patient};
use serde_json::{Value, json};

use crate::support::now;

/// A patient from another system, with the least there can be.
fn from_elsewhere(more: Value) -> Value {
    let mut patient = json!({
        "resourceType": "Patient",
        "identifier": [{ "system": "https://openrunic.org/fhir/sid/mrn", "value": "OR-100482" }],
        "name": [{ "family": "Patientsson", "given": ["Testina"] }],
        "birthDate": "1994-03-02",
    });
    for (name, value) in more.as_object().unwrap() {
        patient[name] = value.clone();
    }
    patient
}

fn columns_of(more: Value) -> Value {
    read_patient(from_elsewhere(more), now()).unwrap()
}

#[test]
fn only_what_was_said_is_read() {
    assert_eq!(
        columns_of(json!({})),
        json!({
            "mrn": "OR-100482",
            "givenName": "Testina",
            "familyName": "Patientsson",
            "birthDate": "1994-03-02",
        })
    );
}

#[test]
fn a_name_that_is_missing_is_there_to_be_refused() {
    let columns = columns_of(json!({ "name": [] }));

    assert_eq!(columns["givenName"], "");
    assert_eq!(columns["familyName"], "");
}

#[test]
fn anything_but_a_patient_is_refused() {
    for other in [
        json!({ "resourceType": "Observation" }),
        json!({}),
        json!(null),
        json!([]),
        json!("Patient"),
    ] {
        assert_eq!(read_patient(other, now()), Err(PatientError::NotAPatient));
    }
    assert_eq!(
        PatientError::NotAPatient.to_string(),
        "a FHIR Patient resource is required"
    );
}

#[test]
fn a_patient_without_a_record_number_is_refused() {
    for identifiers in [
        json!([]),
        json!(null),
        json!([{ "system": "http://hl7.org/fhir/sid/us-ssn", "value": "000-00-0000" }]),
        json!([{ "system": "https://openrunic.org/fhir/sid/mrn" }]),
        json!([{ "system": "https://openrunic.org/fhir/sid/mrn", "value": "" }]),
    ] {
        assert_eq!(
            read_patient(from_elsewhere(json!({ "identifier": identifiers })), now()),
            Err(PatientError::NoRecordNumber)
        );
    }
    assert_eq!(
        PatientError::NoRecordNumber.to_string(),
        "an identifier with system https://openrunic.org/fhir/sid/mrn is required"
    );
}

#[test]
fn a_record_number_is_known_by_its_system_or_else_by_its_kind() {
    let kind = json!({ "coding": [{ "code": "MR" }] });
    let mrn_in =
        |identifiers: Value| columns_of(json!({ "identifier": identifiers }))["mrn"].clone();

    assert_eq!(
        mrn_in(json!([{ "type": kind, "value": "ELSE-1" }])),
        "ELSE-1"
    );
    assert_eq!(
        mrn_in(json!([
            { "type": kind, "value": "ELSE-1" },
            { "system": "https://openrunic.org/fhir/sid/mrn", "value": "OR-1" },
        ])),
        "OR-1"
    );
}

/// The programs that send a list do not promise an order, so the same patient would get another number the
/// next time.
#[test]
fn which_number_is_the_record_number_does_not_depend_on_its_place() {
    let ours = |purpose: &str, value: &str| {
        let system = "https://openrunic.org/fhir/sid/mrn";
        json!({ "use": purpose, "system": system, "value": value })
    };
    let theirs = |purpose: &str, value: &str| {
        let kind = json!({ "coding": [{ "code": "MR" }] });
        json!({ "use": purpose, "type": kind, "value": value })
    };
    let from = |start: &str, mut number: Value| {
        number["period"] = json!({ "start": start });
        number
    };
    let read = |identifiers: Value| {
        read_patient(from_elsewhere(json!({ "identifier": identifiers })), now())
    };

    for (meant, other) in [
        (ours("", "OR-1"), theirs("usual", "ELSE-1")),
        (ours("temp", "OR-1"), theirs("usual", "ELSE-1")),
        (ours("official", "OR-1"), ours("temp", "OR-2")),
        (ours("official", "OR-1"), ours("secondary", "OR-2")),
        (theirs("usual", "ELSE-1"), theirs("temp", "ELSE-2")),
        (theirs("usual", "ELSE-1"), theirs("secondary", "ELSE-2")),
        (theirs("", "ELSE-1"), theirs("secondary", "ELSE-2")),
        (theirs("usual", "ELSE-1"), theirs("old", "ELSE-2")),
        // The same number twice is one number.
        (ours("usual", "OR-1"), ours("official", "OR-1")),
        // One that is only for a time, or beside another, counts when there is no other.
        (theirs("secondary", "ELSE-1"), json!({ "value": "ELSE-2" })),
        (ours("temp", "OR-1"), json!({})),
        // One that is still to come does so too, whatever else it says of itself.
        (ours("", "OR-1"), from("2026-09", ours("", "OR-2"))),
        (ours("temp", "OR-1"), from("2027", ours("official", "OR-2"))),
        (
            theirs("secondary", "ELSE-1"),
            from("2026-08-18", ours("official", "OR-2")),
        ),
        (from("2026-09", ours("", "OR-1")), json!({})),
        // This one has begun.
        (
            from("2026-08-17", ours("", "OR-1")),
            theirs("usual", "ELSE-1"),
        ),
    ] {
        for identifiers in [json!([meant, other]), json!([other, meant])] {
            assert_eq!(read(identifiers).unwrap()["mrn"], meant["value"]);
        }
    }

    // Whoever sent these has not said which of them it is.
    for (one, other) in [
        (ours("", "OR-1"), ours("", "OR-2")),
        (ours("usual", "OR-1"), ours("official", "OR-2")),
        (ours("temp", "OR-1"), ours("secondary", "OR-2")),
        (theirs("", "ELSE-1"), theirs("usual", "ELSE-2")),
        (ours("", "OR-1"), from("2026-08", ours("", "OR-2"))),
        (
            from("2026-09", ours("", "OR-1")),
            from("2027", ours("", "OR-2")),
        ),
    ] {
        for identifiers in [json!([one, other]), json!([other, one])] {
            assert_eq!(
                problems_with(json!({ "identifier": identifiers })),
                [problem(
                    "identifier",
                    "more than one record number, and a chart has one: only that one may have the \
                     system https://openrunic.org/fhir/sid/mrn"
                )]
            );
        }
    }
}

/// What is wrong with a patient, and where.
fn problems_with(more: Value) -> Vec<(String, String)> {
    match read_patient(from_elsewhere(more), now()) {
        Err(PatientError::Refused(issues)) => issues
            .into_iter()
            .map(|issue| (issue.path, issue.message))
            .collect(),
        other => panic!("{other:?}"),
    }
}

fn problem(path: &str, message: &str) -> (String, String) {
    (path.to_owned(), message.to_owned())
}

#[test]
fn a_patient_who_died_and_nobody_says_when_is_refused() {
    assert_eq!(
        problems_with(json!({ "deceasedBoolean": true })),
        [problem(
            "deceasedDateTime",
            "a patient who has died needs a date here"
        )]
    );
    assert_eq!(
        columns_of(json!({ "deceasedBoolean": false })).get("deceasedAt"),
        None
    );
    assert_eq!(
        columns_of(json!({ "deceasedBoolean": true, "deceasedDateTime": "2025" }))["deceasedAt"],
        "2025-01-01T00:00:00Z"
    );
}

/// Which of the two is wrong nobody here can know, and the pages offer nothing more to record on the chart of
/// somebody who has died.
#[test]
fn a_patient_who_is_alive_and_has_a_date_of_death_is_refused() {
    assert_eq!(
        problems_with(json!({ "deceasedBoolean": false, "deceasedDateTime": "2025-06-30" })),
        [problem(
            "deceasedBoolean",
            "this says that the patient is alive, and there is a date of death"
        )]
    );
    // What a program leaves empty says neither.
    let nothing = json!({ "deceasedBoolean": false, "deceasedDateTime": "" });
    assert_eq!(columns_of(nothing), columns_of(json!({})));
}

#[test]
fn a_record_that_another_one_replaced_is_refused() {
    let linked = |kind: &str| {
        let other = json!({ "reference": "Patient/1" });
        json!({ "link": [{ "other": other, "type": kind }] })
    };

    assert_eq!(
        problems_with(linked("replaced-by")),
        [problem(
            "link",
            "another record replaced this one, and that is the one to send"
        )]
    );
    // The others say that there is another record, and this one is still right.
    for kind in ["replaces", "refer", "seealso"] {
        assert_eq!(columns_of(linked(kind)), columns_of(json!({})), "{kind}");
    }
}

#[test]
fn a_patient_whose_meaning_was_changed_is_refused() {
    let unknown = json!([{ "url": "https://example.org/not-a-person", "valueBoolean": true }]);

    assert_eq!(
        problems_with(json!({ "modifierExtension": unknown })),
        [problem(
            "modifierExtension",
            "this changes what the rest of the patient says in a way that is not known here"
        )]
    );
}

#[test]
fn a_date_of_death_starts_when_the_day_does() {
    let moment = |said: &str| columns_of(json!({ "deceasedDateTime": said }))["deceasedAt"].clone();

    assert_eq!(moment("2025"), "2025-01-01T00:00:00Z");
    assert_eq!(moment("2025-06"), "2025-06-01T00:00:00Z");
    assert_eq!(moment("2025-06-30"), "2025-06-30T00:00:00Z");
    assert_eq!(
        moment("2025-06-30T10:00:00+02:00"),
        "2025-06-30T10:00:00+02:00"
    );
}

/// The chart has a place for the sex at birth and says so wherever it shows it. The growth curves go by it.
#[test]
fn the_sex_at_birth_is_the_one_that_was_said_to_be_it() {
    let sex = |gender: &str, birth_sex: &str| {
        let birth_sex = json!({
            "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-birthsex",
            "valueCode": birth_sex,
        });
        let columns = columns_of(json!({ "gender": gender, "extension": [birth_sex] }));
        columns.get("sexAtBirth").cloned()
    };

    let cases = [
        ("female", "M", Some("MALE")),
        ("male", "F", Some("FEMALE")),
        ("female", "OTH", Some("OTHER")),
        ("unknown", "F", Some("FEMALE")),
        ("", "M", Some("MALE")),
        // Where nobody says it, the gender is the next best thing.
        ("female", "", Some("FEMALE")),
        ("female", "UNK", Some("FEMALE")),
        ("female", "X", Some("FEMALE")),
        ("", "UNK", Some("UNKNOWN")),
        ("unknown", "UNK", Some("UNKNOWN")),
        ("nonbinary", "UNK", Some("UNKNOWN")),
        // Neither of them says anything that we have a word for.
        ("nonbinary", "X", None),
        ("", "", None),
    ];
    for (line, (gender, birth_sex, expected)) in (1..).zip(cases) {
        let expected = expected.map(|sex| json!(sex));
        assert_eq!(sex(gender, birth_sex), expected, "line {line}");
    }
}

#[test]
fn the_first_of_several_is_the_one_we_keep() {
    let columns = columns_of(json!({
        "name": [
            { "use": "nickname", "text": "Tess" },
            { "family": "Patientsson", "given": ["Testina", "Q", "R"], "prefix": ["Dr", "Ms"] },
            { "family": "Exempel", "given": ["Provia"] },
        ],
        "telecom": [
            { "system": "phone", "use": "work", "value": "+1-555-0102" },
            { "system": "phone", "use": "mobile" },
            { "system": "phone", "use": "mobile", "value": "+1-555-0100" },
            { "system": "phone", "use": "mobile", "value": "+1-555-0103" },
            { "system": "email", "use": "home", "value": "testina@example.org" },
        ],
        "address": [
            { "line": ["1 Example Street"], "city": "Springfield" },
            { "city": "Shelbyville" },
        ],
    }));

    assert_eq!(
        columns,
        json!({
            "mrn": "OR-100482",
            "givenName": "Testina",
            "familyName": "Patientsson",
            "middleName": "Q",
            "prefix": "Dr",
            "preferredName": "Tess",
            "birthDate": "1994-03-02",
            "email": "testina@example.org",
            "phoneMobile": "+1-555-0100",
            "addressLine1": "1 Example Street",
            "city": "Springfield",
        })
    );
}

#[test]
fn a_code_counts_when_it_is_from_the_list_we_keep() {
    let status_in = |system: &str| {
        columns_of(json!({
            "maritalStatus": { "coding": [{ "system": system, "code": "M" }] },
        }))
        .get("maritalStatusCode")
        .cloned()
    };

    assert_eq!(
        status_in("http://terminology.hl7.org/CodeSystem/v3-MaritalStatus"),
        Some(json!("M"))
    );
    assert_eq!(status_in("https://example.org/marital-status"), None);
}

/// Many programs say nothing in the `use` of an address that somebody moved away from, and only when that was.
#[test]
fn what_has_a_period_that_is_over_is_not_kept() {
    let mrn = "https://openrunic.org/fhir/sid/mrn";
    for (end, is_over) in [
        ("2025", true),
        ("2026", false),
        ("2026-07", true),
        ("2026-08", false),
        ("2026-08-16", true),
        ("2026-08-17", false),
        ("2027-01-01", false),
        // Many a program writes this for never.
        ("9999-12-31", false),
        ("2026-08-17T09:59:59Z", true),
        ("2026-08-17T10:00:00Z", false),
        // It is the same moment as nine o'clock in the time of the server.
        ("2026-08-17T11:00:00+02:00", true),
        ("2026-08-17T11:00:00-02:00", false),
        // Nobody can say when these are, so they are no reason to leave anything out.
        ("2026-08-17T25:00:00Z", false),
        ("12/31/2099", false),
        ("1.8.2026", false),
        ("20260801", false),
        ("2026/08/01", false),
        ("0000", false),
        ("2025-13", false),
        ("2026-00", false),
        ("2025-02-29", false),
        ("2026-08-00", false),
        ("0000-00-00", false),
    ] {
        let period = json!({ "start": "2019-01-01", "end": end });
        let columns = columns_of(json!({
            "identifier": [
                { "system": mrn, "value": "OR-1", "period": period },
                { "system": mrn, "value": if is_over { "OR-2" } else { "OR-1" } },
            ],
            "name": [
                { "family": "Exempel", "given": ["Provia"], "period": period },
                { "family": "Patientsson", "given": ["Testina"] },
            ],
            "telecom": [
                { "system": "phone", "use": "mobile", "value": "555-0101", "period": period },
                { "system": "phone", "use": "mobile", "value": "555-0102" },
            ],
            "address": [
                { "city": "Shelbyville", "period": period },
                { "city": "Springfield", "period": { "start": "2026-08-17" } },
            ],
        }));
        let kept = ["mrn", "familyName", "phoneMobile", "city"].map(|name| &columns[name]);
        let expected = match is_over {
            true => ["OR-2", "Patientsson", "555-0102", "Springfield"],
            false => ["OR-1", "Exempel", "555-0101", "Shelbyville"],
        };
        assert_eq!(kept, expected, "{end}");
    }
}

/// A hospital can send the address to which somebody moves next month before the one where they live.
#[test]
fn what_is_still_to_come_counts_when_there_is_nothing_else() {
    let next = |start: &str| json!({ "city": "Shelbyville", "period": { "start": start } });
    let present = json!({ "city": "Springfield", "period": { "end": "2026-08-31" } });
    let on_the_ward = json!({ "city": "Capital City", "use": "temp" });
    let city = |all: Value| columns_of(json!({ "address": all }))["city"].clone();
    for (start, is_to_come) in [
        ("2027", true),
        ("2026", false),
        ("2026-09", true),
        ("2026-08", false),
        ("2026-08-18", true),
        ("2026-08-17", false),
        ("9999-12-31", true),
        ("2026-08-17T10:00:01Z", true),
        ("2026-08-17T10:00:00Z", false),
        // Nobody can say when that is.
        ("9/1/2026", false),
        ("2026-13", false),
        ("2027-00", false),
        ("2026-09-31", false),
        ("9999-99-99", false),
    ] {
        let expected = if is_to_come {
            "Springfield"
        } else {
            "Shelbyville"
        };
        assert_eq!(city(json!([next(start), present])), expected, "{start}");
        let expected = if is_to_come {
            "Capital City"
        } else {
            "Shelbyville"
        };
        assert_eq!(city(json!([next(start), on_the_ward])), expected, "{start}");
        assert_eq!(city(json!([next(start)])), "Shelbyville", "{start}");
    }
}

#[test]
fn what_is_no_longer_true_is_not_kept() {
    let columns = columns_of(json!({
        "identifier": [
            { "use": "old", "system": "https://openrunic.org/fhir/sid/mrn", "value": "OR-1" },
            { "system": "https://openrunic.org/fhir/sid/mrn", "value": "OR-2" },
        ],
        "name": [
            { "use": "old", "family": "Exempel", "given": ["Provia"] },
            { "use": "maiden", "family": "Beispiel", "given": ["Provia"] },
            { "use": "official", "family": "Patientsson", "given": ["Testina"] },
        ],
        "telecom": [
            { "system": "email", "use": "old", "value": "provia@example.org" },
            { "system": "email", "value": "testina@example.org" },
        ],
        "address": [
            { "use": "old", "city": "Shelbyville" },
            { "use": "home", "city": "Springfield" },
        ],
    }));

    assert_eq!(
        columns,
        json!({
            "mrn": "OR-2",
            "givenName": "Testina",
            "familyName": "Patientsson",
            "birthDate": "1994-03-02",
            "email": "testina@example.org",
            "city": "Springfield",
        })
    );
}

#[test]
fn what_is_only_for_a_time_counts_when_there_is_nothing_else() {
    let system = "https://openrunic.org/fhir/sid/mrn";
    let for_a_time = json!({
        "identifier": [{ "use": "temp", "system": system, "value": "OR-1" }],
        "name": [{ "use": "temp", "family": "Patientsson", "given": ["Baby"] }],
        "telecom": [{ "system": "email", "use": "temp", "value": "ward@example.org" }],
        "address": [{ "use": "temp", "city": "Shelbyville" }],
    });
    let for_good = json!({
        "identifier": { "system": system, "value": "OR-2" },
        "name": { "use": "official", "family": "Patientsson", "given": ["Testina"] },
        "telecom": { "system": "email", "value": "testina@example.org" },
        "address": { "use": "home", "city": "Springfield" },
    });
    let mut both = for_a_time.clone();
    for (list, one) in for_good.as_object().unwrap() {
        both[list].as_array_mut().unwrap().push(one.clone());
    }
    let expected = |number: &str, name: &str, email: &str, city: &str| {
        json!({
            "mrn": number,
            "givenName": name,
            "familyName": "Patientsson",
            "birthDate": "1994-03-02",
            "email": email,
            "city": city,
        })
    };

    assert_eq!(
        columns_of(for_a_time),
        expected("OR-1", "Baby", "ward@example.org", "Shelbyville")
    );
    assert_eq!(
        columns_of(both),
        expected("OR-2", "Testina", "testina@example.org", "Springfield")
    );
}

#[test]
fn a_name_that_is_not_known_keeps_its_place() {
    let columns = columns_of(json!({
        "name": [{ "family": "Patientsson", "given": [null, "Q"], "_given": [{}, null] }],
    }));

    assert_eq!(columns["givenName"], "");
    assert_eq!(columns["middleName"], "Q");
}

#[test]
fn what_a_program_does_not_know_can_be_null_or_empty() {
    let columns = columns_of(json!({
        "active": null,
        "telecom": null,
        "gender": "",
        "deceasedDateTime": "",
        "maritalStatus": null,
        "address": [{ "line": [""], "city": "", "state": null }],
        "communication": [{ "language": null }],
        "extension": [{ "url": null }],
    }));

    assert_eq!(columns, columns_of(json!({})));
}

#[test]
fn a_race_is_only_read_from_where_a_race_is() {
    let part = |url: &str, code: &str| json!({ "url": url, "valueCoding": { "code": code } });
    let race = |parts: Value| {
        json!({
            "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-race",
            "extension": parts,
        })
    };

    assert_eq!(
        columns_of(json!({
            "extension": [
                race(json!([
                    part("ombCategory", "2028-9"),
                    part("detailed", "2034-7"),
                    part("https://example.org/seen-by", "7"),
                    { "url": "text", "valueString": "Asian, Chinese" },
                ])),
                // There can be only one, and a second is somebody's mistake.
                race(json!([part("ombCategory", "2028-9")])),
            ],
        }))["raceCodes"],
        json!(["2028-9", "2034-7"])
    );
}

#[test]
fn everything_in_the_wrong_shape_is_named_at_once() {
    let problems = problems_with(json!({
        "name": { "family": "Patientsson" },
        "telecom": ["+1-555-0100"],
        "address": [{ "line": "1 Example Street", "city": 7 }],
        "extension": [{ "url": 7 }],
        "active": "yes",
        "maritalStatus": "M",
    }));

    assert_eq!(
        problems,
        [
            ("active", "boolean, received string"),
            ("name", "array, received object"),
            ("telecom.0", "object, received string"),
            ("address.0.line", "array, received string"),
            ("address.0.city", "string, received number"),
            ("maritalStatus", "object, received string"),
            ("extension.0.url", "string, received number"),
        ]
        .map(|(path, what)| problem(path, &format!("Invalid input: expected {what}")))
    );
}

#[test]
fn a_refusal_can_be_read_in_one_line() {
    let refused = read_patient(
        from_elsewhere(json!({
            "deceasedBoolean": true,
            "link": [{ "type": "replaced-by" }],
        })),
        now(),
    );

    assert_eq!(
        refused.unwrap_err().to_string(),
        "deceasedDateTime: a patient who has died needs a date here; \
         link: another record replaced this one, and that is the one to send"
    );
}
