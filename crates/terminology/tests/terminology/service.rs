//! What the service answers, whatever its store.

use openrunic_terminology::{
    Code, Concept, Error, Expansion, MAX_PAGE, Page, Refusal, StoreError, Terminology, ValueSet,
};
use serde_json::json;

use crate::support::{
    ALL_RELEASES, Backwards, ELBOW, HISTORICAL, JOINTS, LISTED, MINUS_LEFT, NO_RULES, OVERLAPPING,
    PROBLEMS, PROCEDURES, UNDEFINED, UNLOADED, Unreachable, code, concepts, displays, now, problem,
    service, value_sets,
};

fn version<'a>(version: &'a str, code: Code<'a>) -> Code<'a> {
    Code {
        version: Some(version),
        ..code
    }
}

fn expand(value_set: &str, page: Page<'_>) -> Expansion {
    now(service().expand(value_set, page)).unwrap()
}

fn all(value_set: &str) -> Vec<String> {
    let expansion = expand(value_set, Page::default());
    assert_eq!(expansion.total, expansion.concepts.len());
    displays(&expansion.concepts)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect()
}

fn search(text: &str, system: Option<&str>, limit: Option<usize>, retired: bool) -> Vec<String> {
    let found = now(service().search(text, system, limit, retired)).unwrap();
    displays(&found)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect()
}

mod lookup {
    use super::*;

    #[test]
    fn finds_everything_about_a_code() {
        let expected = problem("PB-110", "Aching left elbow", "2026-01", Some("PB-100"));
        assert_eq!(
            now(service().lookup(code(PROBLEMS, "PB-110"))),
            Ok(expected)
        );
        let examination = now(service().lookup(code(PROCEDURES, "PR-10"))).unwrap();
        assert_eq!(
            examination.properties,
            json!({ "defaultMinutes": 15 }).as_object().cloned()
        );
    }

    #[test]
    fn finds_the_newest_release_unless_one_is_named() {
        let elbow = code(PROBLEMS, "PB-100");
        assert_eq!(now(service().lookup(elbow)).unwrap().version, "2026-01");
        let older = now(service().lookup(version("2025-01", elbow))).unwrap();
        assert_eq!(older.version, "2025-01");

        let mut other_way = concepts();
        other_way.reverse();
        let other_way = Terminology::new(other_way, []);
        assert_eq!(now(other_way.lookup(elbow)).unwrap().version, "2026-01");
    }

    #[test]
    fn finds_a_retired_code_and_leaves_the_judgement_to_validate() {
        let retired = now(service().lookup(code(PROBLEMS, "PB-900"))).unwrap();
        assert!(!retired.is_active);
    }

    #[test]
    fn tells_a_wrong_code_from_a_system_nobody_loaded() {
        let missing = now(service().lookup(code(PROBLEMS, "PB-404"))).unwrap_err();
        assert_eq!(
            missing.to_string(),
            format!("Code PB-404 was not found in {PROBLEMS}.")
        );
        assert!(matches!(missing, Error::CodeNotFound { version: None, .. }));

        let elbow = version("2025-01", code(PROBLEMS, "PB-110"));
        assert_eq!(
            now(service().lookup(elbow)).unwrap_err().to_string(),
            format!("Code PB-110 was not found in {PROBLEMS} at version 2025-01.")
        );

        let unloaded = now(service().lookup(code(UNLOADED, "PB-100"))).unwrap_err();
        assert_eq!(
            unloaded,
            Error::SystemNotFound {
                system: UNLOADED.to_owned()
            }
        );
        assert_eq!(
            unloaded.to_string(),
            format!("Code system {UNLOADED} is not loaded in this deployment.")
        );

        let empty = Terminology::new(Vec::<Concept>::new(), []);
        let nothing = now(empty.lookup(code(PROBLEMS, "PB-110"))).unwrap_err();
        assert_eq!(
            nothing,
            Error::SystemNotFound {
                system: PROBLEMS.to_owned()
            }
        );
    }
}

mod validate {
    use super::*;

    fn refusal(code: Code<'_>, value_set: Option<&str>) -> String {
        now(service().validate(code, value_set, false))
            .unwrap()
            .unwrap_err()
            .to_string()
    }

    fn accepts(code: Code<'_>, value_set: Option<&str>, retired: bool) -> bool {
        now(service().validate(code, value_set, retired))
            .unwrap()
            .is_ok()
    }

