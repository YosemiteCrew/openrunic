use openrunic_ccda::{
    Allergy, CodedValue, Gap, Id, Import, Problem, Rejection, RejectionKind, RejectionReason,
    SectionAccount, SectionName, SectionStatus, Status, Totals, Unidentified, read,
};

use crate::support::{
    allergy, day, document_with, empty, import, minimal, problem, sample, section, some,
};

/// The element an entry of each of the nine sections holds, by the code of the section.
const STATEMENTS: [(&str, &str); 9] = [
    ("48765-2", "act"),
    ("10160-0", "substanceAdministration"),
    ("11450-4", "act"),
    ("30954-2", "organizer"),
    ("8716-3", "organizer"),
    ("11369-6", "substanceAdministration"),
    ("46240-8", "encounter"),
    ("18776-5", "act"),
    ("29762-2", "observation"),
];

/// The only section of the nine that the document has, and whether anything was read from it.
fn only_section(import: &Import) -> (&SectionAccount, bool) {
    let mut there = import.sections.iter().filter(|one| {
        one.status != SectionStatus::Absent && one.status != SectionStatus::Unsupported
    });
    let section = there.next().unwrap();
    assert_eq!(there.next(), None);
    let document = &import.document;
    let read = [
        document.allergies.len(),
        document.medications.len(),
        document.problems.len(),
        document.results.len(),
        document.vitals.len(),
        document.immunisations.len(),
        document.encounters.len(),
        document.plan.len(),
        document.social_history.len(),
    ];
    (section, read.iter().sum::<usize>() > 0)
}

fn account<'a>(import: &'a Import, name: &str) -> &'a SectionAccount {
    import
        .sections
        .iter()
        .find(|section| section.name == name)
        .unwrap()
}

/// How many entries a section has, how many were read and how many were not.
fn counts(section: &SectionAccount) -> (usize, usize, usize) {
    (
        section.source_entries,
        section.mapped_entries,
        section.rejected_entries,
    )
}

