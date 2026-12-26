use openrunic_ccda::{Address, Document, Gender, Id, Organisation, Patient, Period, read};

use crate::support::{
    all, at, attribute, day, document_with, empty, look, minimal, one, sample, some, uuid,
};

/// What is read from a document that has nothing but this in its header.
fn header(inside: &str) -> Document {
    read(&format!("<ClinicalDocument>{inside}</ClinicalDocument>"))
        .unwrap()
        .document
}

fn patient(inside: &str) -> Patient {
    header(&format!(
        "<recordTarget><patientRole>{inside}</patientRole></recordTarget>"
    ))
    .patient
}

#[test]
fn round_trips_everything_in_it() {
    for document in [sample(), empty(), minimal()] {
        let read = read(&document.write(&[])).unwrap();
        assert_eq!(read.document, document);
    }
}

#[test]
fn says_what_kind_of_document_it_is() {
    look(&sample().write(&[]), |root| {
        assert_eq!(root.tag_name().namespace(), Some("urn:hl7-org:v3"));
        assert_eq!(root.tag_name().name(), "ClinicalDocument");
        assert_eq!(attribute(one(root, "realmCode"), "code"), Some("US"));
        let kind = one(root, "typeId");
        assert_eq!(attribute(kind, "root"), Some("2.16.840.1.113883.1.3"));
        assert_eq!(attribute(kind, "extension"), Some("POCD_HD000040"));

        let templates: Vec<_> = all(root, "templateId")
            .into_iter()
            .map(|id| (attribute(id, "root").unwrap(), attribute(id, "extension")))
            .collect();
        assert_eq!(
            templates,
            [
                ("2.16.840.1.113883.10.20.22.1.1", None),
                ("2.16.840.1.113883.10.20.22.1.1", Some("2015-08-01")),
                ("2.16.840.1.113883.10.20.22.1.2", None),
                ("2.16.840.1.113883.10.20.22.1.2", Some("2015-08-01")),
            ]
        );

        let code = one(root, "code");
        assert_eq!(attribute(code, "code"), Some("34133-9"));
        assert_eq!(attribute(code, "codeSystem"), Some("2.16.840.1.113883.6.1"));
        let normal = one(root, "confidentialityCode");
        assert_eq!(attribute(normal, "code"), Some("N"));
    });
}

/// The document is in English whatever the patient speaks, and what they speak is about them.
#[test]
fn keeps_the_language_of_the_document_apart_from_the_patient_s() {
    look(&sample().write(&[]), |root| {
        assert_eq!(attribute(one(root, "languageCode"), "code"), Some("en-US"));
        let speaks = "recordTarget/patientRole/patient/languageCommunication/languageCode";
        assert_eq!(attribute(one(root, speaks), "code"), Some("es"));
    });
    look(&minimal().write(&[]), |root| {
        assert_eq!(attribute(one(root, "languageCode"), "code"), Some("en-US"));
        let person = one(root, "recordTarget/patientRole/patient");
        assert!(all(person, "languageCommunication").is_empty());
    });
}