    #[test]
    fn accepts_a_code_in_use_and_hands_it_back() {
        let verdict = now(service().validate(code(PROBLEMS, "PB-110"), None, false)).unwrap();
        assert_eq!(verdict.unwrap().display, "Aching left elbow");
        assert!(accepts(code(PROBLEMS, "PB-110"), Some(ELBOW), false));
    }

    #[test]
    fn says_why_it_refuses() {
        assert_eq!(
            refusal(code(PROBLEMS, "PB-900"), None),
            format!("PB-900 (Retired swelling entry) has been retired in {PROBLEMS}.")
        );
        assert_eq!(
            refusal(code(PROBLEMS, "PB-404"), None),
            format!("PB-404 is not a code in {PROBLEMS}.")
        );
        assert_eq!(
            refusal(code(UNLOADED, "PB-100"), None),
            format!("Code system {UNLOADED} is not loaded in this deployment.")
        );
        assert_eq!(
            refusal(code(PROBLEMS, "PB-200"), Some(ELBOW)),
            format!("PB-200 (Bruised knee) is not a member of {ELBOW}.")
        );
        assert!(matches!(
            now(service().validate(code(PROBLEMS, "PB-110"), Some(MINUS_LEFT), false)),
            Ok(Err(Refusal::NotInValueSet { .. }))
        ));
    }

    #[test]
    fn accepts_a_retired_code_where_old_records_are_the_point() {
        let retired = code(PROBLEMS, "PB-900");
        assert!(accepts(retired, None, true));
        assert!(accepts(retired, Some(HISTORICAL), false));
        assert!(!accepts(retired, Some(ALL_RELEASES), false));
        assert!(accepts(retired, Some(ALL_RELEASES), true));
    }

    #[test]
    fn a_missing_value_set_is_nobody_s_typo() {
        for asked in [code(PROBLEMS, "PB-110"), code(UNLOADED, "PB-404")] {
            let error = now(service().validate(asked, Some(UNDEFINED), false)).unwrap_err();
            assert_eq!(
                error,
                Error::ValueSetNotFound {
                    value_set: UNDEFINED.to_owned()
                }
            );
        }
    }
}

mod expand {
    use super::*;

    #[test]
    fn lists_what_the_rules_select_in_a_fixed_order() {
        assert_eq!(all(ELBOW), ["Aching left elbow", "Aching right elbow"]);
        assert_eq!(all(LISTED), ["Elbow examination", "Knee examination"]);
        assert_eq!(
            all(JOINTS),
            [
                "Aching left elbow",
                "Aching right elbow",
                "Bruised left knee"
            ]
        );
        assert_eq!(
            all(MINUS_LEFT),
            ["Aching elbow", "Aching right elbow", "Bruised knee"]
        );
        assert_eq!(all(NO_RULES), [""; 0]);
    }

    #[test]
    fn counts_a_code_once_however_many_rules_select_it() {
        assert_eq!(
            all(OVERLAPPING),
            ["Aching left elbow", "Aching right elbow", "Bruised knee"]
        );
    }

    #[test]
    fn lists_every_release_oldest_first_and_retired_codes_only_when_asked() {
        let releases = expand(ALL_RELEASES, Page::default());
        let versions: Vec<_> = releases.concepts.iter().map(|code| &code.version).collect();
        assert_eq!(
            versions,
            [
                "2025-01", "2026-01", "2026-01", "2026-01", "2026-01", "2026-01"
            ]
        );
        assert!(!all(ALL_RELEASES).contains(&"Retired swelling entry".to_owned()));
        assert_eq!(all(HISTORICAL).len(), 7);
        assert!(all(HISTORICAL).contains(&"Retired swelling entry".to_owned()));
    }

    /// The names alone would mix the two systems, and the number alone would take one code of each
    /// and both releases of the other for the same entry.
    #[test]
    fn systems_read_as_sections() {
        let sling = Concept {
            system: PROCEDURES.to_owned(),
            ..problem("1", "Arm sling", "2026-01", None)
        };
        let concepts = vec![
            sling,
            problem("1", "Wry neck", "2026-01", None),
            problem("1", "Stiff neck", "2025-01", None),
            problem("2", "Bunion", "2026-01", None),
        ];
        let both = ValueSet {
            url: "both".to_owned(),
            include: [PROCEDURES, PROBLEMS].map(crate::support::rule).into(),
            ..ValueSet::default()
        };
        let service = Terminology::new(concepts, [both]);
        let expansion = now(service.expand("both", Page::default())).unwrap();
        assert_eq!(
            displays(&expansion.concepts),
            ["Bunion", "Stiff neck", "Wry neck", "Arm sling"]
        );
    }

