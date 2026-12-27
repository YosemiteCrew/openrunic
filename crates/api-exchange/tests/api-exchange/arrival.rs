//! A document from another practice: what is said about it, and that nothing else happens.

use openrunic_api_core::testing::{Answered, Demo, Person};
use openrunic_api_exchange::{
    arrival::{
        ComparedBy, DocumentPreview, Identity, IdentityDifference, IdentityStatus, RejectionKind,
        RejectionReason, SectionStatus,
    },
    chart_summary::ChartSummary,
    path,
};
use openrunic_ccda as ccda;
use openrunic_database::{
    Filter,
    tables::{
        clinical::{AllergyIntolerance, Condition, MedicationStatement},
        registration::{Document, Patient},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, demo, detail, entries, newcomer, noted, site, takes_care};

async fn arrives(person: &Person<'_>, document: &str) -> Answered {
    let body = json!({ "document": document });
    person.post(path::READ_SUMMARY, &body).await
}

async fn preview(person: &Person<'_>, document: &str) -> DocumentPreview {
    let answer = arrives(person, document).await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json().unwrap()
}

/// A patient of this practice, and the document that it would send about them.
async fn known(demo: &Demo) -> (Patient, String) {
    let springfield = site(demo, "SPR").await;
    let details = json!({ "mrn": "T-1001", "primaryFacilityId": springfield });
    let patient = newcomer(demo, details).await;
    takes_care(demo, demo.signed_in_as("clinician").user, patient.id).await;
    let allergy = json!({
        "patientId": patient.id,
        "substanceDisplay": "Penicillin",
        "substanceCode": "7980",
        "substanceCodeSystem": "http://www.nlm.nih.gov/research/umls/rxnorm",
        "reactionText": "Anaphylaxis",
    });
    demo.insert::<AllergyIntolerance>(&allergy).await.unwrap();
    let problem = json!({ "patientId": patient.id, "code": "E11.9", "display": "Type 2 diabetes" });
    demo.insert::<Condition>(&problem).await.unwrap();
    let medicine = json!({
        "patientId": patient.id,
        "display": "Metformin 500 mg",
        "sigText": "One tablet twice daily",
        "status": "ON_HOLD",
    });
    demo.insert::<MedicationStatement>(&medicine).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let summary = clinician.get(&path::chart_summary(patient.id)).await;
    (patient, summary.json::<ChartSummary>().unwrap().document)
}

/// A document of another practice about this person.
fn from_elsewhere(patient: ccda::Patient) -> String {
    let document = ccda::Document {
        id: Some(ccda::Id::issued("2.16.840.1.113883.19.5", "DOC-9")),
        title: "Summary".to_owned(),
        custodian: ccda::Organisation {
            id: Some(ccda::Id::unique("2.16.840.1.113883.19.5.1")),
            name: "Example Clinic Elsewhere".to_owned(),
            ..ccda::Organisation::default()
        },
        patient,
        ..ccda::Document::default()
    };
    document.write(&[])
}

#[tokio::test]
async fn somebody_is_told_everything_that_is_in_it() {
    let demo = demo().await;
    let (_, document) = known(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let preview = preview(&clinician, &document).await;

    assert_eq!(preview.source.sha256.len(), 64);
    assert_eq!(preview.custodian, preview.provenance.custodian_name);
    assert_eq!(preview.effective_at, preview.provenance.effective_at);
    assert!(
        preview.effective_at.ends_with('Z'),
        "{}",
        preview.effective_at
    );
    let springfield = site(&demo, "SPR").await.to_string();
    assert_eq!(preview.provenance.custodian_id, springfield);
    assert!(Uuid::try_parse(&preview.provenance.document_id).is_ok());
    let author = demo.principal("clinician");
    assert_eq!(preview.provenance.author_id, author.subject);
    assert_eq!(preview.provenance.author_name, "Adaeze Okafor");
    let patient = serde_json::to_value(&preview.patient).unwrap();
    let expected = json!({
        "mrn": "T-1001",
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    assert_eq!(patient, expected);

    let expected = json!({
        "allergies": 1, "medications": 1, "problems": 1, "results": 0, "vitals": 0,
        "immunisations": 0, "encounters": 0, "plan": 0, "socialHistory": 0,
    });
    assert_eq!(serde_json::to_value(&preview.counts).unwrap(), expected);
    let expected = json!({
        "sourceSections": 9, "supportedSections": 9, "absentSections": 0,
        "unsupportedSections": 0, "duplicateSections": 0, "sourceEntries": 3,
        "mappedEntries": 3, "rejectedEntries": 0, "unidentifiedEntries": 0,
    });
    assert_eq!(serde_json::to_value(preview.totals).unwrap(), expected);
    let sections: Vec<_> = preview
        .sections
        .iter()
        .map(|section| {
            (
                section.name.as_str(),
                section.status,
                section.mapped_entries,
            )
        })
        .collect();
    let empty = |name| (name, SectionStatus::Empty, 0);
    let expected = [
        ("allergies", SectionStatus::Mapped, 1),
        ("medications", SectionStatus::Mapped, 1),
        ("problems", SectionStatus::Mapped, 1),
        empty("results"),
        empty("vitals"),
        empty("immunisations"),
        empty("encounters"),
        empty("plan"),
        empty("socialHistory"),
    ];
    for expected in expected {
        assert!(sections.contains(&expected), "{expected:?} in {sections:?}");
    }
    assert_eq!(sections.len(), 9);

    let expected = json!([{
        "substance": {
            "code": "7980",
            "codeSystem": "2.16.840.1.113883.6.88",
            "display": "Penicillin",
        },
        "reaction": "Anaphylaxis",
        "status": "active",
    }]);
    assert_eq!(serde_json::to_value(&preview.allergies).unwrap(), expected);
    let expected = json!([{
        "medication": { "display": "Metformin 500 mg" },
        "sig": "One tablet twice daily",
        "status": "suspended",
    }]);
    assert_eq!(
        serde_json::to_value(&preview.medications).unwrap(),
        expected
    );
    assert_eq!(preview.problems[0].status, "active");
    assert_eq!(preview.problems[0].problem.code.as_deref(), Some("E11.9"));
    assert_eq!(
        (preview.rejections.len(), preview.unidentified.len()),
        (0, 0)
    );
}

/// Somebody may look into the same document again a week later, and has to find the same.
#[tokio::test]
async fn the_same_document_says_the_same_again_and_writes_nothing() {
    let demo = demo().await;
    let (patient, document) = known(&demo).await;
    let kept = async || {
        let theirs = Filter::default().is("patientId", patient.id);
        let everything = Filter::default();
        (
            demo.rows::<Condition>(&theirs).await.unwrap(),
            demo.rows::<AllergyIntolerance>(&theirs).await.unwrap(),
            demo.rows::<MedicationStatement>(&theirs).await.unwrap(),
            demo.rows::<Document>(&everything).await.unwrap(),
            demo.rows::<Patient>(&everything).await.unwrap(),
        )
    };
    let before = kept().await;
    let clinician = demo.signed_in_as("clinician");
    let first = preview(&clinician, &document).await;
    assert_eq!(preview(&clinician, &document).await, first);
    assert_eq!(kept().await, before);

    let read = entries(&demo, "ccd.parsed").await;
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].target_type, "Document");
    assert_eq!(read[0].target_id, Some(first.source.sha256));
    // Whose document it is has not been decided by anybody.
    assert_eq!(read[0].patient_id, None);
    let expected = json!({
        "custodian": first.custodian,
        "mrn": "T-1001",
        "counts": first.counts,
        "totals": first.totals,
        "identity": "not-checked",
    });
    assert_eq!(noted(&read[0]), expected);
}

/// The trail is kept for as long as the practice is there, and this comes from outside.
#[tokio::test]
async fn the_trail_keeps_no_more_of_a_name_than_a_name_needs() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let long = "n".repeat(10_000);
    let document = from_elsewhere(ccda::Patient {
        mrn: Some(ccda::Id::issued("2.16.840.1.113883.19.5.1", long.as_str())),
        ..ccda::Patient::default()
    });
    let document = document.replace("Example Clinic Elsewhere", &long);
    let preview = preview(&clinician, &document).await;
    assert_eq!((&preview.custodian, &preview.patient.mrn), (&long, &long));
    let entry = noted(&entries(&demo, "ccd.parsed").await.pop().unwrap());
    let kept = json!("n".repeat(2_000));
    assert_eq!((&entry["custodian"], &entry["mrn"]), (&kept, &kept));
}

/// A number that is the same is no proof. Every practice has a patient 1001.
#[tokio::test]
async fn it_is_said_whether_the_patient_is_known_and_not_which_one_it_would_be() {
    let demo = demo().await;
    let (_, document) = known(&demo).await;
    let springfield = site(&demo, "SPR").await.to_string();
    let elsewhere = Uuid::now_v7().to_string();
    let practice = demo.practice.to_string();
    let twin = newcomer(&demo, json!({ "mrn": "T-2002", "givenName": " exampla " })).await;
    assert_eq!(twin.mrn, "T-2002");
    let admin = demo.signed_in_as("admin");

    use IdentityDifference::{BirthDate, FamilyName, GivenName};
    use IdentityStatus::{Conflict, Insufficient, Match, NoMatch};
    let ids = |issuer: &str, mrn: &str| {
        (
            format!("root=\"{springfield}\" extension=\"T-1001\""),
            format!("root=\"{issuer}\" extension=\"{mrn}\""),
        )
    };
    let change = |from: &str, to: &str| (from.to_owned(), to.to_owned());
    let birth = |to: &str| {
        change(
            "<birthTime value=\"19900203\"",
            &format!("<birthTime value=\"{to}\""),
        )
    };
    for (changes, status, differences) in [
        (vec![], Match, vec![]),
        (vec![ids(&practice, "T-1001")], Match, vec![]),
        // Capitals and blanks are no difference between two people.
        (vec![ids(&practice, "T-2002")], Match, vec![]),
        (vec![ids(&practice, "T-3003")], NoMatch, vec![]),
        (vec![ids(&elsewhere, "T-1001")], Insufficient, vec![]),
        (
            vec![ids("2.16.840.1.113883.19.5", "T-1001")],
            Insufficient,
            vec![],
        ),
        (vec![ids(&practice, " ")], Insufficient, vec![]),
        (vec![birth("1990")], Insufficient, vec![]),
        (vec![birth("19900204")], Conflict, vec![BirthDate]),
        (
            vec![change("<family>Newcomer<", "<family>Different<")],
            Conflict,
            vec![FamilyName],
        ),
        (
            vec![
                change("<given>Exampla<", "<given>Testina<"),
                change("<family>Newcomer<", "<family>Different<"),
                birth("19910203"),
            ],
            Conflict,
            vec![GivenName, FamilyName, BirthDate],
        ),
    ] {
        let mut changed = document.clone();
        for (from, to) in &changes {
            assert!(changed.contains(from.as_str()), "{from} in {changed}");
            changed = changed.replace(from.as_str(), to);
        }
        let compared_by = if status == Insufficient {
            ComparedBy::None
        } else {
            ComparedBy::Mrn
        };
        let expected = Identity {
            status,
            compared_by,
            differences,
        };
        let found = preview(&admin, &changed).await.identity;
        assert_eq!(found, expected, "{changes:?}");
        let written = entries(&demo, "ccd.parsed").await.pop().unwrap();
        assert_eq!(noted(&written)["identity"], json!(status), "{changes:?}");
    }
}

/// "Nobody has this number" would tell them that somebody has it whom they may not see, as soon as it is
/// not said.
#[tokio::test]
async fn whoever_may_not_see_every_patient_is_not_told_whether_one_is_known() {
    let demo = demo().await;
    let (_, document) = known(&demo).await;
    let not_checked = Identity {
        status: IdentityStatus::NotChecked,
        compared_by: ComparedBy::None,
        differences: Vec::new(),
    };
    for role in ["clinician", "front-desk"] {
        let person = demo.signed_in_as(role);
        assert_eq!(
            preview(&person, &document).await.identity,
            not_checked,
            "{role}"
        );
    }
}

/// Nobody else's patients come into it, whatever the number.
#[tokio::test]
async fn a_patient_of_another_practice_is_not_known_here() {
    let (demo, other) = (demo().await, crate::support::demo().await);
    let (_, document) = known(&demo).await;
    let there = newcomer(&other, json!({ "mrn": "T-4004" })).await;
    let changed = document.replace("extension=\"T-1001\"", "extension=\"T-4004\"");
    let admin = demo.signed_in_as("admin");
    let identity = preview(&admin, &changed).await.identity;
    assert_eq!(identity.status, IdentityStatus::NoMatch, "{}", there.mrn);

    // Its own number for the practice is not one of ours either.
    let own = other.practice.to_string();
    let springfield = site(&demo, "SPR").await.to_string();
    if own != demo.practice.to_string() {
        let changed = document.replace(&springfield, &own);
        let identity = preview(&admin, &changed).await.identity;
        assert_eq!(identity.status, IdentityStatus::Insufficient);
    }
}

#[tokio::test]
async fn what_a_document_does_not_say_is_empty() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let document = from_elsewhere(ccda::Patient {
        given_name: "Somebody".to_owned(),
        ..ccda::Patient::default()
    });
    let preview = preview(&clinician, &document).await;
    let patient = serde_json::to_value(&preview.patient).unwrap();
    let expected = json!({ "mrn": "", "givenName": "Somebody", "familyName": "", "birthDate": "" });
    assert_eq!(patient, expected);
    let provenance = serde_json::to_value(&preview.provenance).unwrap();
    let expected = json!({
        "documentId": "2.16.840.1.113883.19.5^DOC-9",
        "custodianId": "2.16.840.1.113883.19.5.1",
        "custodianName": "Example Clinic Elsewhere",
        "authorId": "", "authorName": "", "effectiveAt": "",
    });
    assert_eq!(provenance, expected);
    assert_eq!(preview.identity.status, IdentityStatus::Insufficient);
}

