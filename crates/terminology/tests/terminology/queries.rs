//! What the service asks its store. Nobody sees this from outside, and a wrong question is only
//! ever noticed as a slow one.

use openrunic_terminology::{
    CodeStore, DEFAULT_MAX_EXPANSION, DisplayMatch, Filter, Order, Page, Query, Terminology,
};

use crate::support::{
    ELBOW, HISTORICAL, JOINTS, LISTED, PROBLEMS, PROCEDURES, Recording, UNDEFINED, UNLOADED, code,
    concepts, displays, now, value_sets,
};

/// What one call asks the store.
fn asked(call: impl AsyncFn(&Terminology<&Recording>)) -> Vec<String> {
    let store = Recording::new();
    now(call(&Terminology::new(&store, value_sets())));
    store.questions()
}

fn one_code<'a>(system: &'a str, codes: &'a [String]) -> Query<'a> {
    Query {
        filter: Filter {
            system: Some(system),
            codes: Some(codes),
            ..Filter::default()
        },
        order: Order::NewestFirst,
        offset: 0,
        limit: 1,
    }
}

#[test]
fn a_code_is_read_once_by_its_key_newest_first() {
    let codes = ["PB-100".to_owned()];
    let query = one_code(PROBLEMS, &codes);
    let lookup = asked(async |service| {
        service.lookup(code(PROBLEMS, "PB-100")).await.unwrap();
    });
    assert_eq!(lookup, [format!("{query:?}")]);

    let pinned = asked(async |service| {
        let elbow = openrunic_terminology::Code {
            version: Some("2025-01"),
            ..code(PROBLEMS, "PB-100")
        };
        service.lookup(elbow).await.unwrap();
    });
    let mut query = query;
    query.filter.version = Some("2025-01");
    assert_eq!(pinned, [format!("{query:?}")]);
}

#[test]
fn a_system_is_only_asked_about_when_a_code_is_missing() {
    let missing = asked(async |service| {
        service.lookup(code(UNLOADED, "PB-100")).await.unwrap_err();
    });
    let system = Query {
        filter: Filter {
            system: Some(UNLOADED),
            ..Filter::default()
        },
        order: Order::Expansion,
        offset: 0,
        limit: 1,
    };
    assert_eq!(missing.len(), 2);
    assert_eq!(missing[1], format!("{system:?}"));
}

#[test]
fn validating_against_a_value_set_does_not_list_it() {
    let questions = asked(async |service| {
        let verdict = service.validate(code(PROBLEMS, "PB-110"), Some(JOINTS), false);
        verdict.await.unwrap().unwrap();
    });
    assert_eq!(
        questions,
        [format!("{:?}", one_code(PROBLEMS, &["PB-110".to_owned()]))]
    );
}

#[test]
fn a_set_with_one_rule_is_counted_and_paged_by_the_store() {
    let questions = asked(async |service| {
        let page = Page {
            offset: 1,
            limit: Some(5),
            ..Page::default()
        };
        service.expand(ELBOW, page).await.unwrap();
    });
    let filter = Filter {
        system: Some(PROBLEMS),
        parent_code: Some("PB-100"),
        active_only: true,
        ..Filter::default()
    };
    let page = Query {
        filter: filter.clone(),
        order: Order::Expansion,
        offset: 1,
        limit: 5,
    };
    assert_eq!(questions, [format!("{filter:?}"), format!("{page:?}")]);

    let historical = asked(async |service| {
        service.expand(HISTORICAL, Page::default()).await.unwrap();
    });
    let everything = Filter {
        system: Some(PROBLEMS),
        ..Filter::default()
    };
    assert_eq!(historical[0], format!("{everything:?}"));

    let listed = asked(async |service| {
        service.expand(LISTED, Page::default()).await.unwrap();
    });
    let codes = ["PR-10".to_owned(), "PR-20".to_owned()];
    let codes = Filter {
        system: Some(PROCEDURES),
        codes: Some(&codes),
        active_only: true,
        ..Filter::default()
    };
    assert_eq!(listed[0], format!("{codes:?}"));
}

#[test]
fn any_other_set_is_one_bounded_question_for_each_rule() {
    let questions = asked(async |service| {
        let page = Page {
            limit: Some(1),
            ..Page::default()
        };
        service.expand(JOINTS, page).await.unwrap();
    });
    let members = |parent| Query {
        filter: Filter {
            system: Some(PROBLEMS),
            parent_code: Some(parent),
            active_only: true,
            ..Filter::default()
        },
        order: Order::Expansion,
        offset: 0,
        limit: DEFAULT_MAX_EXPANSION + 1,
    };
    let expected = ["PB-100", "PB-200"].map(|parent| format!("{:?}", members(parent)));
    assert_eq!(questions, expected);

    let filtered = asked(async |service| {
        let page = Page {
            filter: Some("left"),
            ..Page::default()
        };
        service.expand(ELBOW, page).await.unwrap();
    });
    assert_eq!(filtered, [format!("{:?}", members("PB-100"))]);
}

#[test]
fn a_search_asks_the_slow_question_only_when_the_page_has_room() {
    let page = |display, limit| Query {
        filter: Filter {
            active_only: true,
            display: Some(display),
            ..Filter::default()
        },
        order: Order::Search,
        offset: 0,
        limit,
    };
    let full = asked(async |service| {
        service
            .search("Aching", None, Some(2), false)
            .await
            .unwrap();
    });
    assert_eq!(
        full,
        [format!("{:?}", page(DisplayMatch::StartsWith("Aching"), 2))]
    );

    let short = asked(async |service| {
        service.search("elbow", None, None, false).await.unwrap();
    });
    assert_eq!(
        short,
        [
            format!("{:?}", page(DisplayMatch::StartsWith("elbow"), 20)),
            format!("{:?}", page(DisplayMatch::MentionsLater("elbow"), 19)),
        ]
    );

    let scoped = asked(async |service| {
        service
            .search("knee", Some(PROCEDURES), Some(1), true)
            .await
            .unwrap();
    });
    let mut query = page(DisplayMatch::StartsWith("knee"), 1);
    query.filter.system = Some(PROCEDURES);
    query.filter.active_only = false;
    assert_eq!(scoped, [format!("{query:?}")]);
}

#[test]
fn nothing_is_asked_when_there_is_nothing_to_ask() {
    let questions = asked(async |service| {
        service.search(" ", None, None, false).await.unwrap();
        service
            .expand(UNDEFINED, Page::default())
            .await
            .unwrap_err();
    });
    assert_eq!(questions, [""; 0]);
}

#[test]
fn a_list_of_codes_answers_like_the_table() {
    let concepts = concepts();
    let filter = Filter {
        system: Some(PROBLEMS),
        active_only: true,
        ..Filter::default()
    };
    assert_eq!(now(concepts.count(&filter)), Ok(6));
    let mut query = Query {
        filter,
        order: Order::NewestFirst,
        offset: 4,
        limit: 10,
    };
    let newest = now(concepts.find(&query)).unwrap();
    let versions: Vec<_> = newest.iter().map(|code| &code.version).collect();
    assert_eq!(versions, ["2026-01", "2025-01"]);

    query.offset = 0;
    query.order = Order::Search;
    query.filter.system = None;
    query.filter.display = Some(DisplayMatch::MentionsLater("ELBOW"));
    let mentions = now(concepts.find(&query)).unwrap();
    assert_eq!(
        displays(&mentions),
        [
            "Aching elbow",
            "Aching elbow",
            "Aching left elbow",
            "Aching right elbow"
        ]
    );
}