    #[test]
    fn returns_one_page_and_the_whole_total() {
        for (value_set, total) in [(ELBOW, 2), (JOINTS, 3)] {
            let page = Page {
                offset: 1,
                limit: Some(1),
                ..Page::default()
            };
            let expansion = expand(value_set, page);
            assert_eq!(displays(&expansion.concepts), ["Aching right elbow"]);
            assert_eq!((expansion.total, expansion.offset), (total, 1));

            let past = expand(
                value_set,
                Page {
                    offset: 99,
                    ..Page::default()
                },
            );
            assert_eq!((past.total, past.concepts.len()), (total, 0));
            // Nobody can use a page of nothing, so asking for one gets the first code.
            let none = expand(
                value_set,
                Page {
                    limit: Some(0),
                    ..Page::default()
                },
            );
            assert_eq!(displays(&none.concepts), ["Aching left elbow"]);
        }
    }

    #[test]
    fn a_page_is_never_longer_than_the_longest_allowed() {
        let many = (0..MAX_PAGE + 5).map(|n| problem(&format!("PB-{n:05}"), "Many", "1", None));
        let service = Terminology::new(many.collect::<Vec<_>>(), value_sets());
        let page = Page {
            limit: Some(MAX_PAGE + 1),
            ..Page::default()
        };
        let expansion = now(service.expand(ALL_RELEASES, page)).unwrap();
        assert_eq!(
            (expansion.total, expansion.concepts.len()),
            (MAX_PAGE + 5, MAX_PAGE)
        );
        let expansion = now(service.expand(ALL_RELEASES, Page::default())).unwrap();
        assert_eq!(expansion.concepts.len(), 100);
        assert_eq!(
            now(service.search("many", None, None, false))
                .unwrap()
                .len(),
            20
        );
    }

    #[test]
    fn narrows_to_what_the_display_mentions() {
        let page = Page {
            filter: Some("LEFT"),
            ..Page::default()
        };
        let left = expand(ALL_RELEASES, page);
        assert_eq!(
            displays(&left.concepts),
            ["Aching left elbow", "Bruised left knee"]
        );
        assert_eq!(left.total, 2);
    }

    #[test]
    fn refuses_a_set_too_large_to_be_a_list() {
        let service = service().with_max_expansion(2);
        for value_set in [ALL_RELEASES, JOINTS] {
            let error = now(service.expand(value_set, Page::default())).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("Value set {value_set} has more than 2 members; narrow its rules.")
            );
        }
        assert_eq!(
            now(service.expand(ELBOW, Page::default())).unwrap().total,
            2
        );
        // Two rules that select the same two codes are not too many.
        let twice = ValueSet {
            url: "twice".to_owned(),
            include: vec![crate::support::children_of("PB-100"); 2],
            ..ValueSet::default()
        };
        let service = Terminology::new(concepts(), [twice]).with_max_expansion(2);
        assert_eq!(
            now(service.expand("twice", Page::default())).unwrap().total,
            2
        );
    }

    /// The largest number there is is how somebody writes that there is no limit.
    #[test]
    fn no_limit_is_not_a_limit_of_nothing() {
        let service = service().with_max_expansion(usize::MAX);
        for (value_set, total) in [(ELBOW, 2), (JOINTS, 3)] {
            let expansion = now(service.expand(value_set, Page::default())).unwrap();
            assert_eq!(expansion.total, total);
        }
    }

    #[test]
    fn fails_when_nobody_defined_the_set() {
        let error = now(service().expand(UNDEFINED, Page::default())).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("Value set {UNDEFINED} is not configured in this deployment.")
        );
    }
}

mod search {
    use super::*;

    #[test]
    fn puts_displays_that_start_with_the_text_first() {
        let expected = [
            "Elbow examination",
            "Aching elbow",
            "Aching elbow",
            "Aching left elbow",
            "Aching right elbow",
        ];
        assert_eq!(search("elbow", None, None, false), expected);
        assert_eq!(search("  ELBOW ", None, None, false), expected);
        assert_eq!(search("\u{feff}elbow", None, None, false), expected);
        assert_eq!(
            search("elbow", None, Some(2), false),
            ["Elbow examination", "Aching elbow"]
        );
        assert_eq!(search("elbow", None, Some(0), false), ["Elbow examination"]);
    }