#[tokio::test]
async fn a_day_stays_a_day() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let document = "<ClinicalDocument xmlns=\"urn:hl7-org:v3\"><id root=\"x\"/>\
        <effectiveTime value=\"20260813\"/></ClinicalDocument>";
    assert_eq!(
        preview(&clinician, document).await.effective_at,
        "2026-08-13"
    );
}

/// A medicine that was stopped must not look like one that is taken.
#[tokio::test]
async fn it_is_said_whether_something_goes_on() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let medicine = |status| ccda::Medication {
        id: None,
        medication: ccda::CodedValue::named("Placeholder tablet"),
        sig: None,
        status,
        start: None,
        end: None,
    };
    let states = [
        ccda::Status::Active,
        ccda::Status::Suspended,
        ccda::Status::Aborted,
        ccda::Status::Completed,
    ];
    let document = ccda::Document {
        id: Some(ccda::Id::unique("2.16.840.1.113883.19.5")),
        medications: states.map(medicine).into(),
        ..ccda::Document::default()
    };
    let preview = preview(&clinician, &document.write(&[])).await;
    let said: Vec<_> = preview
        .medications
        .iter()
        .map(|one| one.status.as_str())
        .collect();
    assert_eq!(said, ["active", "suspended", "aborted", "completed"]);
}