#[test]
fn accounts_for_everything_in_a_document_of_ours() {
    let import = read(&sample().write(&[])).unwrap();
    assert_eq!(
        import.totals(),
        Totals {
            source_sections: 9,
            supported_sections: 9,
            source_entries: 14 - 1,
            mapped_entries: 14 - 1,
            ..Totals::default()
        }
    );
    let names: Vec<_> = import
        .sections
        .iter()
        .map(|section| {
            (
                section.name.as_str(),
                section.status,
                section.source_entries,
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("allergies", SectionStatus::Mapped, 3),
            ("medications", SectionStatus::Mapped, 2),
            ("problems", SectionStatus::Mapped, 2),
            ("results", SectionStatus::Mapped, 1),
            ("vitals", SectionStatus::Mapped, 1),
            ("immunisations", SectionStatus::Mapped, 1),
            ("encounters", SectionStatus::Mapped, 1),
            ("plan", SectionStatus::Mapped, 1),
            ("socialHistory", SectionStatus::Mapped, 1),
        ]
    );
    assert_eq!(import.rejections, []);
    assert_eq!(import.unidentified, []);
    assert_eq!(read(&minimal().write(&[])).unwrap().unidentified, []);
}

#[test]
fn a_section_with_nothing_in_it_is_not_one_that_is_missing() {
    let empty = read(&empty().write(&[])).unwrap();
    let is = |import: &Import, status| import.sections.iter().all(|one| one.status == status);
    assert!(is(&empty, SectionStatus::Empty));
    assert_eq!(empty.totals().supported_sections, 9);
    assert_eq!(empty.totals().absent_sections, 0);

    let missing = read(r#"<ClinicalDocument><id root="1.2.3"/></ClinicalDocument>"#).unwrap();
    assert!(is(&missing, SectionStatus::Absent));
    assert_eq!(missing.totals().supported_sections, 0);
    assert_eq!(missing.totals().absent_sections, 9);
    assert_eq!(missing.totals().source_sections, 0);
    let allergies = account(&missing, "allergies");
    assert_eq!(allergies.title, "Allergies and Intolerances");
    assert_eq!(allergies.code, some("48765-2"));
    assert_eq!(allergies.source_offset, None);
}

#[test]
fn says_what_it_did_not_read_and_where_that_is() {
    let source = r#"<ClinicalDocument xmlns="urn:hl7-org:v3">
  <id root="1.2.3"/>
  <component><structuredBody>
    <component><section>
      <code code="48765-2" codeSystem="2.16.840.1.113883.6.1"/>
      <title>Allergies</title>
      <entry><observation classCode="OBS" moodCode="EVN"><id root="1.1"/></observation></entry>
      <entry><act classCode="ACT" moodCode="EVN"><id root="1.2"/></act></entry>
    </section></component>
    <component><section>
      <code code="99999-9" codeSystem="2.16.840.1.113883.6.1"/>
      <title>Unsupported history</title>
      <entry><act/></entry>
      <entry><act/></entry>
    </section></component>
  </structuredBody></component>
</ClinicalDocument>"#;
    let entries: Vec<_> = source.match_indices("<entry>").map(|(at, _)| at).collect();
    let sections: Vec<_> = source
        .match_indices("<section>")
        .map(|(at, _)| at)
        .collect();
    let import = read(source).unwrap();

    assert_eq!(
        import.totals(),
        Totals {
            source_sections: 2,
            supported_sections: 1,
            absent_sections: 8,
            unsupported_sections: 1,
            duplicate_sections: 0,
            source_entries: 4,
            mapped_entries: 1,
            rejected_entries: 3,
            unidentified_entries: 1,
        }
    );
    assert_eq!(
        *account(&import, "allergies"),
        SectionAccount {
            name: "allergies".into(),
            title: "Allergies".into(),
            code: some("48765-2"),
            status: SectionStatus::Partial,
            source_offset: Some(sections[0]),
            source_entries: 2,
            mapped_entries: 1,
            rejected_entries: 1,
            text: None,
        }
    );
    assert_eq!(
        *account(&import, "99999-9"),
        SectionAccount {
            name: "99999-9".into(),
            title: "Unsupported history".into(),
            code: some("99999-9"),
            status: SectionStatus::Unsupported,
            source_offset: Some(sections[1]),
            source_entries: 2,
            mapped_entries: 0,
            rejected_entries: 2,
            text: None,
        }
    );
    assert_eq!(
        import.rejections,
        [
            Rejection {
                kind: RejectionKind::Entry,
                section: "allergies".into(),
                reason: RejectionReason::UnmappedEntry,
                source_offset: entries[0],
            },
            Rejection {
                kind: RejectionKind::Section,
                section: "99999-9".into(),
                reason: RejectionReason::UnsupportedSection,
                source_offset: sections[1],
            },
        ]
    );
    assert_eq!(
        import.unidentified,
        [Unidentified {
            section: SectionName::Allergies,
            display: "Unknown substance".into(),
            source_offset: entries[1],
        }]
    );
}

/// The words the API answers with.
#[test]
fn the_account_serialises_as_the_api_says_it() {
    let import = import(
        "48765-2",
        r"<entry/><entry><act/></entry></section></component><component><section>",
    );
    let json = |value: &dyn Fn() -> serde_json::Result<String>| value().unwrap();
    assert_eq!(
        json(&|| serde_json::to_string(account(&import, "allergies"))),
        r#"{"name":"allergies","title":"Allergies and Intolerances","code":"48765-2","status":"partial","sourceOffset":151,"sourceEntries":2,"mappedEntries":1,"rejectedEntries":1}"#
    );
    assert_eq!(
        json(&|| serde_json::to_string(account(&import, "medications"))),
        r#"{"name":"medications","title":"Medications","code":"10160-0","status":"absent","sourceEntries":0,"mappedEntries":0,"rejectedEntries":0}"#
    );
    assert_eq!(
        json(&|| serde_json::to_string(account(&import, "unsupported"))),
        r#"{"name":"unsupported","title":"Unsupported section","status":"unsupported","sourceOffset":244,"sourceEntries":0,"mappedEntries":0,"rejectedEntries":0}"#
    );
    assert_eq!(
        json(&|| serde_json::to_string(&import.rejections)),
        r#"[{"kind":"entry","section":"allergies","reason":"unmapped-entry","sourceOffset":182},{"kind":"section","section":"unsupported","reason":"unsupported-section","sourceOffset":244}]"#
    );
    assert_eq!(
        json(&|| serde_json::to_string(&import.unidentified)),
        r#"[{"section":"allergies","display":"Unknown substance","sourceOffset":190}]"#
    );
    assert_eq!(
        json(&|| serde_json::to_string(&import.totals())),
        r#"{"sourceSections":2,"supportedSections":1,"absentSections":8,"unsupportedSections":1,"duplicateSections":0,"sourceEntries":2,"mappedEntries":1,"rejectedEntries":1,"unidentifiedEntries":1}"#
    );
    assert_eq!(SectionName::SocialHistory.to_string(), "socialHistory");
}

#[test]
fn one_section_of_a_kind_is_read_and_a_second_is_reported() {
    let problems = section("11450-4", "<entry><act/></entry>");
    let import = read(&document_with(&problems.repeat(2))).unwrap();
    assert_eq!(import.document.problems.len(), 1);
    let accounts: Vec<_> = import
        .sections
        .iter()
        .filter(|section| section.name == "problems")
        .map(|section| (section.status, counts(section)))
        .collect();
    assert_eq!(
        accounts,
        [
            (SectionStatus::Mapped, (1, 1, 0)),
            (SectionStatus::Duplicate, (1, 0, 1)),
        ]
    );
    let [rejection] = import.rejections.as_slice() else {
        panic!("{:?}", import.rejections);
    };
    assert_eq!(rejection.kind, RejectionKind::Section);
    assert_eq!(rejection.section, "problems");
    assert_eq!(rejection.reason, RejectionReason::DuplicateSection);
    assert_eq!(import.totals().duplicate_sections, 1);
    assert_eq!(import.sections[9].title, "Problems");
}

fn with_template(root: &str, code: &str, inside: &str) -> String {
    let template = format!(r#"<templateId root="{root}"/><code code="{code}"/>"#);
    format!("<component><section>{template}{inside}</section></component>")
}

const ALLERGIES: &str = "2.16.840.1.113883.10.20.22.2.6.1";
const PROBLEMS: &str = "2.16.840.1.113883.10.20.22.2.5.1";

/// A section goes by its template, whatever its code says and whichever of the nine is looked for first.
#[test]
fn a_template_counts_for_more_than_a_code() {
    let entry = "<entry><act/></entry>";
    let import = read(&document_with(&with_template(ALLERGIES, "11450-4", entry))).unwrap();
    assert_eq!(import.document.allergies.len(), 1);
    assert_eq!(import.document.problems, []);
    assert_eq!(account(&import, "problems").status, SectionStatus::Absent);
    assert_eq!(account(&import, "allergies").code, some("11450-4"));

    let import = read(&document_with(&with_template(PROBLEMS, "48765-2", entry))).unwrap();
    assert_eq!(import.document.problems.len(), 1);
    assert_eq!(import.document.allergies, []);
    assert_eq!(account(&import, "allergies").status, SectionStatus::Absent);

    // The one with the template is read, though the other comes first.
    let by_code = section("48765-2", "<title>By code</title>");
    let by_template = with_template(ALLERGIES, "", "<title>By template</title>");
    let import = read(&document_with(&[by_code, by_template].concat())).unwrap();
    assert_eq!(import.sections[0].title, "By template");
    assert_eq!(import.sections[9].title, "By code");
    assert_eq!(import.sections[9].status, SectionStatus::Duplicate);
}

#[test]
fn a_template_without_its_version_is_enough() {
    for extension in [
        "",
        r#" extension="2014-06-09""#,
        r#" extension="2015-08-01""#,
    ] {
        let inside = format!(
            r#"<component><section><templateId root="1.2"/><templateId root="{ALLERGIES}"{extension}/></section></component>"#
        );
        let import = read(&document_with(&inside)).unwrap();
        assert_eq!(account(&import, "allergies").status, SectionStatus::Empty);
    }
}

#[test]
fn a_section_inside_another_is_found_as_well() {
    let problems = section("11450-4", "<entry><act/></entry>");
    let unknown = section("88888-8", "<entry><act/></entry>");
    let last = section("77777-7", "");
    let summary = section("99999-9", &[problems, unknown].concat());
    let import = read(&document_with(&[summary, last].concat())).unwrap();
    assert_eq!(import.document.problems.len(), 1);
    let rest: Vec<_> = import.sections[9..].iter().map(|one| &one.name).collect();
    assert_eq!(rest, ["99999-9", "88888-8", "77777-7"]);
    let totals = import.totals();
    assert_eq!(totals.source_sections, 4);
    assert_eq!(totals.unsupported_sections, 3);
    assert_eq!(totals.source_entries, 2);
    assert_eq!(totals.mapped_entries, 1);
    assert_eq!(totals.rejected_entries, 1);
}

/// Every one comes back under a name that says it could not be read, for the person who goes over the
/// import.
#[test]
fn an_entry_that_does_not_say_what_it_is_is_named_and_reported() {
    for (code, inside, expected) in [
        ("48765-2", "<act/>", &["Unknown substance"][..]),
        (
            "10160-0",
            "<substanceAdministration/>",
            &["Unknown medication"],
        ),
        ("11450-4", "<act/>", &["Unknown problem"]),
        ("30954-2", "<organizer/>", &["Unknown panel"]),
        (
            "8716-3",
            "<organizer><component><observation/></component><component/></organizer>",
            &["Unknown panel", "Unknown observation"],
        ),
        (
            "11369-6",
            "<substanceAdministration/>",
            &["Unknown vaccine"],
        ),
        ("46240-8", "<encounter/>", &["Encounter"]),
        ("18776-5", "<act/>", &["Planned activity"]),
        ("29762-2", "<observation/>", &["Observation", "Unknown"]),
    ] {
        let import = import(code, &format!("<entry>{inside}</entry>"));
        let shown: Vec<_> = import.unidentified.iter().map(|one| &one.display).collect();
        assert_eq!(shown, expected);
        assert_eq!(import.totals().unidentified_entries, expected.len());
        assert_eq!(import.totals().mapped_entries, 1);
    }

    // What it says is one thing, and that it has a code for it is another.
    let known = r#"<entry><encounter><code code="1" codeSystem="1.2" displayName="Encounter"/></encounter></entry>"#;
    assert_eq!(import("46240-8", known).unidentified, []);
    let named =
        r"<entry><encounter><code><originalText>Check-up</originalText></code></encounter></entry>";
    assert_eq!(import("46240-8", named).unidentified, []);
}

/// "Did not happen" is written like "happened", with one attribute more. Reading past it puts a vaccine
/// somebody refused on their record as given, and a diagnosis that was ruled out on their problem list.
#[test]
fn what_did_not_happen_is_not_read_as_if_it_did() {
    let denied = r#"negationInd="true""#;
    for (code, entry) in [
        ("11369-6", format!("<substanceAdministration {denied}/>")),
        ("10160-0", format!("<substanceAdministration {denied}/>")),
        ("48765-2", format!("<act {denied}/>")),
        ("29762-2", format!("<observation {denied}/>")),
        (
            "48765-2",
            format!("<act><entryRelationship><observation {denied}/></entryRelationship></act>"),
        ),
        (
            "11450-4",
            format!(
                "<act><entryRelationship><observation {denied}/></entryRelationship><entryRelationship><observation {denied}/></entryRelationship></act>"
            ),
        ),
    ] {
        let import = import(code, &format!("<entry>{entry}</entry>"));
        let document = &import.document;
        assert_eq!(document.immunisations, []);
        assert_eq!(document.medications, []);
        assert_eq!(document.allergies, []);
        assert_eq!(document.problems, []);
        assert_eq!(document.social_history, []);
        assert_eq!(import.totals().rejected_entries, 1);
        assert_eq!(import.totals().mapped_entries, 0);
        assert_eq!(import.rejections[0].reason, RejectionReason::UnmappedEntry);
        assert_eq!(import.unidentified, []);
    }

    let given = r#"<entry><substanceAdministration negationInd="false"/></entry>"#;
    assert_eq!(import("11369-6", given).document.immunisations.len(), 1);
}

/// XML has two words for yes and two for no, and some programs write theirs in capitals. Only a yes is
/// one: taking anything else for it would lose an allergy that somebody has.
#[test]
fn only_a_yes_says_that_something_did_not_happen() {
    let read_with = |said: &str| {
        let inner = |attributes: &str, name: &str| {
            format!(
                r#"<entryRelationship><observation {attributes}><participant><participantRole><playingEntity><code displayName="{name}"/></playingEntity></participantRole></participant></observation></entryRelationship>"#
            )
        };
        let attribute = format!(r#"negationInd="{said}""#);
        let of_nine = STATEMENTS.map(|(code, statement)| {
            let import = import(code, &format!("<entry><{statement} {attribute}/></entry>"));
            only_section(&import).1
        });
        let concern = [inner(&attribute, "Eggs"), inner("", "Latex")].concat();
        let concern = import("48765-2", &format!("<entry><act>{concern}</act></entry>"));
        let names = concern.document.allergies.into_iter();
        let names: Vec<_> = names.map(|one| one.substance.display).collect();
        (of_nine, names)
    };
    for yes in ["true", "1", " true ", "True", "TRUE"] {
        let only_one = vec!["Latex".to_owned()];
        assert_eq!(read_with(yes), ([false; 9], only_one), "{yes}");
    }
    let both = ["Eggs".to_owned(), "Latex".to_owned()];
    for no in ["false", "0", "False", "no", ""] {
        assert_eq!(read_with(no), ([true; 9], both.to_vec()), "{no}");
    }
}

/// Somebody had written it into the wrong chart, or the visit was called off. The next one who goes over
/// it would copy it from there.
#[test]
fn what_its_author_took_back_is_not_read_and_is_reported() {
    let back = |word: &str| format!(r#"<statusCode code="{word}"/>"#);
    for word in ["cancelled", "nullified", "obsolete"] {
        for (code, statement) in STATEMENTS {
            let entry = format!("<entry><{statement}>{}</{statement}></entry>", back(word));
            let import = import(code, &entry);
            let (section, is_read) = only_section(&import);
            assert!(!is_read, "{word} {code}");
            assert_eq!(counts(section), (1, 0, 1));
            assert_eq!(section.status, SectionStatus::Rejected);
            assert_eq!(import.unidentified, []);
            let [rejection] = import.rejections.as_slice() else {
                panic!("{:?}", import.rejections);
            };
            assert_eq!(rejection.kind, RejectionKind::Entry);
            assert_eq!(rejection.section, section.name);
            assert_eq!(rejection.reason, RejectionReason::WithdrawnEntry);
            let source = document_with(&crate::support::section(code, &entry));
            assert_eq!(rejection.source_offset, source.find("<entry>").unwrap());
        }

        // The concern stays as it was, and what it is about is gone.
        for (code, inside) in [
            ("48765-2", "act><entryRelationship"),
            ("11450-4", "act><entryRelationship"),
            ("30954-2", "organizer><component"),
        ] {
            let (outer, wrapper) = inside.split_once("><").unwrap();
            let entry = format!(
                "<entry><{outer}><{wrapper}><observation>{}</observation></{wrapper}></{outer}></entry>",
                back(word)
            );
            let import = import(code, &entry);
            assert!(!only_section(&import).1, "{word} {code}");
            assert_eq!(import.rejections.len(), 1);
            assert_eq!(import.rejections[0].reason, RejectionReason::WithdrawnEntry);
        }
    }
}

/// How a document says that something is about the child of the patient.
const CHILD: &str =
    r#"<subject><relatedSubject classCode="PRS"><code code="CHILD"/></relatedSubject></subject>"#;
/// How it says that something is about the patient after all.
const PATIENT: &str = r#"<subject><relatedSubject classCode="PAT"/></subject>"#;

/// The summary of a mother can have a problem or a medicine of her newborn, and says so with one element
/// more.
#[test]
fn what_is_about_somebody_else_is_not_read_as_the_patient_s() {
    // Somebody related to the patient is also what it means when it does not say how.
    let unsaid = "<subject><relatedSubject/></subject>";
    for (code, statement) in STATEMENTS {
        let of = |subject: &str| {
            let entry = format!("<entry><{statement}>{subject}</{statement}></entry>");
            import(code, &entry)
        };
        for other in [CHILD, unsaid] {
            let import = of(other);
            let (section, is_read) = only_section(&import);
            assert!(!is_read, "{code}");
            assert_eq!(counts(section), (1, 0, 1));
            let [rejection] = import.rejections.as_slice() else {
                panic!("{:?}", import.rejections);
            };
            assert_eq!(rejection.kind, RejectionKind::Entry);
            assert_eq!(rejection.section, section.name);
            assert_eq!(rejection.reason, RejectionReason::OtherPerson);
        }
        for patient in [PATIENT, "<subject/>", ""] {
            let import = of(patient);
            assert!(only_section(&import).1, "{code}");
            assert_eq!(import.rejections, []);
        }
    }
}

/// It is as much about the child when the section says so and the entries do not.
#[test]
fn a_section_about_somebody_else_is_none_of_the_patient_s() {
    let problem = |name: &str| {
        format!(
            r#"<entry><act><entryRelationship><observation><value displayName="{name}"/></observation></entryRelationship></act></entry>"#
        )
    };
    let theirs = section("11450-4", &[CHILD, &problem("Jaundice")].concat());
    let hers = section("11450-4", &problem("Anaemia"));

    let source = document_with(&theirs);
    let import = read(&source).unwrap();
    assert_eq!(import.document.problems, []);
    assert_eq!(account(&import, "problems").status, SectionStatus::Absent);
    let reported = &import.sections[9];
    assert_eq!(reported.name, "problems");
    assert_eq!(reported.status, SectionStatus::Unsupported);
    assert_eq!(counts(reported), (1, 0, 1));
    assert_eq!(
        import.rejections,
        [Rejection {
            kind: RejectionKind::Section,
            section: "problems".into(),
            reason: RejectionReason::OtherPerson,
            source_offset: source.find("<section>").unwrap(),
        }]
    );

    // Hers is read wherever it stands.
    for sections in [[&theirs, &hers], [&hers, &theirs]] {
        let import = read(&document_with(&sections.map(String::as_str).concat())).unwrap();
        let problems = import.document.problems.iter();
        let names: Vec<_> = problems.map(|one| one.problem.display.as_str()).collect();
        assert_eq!(names, ["Anaemia"]);
        assert_eq!(account(&import, "problems").status, SectionStatus::Mapped);
        let reasons: Vec<_> = import.rejections.iter().map(|one| one.reason).collect();
        assert_eq!(reasons, [RejectionReason::OtherPerson]);
    }

    // What is inside it is about the same person, unless it says that it is about the patient.
    let around = |inside: &str| {
        let newborn = section("99999-9", &[CHILD, inside].concat());
        read(&document_with(&newborn)).unwrap()
    };
    let import = around(&hers);
    assert_eq!(import.document.problems, []);
    let reasons: Vec<_> = import.rejections.iter().map(|one| one.reason).collect();
    assert_eq!(reasons, [RejectionReason::OtherPerson; 2]);
    let import = around(&section(
        "11450-4",
        &[PATIENT, &problem("Anaemia")].concat(),
    ));
    assert_eq!(import.document.problems.len(), 1);
    assert_eq!(import.rejections.len(), 1);
}

/// Otherwise a problem of the child, or a test that was cancelled, would be gone without a word.
#[test]
fn a_part_that_is_left_out_is_reported_beside_the_rest_of_its_entry() {
    let concern = |wrapper: &str, one: &str, other: &str| {
        format!(
            "<entry><{0}><{1}><observation>{one}</observation></{1}><{1}><observation>{other}</observation></{1}></{0}></entry>",
            if wrapper == "component" {
                "organizer"
            } else {
                "act"
            },
            wrapper
        )
    };
    let back = r#"<statusCode code="cancelled"/>"#;
    for (code, wrapper, left_out, reason) in [
        (
            "11450-4",
            "entryRelationship",
            CHILD,
            RejectionReason::OtherPerson,
        ),
        (
            "48765-2",
            "entryRelationship",
            back,
            RejectionReason::WithdrawnEntry,
        ),
        ("8716-3", "component", CHILD, RejectionReason::OtherPerson),
        (
            "30954-2",
            "component",
            back,
            RejectionReason::WithdrawnEntry,
        ),
    ] {
        for (first, second) in [(left_out, ""), ("", left_out)] {
            let entry = concern(wrapper, first, second);
            let import = import(code, &entry);
            let (account, is_read) = only_section(&import);
            assert!(is_read, "{code}");
            // It is one entry, and that was read.
            assert_eq!(counts(account), (1, 1, 0));
            let source = document_with(&section(code, &entry));
            let at = source.find(&format!("<observation>{left_out}")).unwrap();
            assert_eq!(
                import.rejections,
                [Rejection {
                    kind: RejectionKind::Entry,
                    section: account.name.clone(),
                    reason,
                    source_offset: at,
                }]
            );
        }
    }

    // A reaction is a part of a part.
    let reaction = format!(r#"<observation>{back}<value displayName="Hives"/></observation>"#);
    let entry = format!(
        r#"<entry><act><entryRelationship><observation><entryRelationship typeCode="MFST">{reaction}</entryRelationship></observation></entryRelationship></act></entry>"#
    );
    let struck_out = import("48765-2", &entry);
    assert_eq!(struck_out.document.allergies[0].reaction, None);
    let source = document_with(&section("48765-2", &entry));
    let [rejection] = struck_out.rejections.as_slice() else {
        panic!("{:?}", struck_out.rejections);
    };
    assert_eq!(rejection.reason, RejectionReason::WithdrawnEntry);
    assert_eq!(rejection.source_offset, source.find(&reaction).unwrap());

    // An entry with a day that is none was not struck out, also when a part of it was.
    let unreadable = r#"<effectiveTime><low value="20260231"/></effectiveTime>"#;
    for (first, second) in [(back, unreadable), (unreadable, back)] {
        let entry = concern("entryRelationship", first, second);
        let rejections = import("11450-4", &entry).rejections;
        let reasons: Vec<_> = rejections.iter().map(|one| one.reason).collect();
        assert_eq!(reasons, [RejectionReason::UnmappedEntry]);
    }

    // That something did not happen is nothing somebody has to look for.
    let entry = concern("entryRelationship", "", "").replacen(
        "<observation>",
        r#"<observation negationInd="true">"#,
        1,
    );
    let import = import("11450-4", &entry);
    assert_eq!(import.document.problems.len(), 1);
    assert_eq!(import.rejections, []);
}

/// Many practices send a table and nothing for a machine. Called empty, it would say that somebody whose
/// allergies are listed in it has none.
#[test]
fn a_section_that_is_only_written_in_words_is_not_an_empty_one() {
    let words = "<text><paragraph>Penicillin: hives.</paragraph></text>";
    let source = document_with(&section("48765-2", words));
    let import = read(&source).unwrap();
    let allergies = account(&import, "allergies");
    assert_eq!(allergies.status, SectionStatus::Rejected);
    assert_eq!(allergies.text, some("Penicillin: hives."));
    assert_eq!(counts(allergies), (0, 0, 0));
    assert_eq!(
        import.rejections,
        [Rejection {
            kind: RejectionKind::Section,
            section: "allergies".into(),
            reason: RejectionReason::TextOnlySection,
            source_offset: source.find("<section>").unwrap(),
        }]
    );

    // Whoever marks it as having no information says that nothing is missing, and the words are still there.
    let marked = source.replace("<section>", r#"<section nullFlavor="NI">"#);
    let import = read(&marked).unwrap();
    let allergies = account(&import, "allergies");
    assert_eq!(allergies.status, SectionStatus::Empty);
    assert_eq!(allergies.text, some("Penicillin: hives."));
    assert_eq!(import.rejections, []);
    // But the standard wants that mark of every section without an entry, also when there is something in its table.
    let table = "<table><thead><tr><th>Substance</th></tr></thead><tbody><tr><td>Penicillin</td></tr></tbody></table>";
    for (inside, is_read) in [
        (table.to_owned(), true),
        (table.replace("<tr><td>Penicillin</td></tr>", ""), false),
    ] {
        let source = marked.replace("<paragraph>Penicillin: hives.</paragraph>", &inside);
        let import = read(&source).unwrap();
        let status = account(&import, "allergies").status;
        let expected = [SectionStatus::Empty, SectionStatus::Rejected][usize::from(is_read)];
        assert_eq!(
            (status, import.rejections.len()),
            (expected, usize::from(is_read))
        );
    }

    for nothing in ["", "<text/>", "<text> </text>"] {
        let import = crate::support::import("48765-2", nothing);
        let allergies = account(&import, "allergies");
        assert_eq!(allergies.status, SectionStatus::Empty);
        assert_eq!(allergies.text, None);
        assert_eq!(import.rejections, []);
    }
    let entry = crate::support::import("48765-2", &[words, "<entry><act/></entry>"].concat());
    assert_eq!(account(&entry, "allergies").text, None);
}

/// Which reaction belongs to which substance is only said by the row they are in, and an empty cell is a part of
/// that.
#[test]
fn a_row_of_a_table_is_told_as_one() {
    let row = |cells: &[&str]| {
        let cells: Vec<_> = cells
            .iter()
            .map(|cell| format!("\n<td>{cell}</td>"))
            .collect();
        format!("<tr>{}\n</tr>\n", cells.concat())
    };
    let rows = [
        row(&["Penicillin", "", "2019"]),
        row(&["", " ", ""]),
        row(&["Latex", "Hives<br/>Itching", ""]),
        row(&["", "Nausea", ""]),
    ];
    let head = "<tr><th>Substance</th><th>Reaction</th><th>Since</th></tr>";
    let words = format!(
        "<text>Known since childhood:<table><thead>{head}</thead><tbody>{}</tbody></table>As told by \
         the family.</text>",
        rows.concat()
    );
    let import = import("48765-2", &words);
    assert_eq!(
        account(&import, "allergies").text,
        some(
            "Known since childhood:\n\
             Substance | Reaction | Since\n\
             Penicillin |  | 2019\n\
             Latex | Hives; Itching |\n\
             | Nausea |\n\
             As told by the family."
        )
    );

    // Words are not lost because they stand beside the cells.
    let words = "<text><table><tr>Penicillin<td>Hives</td></tr><tr>Latex</tr></table></text>";
    let import = crate::support::import("48765-2", words);
    let allergies = account(&import, "allergies");
    assert_eq!(allergies.text, some("Penicillin | Hives\nLatex"));
}

/// A chart in which nothing is recorded says so, and one that holds something back says that instead.
#[test]
fn a_section_of_ours_without_entries_is_told_in_its_own_words() {
    let left_out = [(SectionName::Allergies, Gap::Everything)];
    for (gaps, said) in [
        (&[][..], "No allergies recorded."),
        (&left_out, "Not included in this summary."),
    ] {
        let import = read(&empty().write(gaps)).unwrap();
        assert_eq!(import.rejections, []);
        let allergies = account(&import, "allergies");
        assert_eq!(allergies.status, SectionStatus::Empty);
        assert_eq!(allergies.text, some(said));
    }
}

/// A test that was asked for and not done has a value all the same in some documents, and none in most.
#[test]
fn a_test_that_was_not_done_has_no_result() {
    for (code, denied) in [
        ("30954-2", "true"),
        ("30954-2", "1"),
        ("8716-3", "true"),
        ("8716-3", "1"),
    ] {
        let panel = |observations: &[&str]| {
            let components: Vec<_> = observations
                .iter()
                .map(|observation| format!("<component>{observation}</component>"))
                .collect();
            let entry = format!(
                "<entry><organizer>{}</organizer></entry>",
                components.concat()
            );
            import(code, &entry)
        };
        let done = r#"<observation><code displayName="Glucose"/></observation>"#;
        let not_done = format!(
            r#"<observation negationInd="{denied}"><code displayName="Ketones"/></observation>"#
        );

        let some_of_it = panel(&[&not_done, done]);
        let document = &some_of_it.document;
        let panels = [&document.results[..], &document.vitals].concat();
        let [read] = panels.as_slice() else {
            panic!("{panels:?}");
        };
        let names: Vec<_> = read
            .observations
            .iter()
            .map(|observation| observation.code.display.as_str())
            .collect();
        assert_eq!(names, ["Glucose"]);
        assert_eq!(counts(only_section(&some_of_it).0), (1, 1, 0));

        let nothing = panel(&[&not_done, &not_done]);
        let (section, is_read) = only_section(&nothing);
        assert!(!is_read);
        assert_eq!(counts(section), (1, 0, 1));
    }
}

/// Some systems put everything they are watching for into one concern.
#[test]
fn a_concern_can_be_about_more_than_one_thing() {
    let about = |how: &str, attributes: &str, id: &str, substance: &str| {
        format!(
            r#"<entryRelationship typeCode="{how}"><observation {attributes}><id root="{id}"/><participant><participantRole><playingEntity><code displayName="{substance}"/></playingEntity></participantRole></participant></observation></entryRelationship>"#
        )
    };
    let entry = [
        r#"<entry><act><id root="1.1"/>"#.to_owned(),
        about("REFR", "", "1.2", "Priority"),
        about("SUBJ", r#"negationInd="true""#, "1.3", "Eggs"),
        about("SUBJ", "", "1.4", "Penicillin"),
        about("SUBJ", "", "1.5", "Latex"),
        "</act></entry>".to_owned(),
    ];
    let import = import("48765-2", &entry.concat());
    assert_eq!(
        import.document.allergies,
        [
            Allergy {
                id: Some(Id::unique("1.1")),
                ..allergy("Penicillin")
            },
            Allergy {
                id: Some(Id::unique("1.5")),
                ..allergy("Latex")
            },
        ]
    );
    // It is still one entry.
    assert_eq!(counts(account(&import, "allergies")), (1, 1, 0));

    // A concern with nothing in it but how much it matters is about something, and does not say what.
    let entry = format!(
        "<entry><act>{}</act></entry>",
        about("REFR", "", "1.2", "Priority")
    );
    let import = crate::support::import("48765-2", &entry);
    assert_eq!(import.document.allergies, [allergy("Unknown substance")]);
}

/// The concern stays open for as long as somebody watches for the problem, and the day it ended is what
/// says that it did. An end without a day may be one of ours: earlier versions wrote it on everything
/// that went on.
#[test]
fn a_problem_that_ended_is_over_while_the_concern_goes_on() {
    let read = |status: &str, high: &str| {
        let entry = format!(
            r#"<entry><act><statusCode code="{status}"/><entryRelationship><observation><effectiveTime><low value="20240201"/>{high}</effectiveTime></observation></entryRelationship></act></entry>"#
        );
        let one = import("11450-4", &entry).document.problems.remove(0);
        let other = import("48765-2", &entry).document.allergies.remove(0);
        assert_eq!(one.status, other.status);
        (one.status, one.resolved)
    };
    let ended = r#"<high value="20240315"/>"#;
    let unknown = r#"<high nullFlavor="UNK"/>"#;
    let on = day("2024-03-15");
    assert_eq!(read("active", ended), (Status::Completed, on));
    assert_eq!(read("completed", ended), (Status::Completed, on));
    assert_eq!(read("aborted", ended), (Status::Aborted, on));
    assert_eq!(read("active", unknown), (Status::Active, None));
    assert_eq!(read("active", ""), (Status::Active, None));
}

/// One bad date in a chart of ten years is no reason to refuse the other nine thousand.
#[test]
fn an_entry_with_a_date_that_is_not_one_is_reported_and_the_rest_is_read() {
    let concern = |time: &str| {
        format!(
            r#"<entry><act><entryRelationship><observation><effectiveTime>{time}</effectiveTime><value displayName="Asthma"/></observation></entryRelationship></act></entry>"#
        )
    };
    let entries = [
        concern(r#"<low value="yesterday"/>"#),
        concern(r#"<low value="20230601"/>"#),
        concern(r#"<high value="20230230"/>"#),
        concern(r#"<low value="Z"/>"#),
    ];
    let import = import("11450-4", &entries.concat());
    assert_eq!(
        import.document.problems,
        [Problem {
            onset: day("2023-06-01"),
            ..problem("Asthma")
        }]
    );
    let problems = account(&import, "problems");
    assert_eq!(problems.status, SectionStatus::Partial);
    assert_eq!(counts(problems), (4, 1, 3));

    // The same in every other kind of entry, and wherever in one the date is.
    let bad = r#"<effectiveTime value="20261345"/>"#;
    let within = format!("<component><observation>{bad}</observation></component>");
    for (code, statement, inside) in [
        (
            "48765-2",
            "act",
            format!("<entryRelationship><observation>{bad}</observation></entryRelationship>"),
        ),
        ("10160-0", "substanceAdministration", bad.to_owned()),
        ("30954-2", "organizer", bad.to_owned()),
        ("30954-2", "organizer", within),
        ("11369-6", "substanceAdministration", bad.to_owned()),
        ("46240-8", "encounter", bad.to_owned()),
        ("18776-5", "act", bad.to_owned()),
        ("29762-2", "observation", bad.to_owned()),
    ] {
        let entry = format!("<entry><{statement}>{inside}</{statement}></entry>");
        let import = crate::support::import(code, &entry);
        assert_eq!(import.totals().rejected_entries, 1, "{code}");
        assert_eq!(import.totals().mapped_entries, 0, "{code}");
        let status = import.sections.iter().find(|one| one.source_entries == 1);
        assert_eq!(status.unwrap().status, SectionStatus::Rejected);
    }
}

/// No template, a code of its own idea of LOINC, a problem in ICD-10: a section as another system writes
/// one.
#[test]
fn reads_a_section_from_somebody_else() {
    let inside = r#"
      <title>Problems</title>
      <entry><act classCode="ACT" moodCode="EVN">
        <id root="1.1"/>
        <statusCode code="active"/>
        <entryRelationship typeCode="SUBJ">
          <observation classCode="OBS" moodCode="EVN">
            <value xsi:type="CD" code="J45.909" codeSystem="2.16.840.1.113883.6.90" displayName="Asthma"/>
          </observation>
        </entryRelationship>
      </act></entry>"#;
    assert_eq!(
        import("11450-4", inside).document.problems,
        [Problem {
            id: Some(Id::unique("1.1")),
            problem: CodedValue::coded("J45.909", "2.16.840.1.113883.6.90", "Asthma"),
            ..problem("")
        }]
    );
}

/// Many write neither an identifier nor a status nor a date.
#[test]
fn an_allergy_may_say_no_more_than_what_it_is_to() {
    let inside = r#"
      <entry><act classCode="ACT" moodCode="EVN">
        <entryRelationship typeCode="SUBJ"><observation classCode="OBS" moodCode="EVN">
          <participant typeCode="CSM"><participantRole classCode="MANU"><playingEntity classCode="MMAT">
            <code code="7980" codeSystem="2.16.840.1.113883.6.88" displayName="Penicillin"/>
          </playingEntity></participantRole></participant>
        </observation></entryRelationship>
      </act></entry>"#;
    assert_eq!(
        import("48765-2", inside).document.allergies,
        [Allergy {
            substance: CodedValue::coded("7980", "2.16.840.1.113883.6.88", "Penicillin"),
            ..allergy("")
        }]
    );
}

#[test]
fn something_that_is_not_a_clinical_document_is_refused() {
    assert_eq!(
        read("<!-- a list -->\n<Bundle/>").unwrap_err().to_string(),
        "Expected a ClinicalDocument, found <Bundle> (at offset 16)"
    );
}