    /// A picker is read by name, and the system a name is from is not what it is looked for by.
    #[test]
    fn mixes_the_systems_in_the_order_of_the_names() {
        assert_eq!(
            search("e", None, None, true),
            [
                "Elbow examination",
                "Aching elbow",
                "Aching elbow",
                "Aching left elbow",
                "Aching right elbow",
                "Bruised knee",
                "Bruised left knee",
                "Knee examination",
                "Retired swelling entry",
                "Withdrawn examination",
            ]
        );
    }

    #[test]
    fn keeps_one_name_together_by_system() {
        let sling = |system: &str, code| Concept {
            system: system.to_owned(),
            ..problem(code, "Arm sling", "2026-01", None)
        };
        let service = Terminology::new(vec![sling(PROCEDURES, "1"), sling(PROBLEMS, "2")], []);
        let found = now(service.search("arm", None, None, false)).unwrap();
        assert_eq!(found, [sling(PROBLEMS, "2"), sling(PROCEDURES, "1")]);
    }

    /// A database sorts by the rules of some language, and a picker keeps to the ones here.
    #[test]
    fn does_not_take_over_the_order_of_the_store() {
        let backwards = Terminology::new(Backwards, value_sets());
        assert_eq!(
            now(backwards.search("a", None, None, true)),
            now(service().search("a", None, None, true))
        );
    }

    #[test]
    fn keeps_to_one_system_and_to_codes_in_use() {
        let examinations = ["Elbow examination", "Knee examination"];
        assert_eq!(
            search("examination", Some(PROCEDURES), None, false),
            examinations
        );
        assert_eq!(search("examination", Some(PROBLEMS), None, false), [""; 0]);
        assert_eq!(
            search("examination", Some(PROCEDURES), None, true),
            [
                "Elbow examination",
                "Knee examination",
                "Withdrawn examination"
            ]
        );
    }

    #[test]
    fn an_empty_box_finds_nothing_and_so_does_nonsense() {
        assert_eq!(search("   ", None, None, false), [""; 0]);
        assert_eq!(search("\u{feff}", None, None, false), [""; 0]);
        assert_eq!(search("appendix", None, None, false), [""; 0]);
    }
}

/// Two codes may well have one name, and a list must not change its mind about which comes first.
#[test]
fn codes_with_one_name_come_in_the_order_of_the_codes() {
    let sprains = [("PB-2", "2025"), ("PB-1", "2026"), ("PB-1", "2025")]
        .map(|(code, version)| problem(code, "Sprain", version, None));
    let service = Terminology::new(sprains.to_vec(), value_sets());
    let page = |filter| Page {
        filter,
        ..Page::default()
    };
    for found in [
        now(service.expand(ALL_RELEASES, page(None))).map(|expansion| expansion.concepts),
        now(service.expand(ALL_RELEASES, page(Some("s")))).map(|expansion| expansion.concepts),
        now(service.search("sprain", None, None, false)),
        now(service.search("rain", None, None, false)),
    ] {
        let found = found.unwrap();
        let codes: Vec<_> = found
            .iter()
            .map(|concept| (concept.code.as_str(), concept.version.as_str()))
            .collect();
        assert_eq!(
            codes,
            [("PB-1", "2025"), ("PB-1", "2026"), ("PB-2", "2025")]
        );
    }
}

#[test]
fn a_store_that_does_not_answer_is_an_error_everywhere() {
    let service = Terminology::new(Unreachable, value_sets());
    let elbow = code(PROBLEMS, "PB-110");
    let unavailable = Error::StoreUnavailable(StoreError("connection terminated".to_owned()));
    assert_eq!(
        unavailable.to_string(),
        "The terminology store did not answer: connection terminated"
    );
    assert_eq!(now(service.lookup(elbow)), Err(unavailable.clone()));
    assert_eq!(
        now(service.validate(elbow, None, false)),
        Err(unavailable.clone())
    );
    for value_set in [ELBOW, JOINTS] {
        assert_eq!(
            now(service.expand(value_set, Page::default())),
            Err(unavailable.clone())
        );
    }
    assert_eq!(
        now(service.search("elbow", None, None, false)),
        Err(unavailable)
    );
}