/// Otherwise it would look as if the other practice knew of no allergies.
#[tokio::test]
async fn a_section_of_which_nothing_could_be_read_is_not_an_empty_one() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let document = r#"<ClinicalDocument xmlns="urn:hl7-org:v3"><id root="x"/>
      <component><structuredBody><component><section>
        <code code="48765-2" codeSystem="2.16.840.1.113883.6.1"/>
        <entry><observation/></entry>
      </section></component></structuredBody></component>
    </ClinicalDocument>"#;
    let preview = preview(&clinician, document).await;
    let allergies = preview
        .sections
        .iter()
        .find(|section| section.name == "allergies")
        .unwrap();
    assert_eq!(allergies.status, SectionStatus::Rejected);
    assert_eq!(
        (allergies.mapped_entries, allergies.rejected_entries),
        (0, 1)
    );
}

/// Somebody has to look at each of these. A number would hide which they are.
#[tokio::test]
async fn what_could_not_be_read_is_named_and_can_be_found() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let document = r#"<ClinicalDocument xmlns="urn:hl7-org:v3">
      <id root="x"/>
      <component><structuredBody>
        <component><section>
          <code code="48765-2" codeSystem="2.16.840.1.113883.6.1"/>
          <entry><act classCode="ACT" moodCode="EVN"><id root="a-1"/></act></entry>
          <entry><observation/></entry>
        </section></component>
        <component><section>
          <code code="99999-9"/><title>Unsupported history</title><entry><act/></entry>
        </section></component>
        <component><section><code code="48765-2" codeSystem="2.16.840.1.113883.6.1"/></section></component>
      </structuredBody></component>
    </ClinicalDocument>"#;
    let preview = preview(&clinician, document).await;
    let entry = document.find("<entry>").unwrap();
    assert_eq!(preview.unidentified.len(), 1);
    assert_eq!(preview.unidentified[0].section, "allergies");
    assert_eq!(preview.unidentified[0].display, "Unknown substance");
    assert_eq!(preview.unidentified[0].source_offset, Some(entry));

    let rejected: Vec<_> = preview
        .rejections
        .iter()
        .map(|one| {
            (
                one.kind,
                one.section.as_str(),
                one.reason,
                one.source_offset,
            )
        })
        .collect();
    let section = |code: &str| {
        let at = document.rfind(code).unwrap();
        document[..at].rfind("<section>")
    };
    let expected = [
        (
            RejectionKind::Entry,
            "allergies",
            RejectionReason::UnmappedEntry,
            document.find("<entry><observation/>"),
        ),
        (
            RejectionKind::Section,
            "99999-9",
            RejectionReason::UnsupportedSection,
            section("99999-9"),
        ),
        (
            RejectionKind::Section,
            "allergies",
            RejectionReason::DuplicateSection,
            section("48765-2"),
        ),
    ];
    assert_eq!(rejected, expected);
    let statuses: Vec<_> = preview
        .sections
        .iter()
        .filter(|section| section.status != SectionStatus::Absent)
        .map(|section| {
            (
                section.status,
                section.source_entries,
                section.rejected_entries,
            )
        })
        .collect();
    assert!(
        statuses.contains(&(SectionStatus::Partial, 2, 1)),
        "{statuses:?}"
    );
    assert!(
        statuses.contains(&(SectionStatus::Unsupported, 1, 1)),
        "{statuses:?}"
    );
    assert!(
        statuses.contains(&(SectionStatus::Duplicate, 0, 0)),
        "{statuses:?}"
    );
    let totals = preview.totals;
    assert_eq!(
        (totals.absent_sections, totals.unsupported_sections),
        (8, 1)
    );
    assert_eq!(
        (totals.duplicate_sections, totals.unidentified_entries),
        (1, 1)
    );
}