/// A date of birth written as an instant is another day for anybody east or west of UTC, and then it no
/// longer matches the patient at the other end.
#[test]
fn a_date_of_birth_has_no_time_on_it() {
    look(&sample().write(&[]), |root| {
        let birth = one(root, "recordTarget/patientRole/patient/birthTime");
        assert_eq!(attribute(birth, "value"), Some("19940302"));
    });

    let born = |value: &str| {
        let birth = format!(r#"<patient><birthTime value="{value}"/></patient>"#);
        patient(&birth).birth_date
    };
    assert_eq!(born("19940302"), day("1994-03-02"));
    assert_eq!(born("199403022330-0500"), day("1994-03-02"));
    assert_eq!(born("19940302003000+0530"), day("1994-03-02"));
    assert_eq!(born(""), None);
}

/// A receiver goes by where a digit stands and by the zone that is written.
#[test]
fn a_time_is_written_with_all_its_digits_and_in_utc() {
    for (time, written) in [
        ("2026-08-14T09:30:00+05:30", "20260814040000+0000"),
        ("0999-01-02T03:04:05Z", "09990102030405+0000"),
    ] {
        let document = Document {
            effective_at: at(time),
            ..Document::default()
        };
        look(&document.write(&[]), |root| {
            let effective = one(root, "effectiveTime");
            assert_eq!(attribute(effective, "value"), Some(written));
        });
    }
}

/// `199403` is read as the first of the month, which will do to show and not to tell two people apart.
#[test]
fn says_whether_it_knows_the_day_somebody_was_born() {
    let whole = |birth: &str| {
        let xml = format!(
            "<ClinicalDocument><recordTarget><patientRole><patient>{birth}</patient></patientRole></recordTarget></ClinicalDocument>"
        );
        read(&xml).unwrap().has_whole_birth_date
    };
    assert!(whole(r#"<birthTime value="19940302"/>"#));
    assert!(whole(r#"<birthTime value="199403022330-0500"/>"#));
    assert!(!whole(r#"<birthTime value="199403"/>"#));
    assert!(!whole(r#"<birthTime value="1994    "/>"#));
    // As long as a whole one, and only the digits at the start are the date.
    assert!(!whole(r#"<birthTime value="1994-0500"/>"#));
    assert!(!whole(r#"<birthTime value="199403+0000"/>"#));
    assert!(!whole(r#"<birthTime value="1994.0000"/>"#));
    assert!(!whole(r#"<birthTime nullFlavor="UNK"/>"#));
    assert!(!whole(""));
}

/// One identifier finds the person in the system that wrote the document, and the other is the number a
/// person at the other end will look for.
#[test]
fn writes_both_identifiers_of_a_patient() {
    look(&sample().write(&[]), |root| {
        let ids: Vec<_> = all(root, "recordTarget/patientRole/id")
            .into_iter()
            .map(|id| (attribute(id, "root").unwrap(), attribute(id, "extension")))
            .collect();
        assert_eq!(
            ids,
            [
                ("00000000-0000-4000-8000-000000000002", None),
                ("00000000-0000-4000-8000-000000000003", Some("OR-100482")),
            ]
        );
    });
}

/// Other systems write one, two or many, in any order. A social security number is none of ours to call
/// a record number.
#[test]
fn finds_the_record_number_wherever_it_stands() {
    let number = r#"<id root="1.2.3" extension="42"/>"#;
    let itself = r#"<id root="1.2.3.4"/>"#;
    let security = r#"<id root="2.16.840.1.113883.4.1" extension="000-00-0000"/>"#;
    let nothing = r#"<id nullFlavor="UNK"/>"#;
    let read = |ids: &[&str]| {
        let patient = patient(&ids.concat());
        (patient.id, patient.mrn)
    };

    let (id, mrn) = (Some(Id::unique("1.2.3.4")), Some(Id::issued("1.2.3", "42")));
    assert_eq!(read(&[number]), (None, mrn.clone()));
    assert_eq!(read(&[itself]), (id.clone(), None));
    assert_eq!(read(&[itself, number]), (id.clone(), mrn.clone()));
    assert_eq!(read(&[nothing, security, number, itself]), (id, mrn));
    assert_eq!(read(&[security]), (None, None));
    assert_eq!(read(&[nothing]), (None, None));
    assert_eq!(read(&[]), (None, None));

    // A number without an issuer is still a number, and says that it has none.
    let (_, loose) = read(&[r#"<id extension="42"/>"#]);
    assert_eq!(loose, Some(Id::issued("", "42")));
}

#[test]
fn an_identifier_prints_as_one_text() {
    assert_eq!(Id::unique("1.2.3").to_string(), "1.2.3");
    assert_eq!(Id::issued("1.2.3", "42").to_string(), "1.2.3^42");
}

/// "Other" is an answer and "unknown" is the lack of one. A practice that reads the first as the second
/// goes and asks again.
#[test]
fn keeps_another_sex_apart_from_none_recorded() {
    let written = |gender| {
        let mut document = sample();
        document.patient.gender = gender;
        document.write(&[])
    };
    for (gender, code, missing) in [
        (Gender::Male, Some("M"), None),
        (Gender::Female, Some("F"), None),
        (Gender::Other, Some("UN"), None),
        (Gender::Unknown, None, Some("UNK")),
    ] {
        let xml = written(gender);
        assert_eq!(read(&xml).unwrap().document.patient.gender, gender);
        look(&xml, |root| {
            let node = one(
                root,
                "recordTarget/patientRole/patient/administrativeGenderCode",
            );
            assert_eq!(attribute(node, "code"), code);
            assert_eq!(attribute(node, "nullFlavor"), missing);
        });
    }
}

#[test]
fn an_address_is_as_much_of_one_as_is_known() {
    let read = |inside: &str| patient(&format!("<addr>{inside}</addr>")).address;
    assert_eq!(
        read("<streetAddressLine>1 Example Street</streetAddressLine><city>Testville</city>"),
        Some(Address {
            line1: some("1 Example Street"),
            city: some("Testville"),
            ..Address::default()
        })
    );
    assert_eq!(read(""), None);
    assert_eq!(
        read("<city/><streetAddressLine> </streetAddressLine>"),
        None
    );

    // One with nothing in it is unknown. In any other, a street and a city are asked for.
    let mut document = sample();
    document.patient.address = Some(Address {
        line1: some(""),
        city: some("Testville"),
        ..Address::default()
    });
    document.custodian.address = Some(Address::default());
    look(&document.write(&[]), |root| {
        let home = one(root, "recordTarget/patientRole/addr");
        assert_eq!(attribute(home, "use"), Some("HP"));
        assert_eq!(home.children().filter(|node| node.is_element()).count(), 2);
        let street = one(home, "streetAddressLine");
        assert_eq!(attribute(street, "nullFlavor"), Some("UNK"));
        assert_eq!(one(home, "city").text(), Some("Testville"));
        let practice = one(
            root,
            "custodian/assignedCustodian/representedCustodianOrganization/addr",
        );
        assert_eq!(attribute(practice, "nullFlavor"), Some("UNK"));
    });
}

#[test]
fn a_practice_is_at_work_and_a_patient_is_not() {
    look(&sample().write(&[]), |root| {
        let practice = one(
            root,
            "custodian/assignedCustodian/representedCustodianOrganization",
        );
        assert_eq!(attribute(one(practice, "telecom"), "use"), Some("WP"));
        assert_eq!(attribute(one(practice, "addr"), "use"), Some("WP"));

        let telecoms: Vec<_> = all(root, "recordTarget/patientRole/telecom")
            .into_iter()
            .map(|telecom| {
                (
                    attribute(telecom, "use"),
                    attribute(telecom, "value").unwrap(),
                )
            })
            .collect();
        assert_eq!(
            telecoms,
            [
                (Some("MC"), "tel:+15550100"),
                (None, "mailto:testina@example.invalid"),
            ]
        );
    });
}

#[test]
fn a_telephone_number_and_an_email_address_are_told_apart() {
    let read = |telecoms: &str| {
        let patient = patient(telecoms);
        (patient.phone, patient.email)
    };
    let phone = r#"<telecom value="tel: +1(555)0100"/>"#;
    let email = r#"<telecom value="mailto:testina@example.invalid"/>"#;
    let other = r#"<telecom value="telex:1"/><telecom value="fax:2"/><telecom nullFlavor="UNK"/>"#;
    let both = (some("+1(555)0100"), some("testina@example.invalid"));
    assert_eq!(read(&[email, phone].concat()), both);
    assert_eq!(read(&[other, phone, email].concat()), both);
    assert_eq!(read(other), (None, None));
    // One that was left blank does not stand in the way of one that was not.
    let blank = r#"<telecom value="tel:"/><telecom value="mailto: "/>"#;
    assert_eq!(read(&[blank, phone, email].concat()), both);
    assert_eq!(read(blank), (None, None));

    // A blank field is not a number to call.
    let mut document = sample();
    document.patient.phone = some("");
    document.patient.email = some("");
    look(&document.write(&[]), |root| {
        let telecom = one(root, "recordTarget/patientRole/telecom");
        assert_eq!(attribute(telecom, "nullFlavor"), Some("UNK"));
    });
}

/// An author has a number of their own and may have others from elsewhere. Only one kind is an NPI.
#[test]
fn an_npi_is_told_by_who_gives_them_out() {
    let author = |ids: &str| {
        let assigned = format!("<author><assignedAuthor>{ids}</assignedAuthor></author>");
        header(&assigned).author
    };
    let staff = r#"<id root="1.2.3" extension="staff-7"/>"#;
    let npi = r#"<id root="2.16.840.1.113883.4.6" extension="1234567893"/>"#;
    assert_eq!(author(staff).npi, None);
    assert_eq!(author(staff).id, Some(Id::issued("1.2.3", "staff-7")));
    assert_eq!(author(&[staff, npi].concat()).npi, some("1234567893"));
    // One known only by it has no number of the practice's own.
    assert_eq!(author(&[npi, staff].concat()).id, author(staff).id);
    assert_eq!(author(npi).id, None);

    let mut document = sample();
    document.author.npi = some("");
    look(&document.write(&[]), |root| {
        assert_eq!(all(root, "author/assignedAuthor/id").len(), 1);
    });
}

/// Both ends are asked for, so one that is not known says so.
#[test]
fn the_care_it_covers_always_has_two_ends() {
    let ends = |document: &Document| {
        look(&document.write(&[]), |root| {
            let event = one(root, "documentationOf/serviceEvent");
            assert_eq!(attribute(event, "classCode"), Some("PCPR"));
            ["low", "high"].map(|end| {
                let end = one(event, &format!("effectiveTime/{end}"));
                attribute(end, "value")
                    .or_else(|| attribute(end, "nullFlavor"))
                    .unwrap()
                    .to_owned()
            })
        })
    };
    let mut document = sample();
    assert_eq!(
        ends(&document),
        ["20260101000000+0000", "20260814000000+0000"]
    );

    document.covering_period = Some(Period {
        start: at("2026-01-01").unwrap(),
        end: None,
    });
    assert_eq!(ends(&document), ["20260101", "UNK"]);
    let read = read(&document.write(&[])).unwrap().document;
    assert_eq!(read.covering_period, document.covering_period);

    assert_eq!(ends(&minimal()), ["UNK", "UNK"]);
}

/// The standard asks for these. The chart may well have them, so the document does not say that nobody
/// knows.
#[test]
fn says_that_it_does_not_carry_what_it_does_not_carry() {
    look(&sample().write(&[]), |root| {
        for path in [
            "recordTarget/patientRole/patient/raceCode",
            "recordTarget/patientRole/patient/ethnicGroupCode",
            "author/assignedAuthor/addr",
            "author/assignedAuthor/telecom",
        ] {
            assert_eq!(attribute(one(root, path), "nullFlavor"), Some("NI"));
        }
    });
}

#[test]
fn a_document_with_nothing_in_it_is_read_as_one() {
    let import = read(&document_with("")).unwrap();
    let expected = Document {
        id: Some(Id::unique("1.2.3")),
        ..Document::default()
    };
    assert_eq!(import.document, expected);
    assert_eq!(import.document.custodian, Organisation::default());
    assert_eq!(uuid(7).unwrap().extension, None);
}

/// Everything else in a document can be wrong and reported. A header that says who it is about, or when,
/// in a date that is not one is not something to build on.
#[test]
fn a_date_in_it_that_is_not_one_refuses_the_document() {
    for (inside, message) in [
        (
            r#"<effectiveTime value="yesterday"/>"#,
            "Cannot read yesterday as an HL7 timestamp. (at offset 18)",
        ),
        (
            r#"<recordTarget><patientRole><patient><birthTime value="20260230"/></patient></patientRole></recordTarget>"#,
            "Cannot read 20260230 as an HL7 timestamp: the fields are out of range. (at offset 54)",
        ),
        (
            r#"<documentationOf><serviceEvent><effectiveTime><low value="2026"/><high value="20261301"/></effectiveTime></serviceEvent></documentationOf>"#,
            "Cannot read 20261301 as an HL7 timestamp: the fields are out of range. (at offset 83)",
        ),
    ] {
        let xml = format!("<ClinicalDocument>{inside}</ClinicalDocument>");
        assert_eq!(read(&xml).unwrap_err().to_string(), message);
    }
}