#[tokio::test]
async fn something_that_is_no_summary_is_refused_with_the_place() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for (document, said) in [
        ("<ClinicalDocument><unclosed>", "(at offset 28)"),
        (
            "<?xml version=\"1.0\"?>\n<!DOCTYPE foo [<!ENTITY x SYSTEM \"file:///nowhere\">]>\n\
             <ClinicalDocument><title>&x;</title></ClinicalDocument>",
            "DOCTYPE",
        ),
        ("<Bundle/>", "ClinicalDocument"),
    ] {
        let answer = arrives(&clinician, document).await;
        assert_eq!(answer.status, 400, "{answer}");
        let detail = detail(&answer);
        assert!(
            detail.starts_with("This document could not be read. "),
            "{detail}"
        );
        assert!(detail.contains(said), "{detail}");
    }
    assert_eq!(entries(&demo, "ccd.parsed").await, []);
}

#[tokio::test]
async fn only_the_document_itself_is_taken() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let too_long = "x".repeat(ccda::MAX_LENGTH + 1);
    let refused = async |body: Value| {
        let answer = clinician.post(path::READ_SUMMARY, &body).await;
        assert_eq!(answer.status, 422, "{answer}");
        complaints(&answer)
    };
    let complaint = refused(json!({ "document": "" })).await;
    assert_eq!(
        complaint,
        ["document: Too small: expected string to have >=1 characters"]
    );
    let complaint = refused(json!({ "document": too_long })).await;
    assert_eq!(
        complaint,
        ["document: Too big: expected string to have <=8000000 characters"]
    );
    let complaint = refused(json!({ "document": "<x/>", "artifactPath": "../../x.xml" })).await;
    assert_eq!(complaint, [": Unrecognized key: \"artifactPath\""]);
    let longest = "x".repeat(ccda::MAX_LENGTH);
    assert_eq!(arrives(&clinician, &longest).await.status, 400);
}
