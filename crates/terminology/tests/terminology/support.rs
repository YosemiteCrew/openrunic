//! The codes and value sets the tests share, and a store that remembers what it was asked.

use std::{
    pin::pin,
    sync::Mutex,
    task::{Context, Poll, Waker},
};

use openrunic_terminology::{
    Code, CodeStore, Concept, Filter, Query, Rule, StoreError, Terminology, ValueSet,
};
use serde_json::json;

pub const PROBLEMS: &str = "http://example.invalid/fs/demo-problems";
pub const PROCEDURES: &str = "http://example.invalid/fs/demo-procedures";
/// A system nobody loaded.
pub const UNLOADED: &str = "http://example.invalid/fs/demo-nothing";

pub const ELBOW: &str = "http://example.invalid/vs/elbow-problems";
pub const JOINTS: &str = "http://example.invalid/vs/joint-problems";
pub const OVERLAPPING: &str = "http://example.invalid/vs/overlapping-problems";
pub const LISTED: &str = "http://example.invalid/vs/explicit-procedures";
pub const MINUS_LEFT: &str = "http://example.invalid/vs/problems-minus-left";
pub const ALL_RELEASES: &str = "http://example.invalid/vs/all-problem-releases";
pub const HISTORICAL: &str = "http://example.invalid/vs/historical-problems";
pub const NO_RULES: &str = "http://example.invalid/vs/no-rules";
/// A value set nobody defined.
pub const UNDEFINED: &str = "http://example.invalid/vs/not-configured-here";

/// Runs a future that never waits, which is every future over a store in memory.
pub fn now<F: Future>(future: F) -> F::Output {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("a store in memory answers at once"),
    }
}

pub fn problem(code: &str, display: &str, version: &str, parent: Option<&str>) -> Concept {
    Concept {
        system: PROBLEMS.to_owned(),
        code: code.to_owned(),
        display: display.to_owned(),
        version: version.to_owned(),
        parent_code: parent.map(ToOwned::to_owned),
        is_active: true,
        properties: None,
    }
}

/// Two releases of one code, two levels, a retired code in each system and one with properties.
/// They are backwards, so that nothing comes out in order by accident.
pub fn concepts() -> Vec<Concept> {
    let procedure = |code, display| Concept {
        system: PROCEDURES.to_owned(),
        ..problem(code, display, "2026-01", None)
    };
    let mut concepts = vec![
        problem("PB-100", "Aching elbow", "2025-01", None),
        problem("PB-100", "Aching elbow", "2026-01", None),
        problem("PB-110", "Aching left elbow", "2026-01", Some("PB-100")),
        problem("PB-111", "Aching right elbow", "2026-01", Some("PB-100")),
        problem("PB-200", "Bruised knee", "2026-01", None),
        problem("PB-210", "Bruised left knee", "2026-01", Some("PB-200")),
        Concept {
            is_active: false,
            ..problem("PB-900", "Retired swelling entry", "2026-01", None)
        },
        Concept {
            properties: json!({ "defaultMinutes": 15 }).as_object().cloned(),
            ..procedure("PR-10", "Elbow examination")
        },
        procedure("PR-20", "Knee examination"),
        Concept {
            is_active: false,
            ..procedure("PR-30", "Withdrawn examination")
        },
    ];
    concepts.reverse();
    concepts
}

pub fn rule(system: &str) -> Rule {
    Rule {
        system: system.to_owned(),
        ..Rule::default()
    }
}

pub fn children_of(parent: &str) -> Rule {
    Rule {
        parent_code: Some(parent.to_owned()),
        ..rule(PROBLEMS)
    }
}

pub fn listed(system: &str, codes: &[&str]) -> Rule {
    Rule {
        codes: Some(codes.iter().map(ToString::to_string).collect()),
        ..rule(system)
    }
}

/// One value set for each interesting shape, named for what it shows.
pub fn value_sets() -> Vec<ValueSet> {
    let set = |url: &str, include| ValueSet {
        url: url.to_owned(),
        include,
        ..ValueSet::default()
    };
    let this_year = Rule {
        version: Some("2026-01".to_owned()),
        ..rule(PROBLEMS)
    };
    vec![
        set(ELBOW, vec![children_of("PB-100")]),
        set(JOINTS, vec![children_of("PB-100"), children_of("PB-200")]),
        set(
            OVERLAPPING,
            vec![
                children_of("PB-100"),
                listed(PROBLEMS, &["PB-110", "PB-200"]),
            ],
        ),
        set(LISTED, vec![listed(PROCEDURES, &["PR-10", "PR-20"])]),
        ValueSet {
            exclude: vec![listed(PROBLEMS, &["PB-110", "PB-210"])],
            ..set(MINUS_LEFT, vec![this_year])
        },
        set(ALL_RELEASES, vec![rule(PROBLEMS)]),
        ValueSet {
            include_retired: true,
            ..set(HISTORICAL, vec![rule(PROBLEMS)])
        },
        set(NO_RULES, vec![]),
    ]
}

pub fn service() -> Terminology<Vec<Concept>> {
    Terminology::new(concepts(), value_sets())
}

pub fn code<'a>(system: &'a str, code: &'a str) -> Code<'a> {
    Code {
        system,
        code,
        version: None,
    }
}

pub fn displays(concepts: &[Concept]) -> Vec<&str> {
    concepts
        .iter()
        .map(|concept| concept.display.as_str())
        .collect()
}

/// A store over a list that writes down every question it is asked.
#[derive(Debug, Default)]
pub struct Recording {
    concepts: Vec<Concept>,
    pub asked: Mutex<Vec<String>>,
}

impl Recording {
    pub fn new() -> Self {
        Self {
            concepts: concepts(),
            ..Self::default()
        }
    }

    /// Every question so far, forgetting them.
    pub fn questions(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

impl CodeStore for &Recording {
    async fn find(&self, query: &Query<'_>) -> Result<Vec<Concept>, StoreError> {
        self.asked.lock().unwrap().push(format!("{query:?}"));
        self.concepts.find(query).await
    }

    async fn count(&self, filter: &Filter<'_>) -> Result<usize, StoreError> {
        self.asked.lock().unwrap().push(format!("{filter:?}"));
        self.concepts.count(filter).await
    }
}

/// A store that returns every page the wrong way round.
#[derive(Debug)]
pub struct Backwards;

impl CodeStore for Backwards {
    async fn find(&self, query: &Query<'_>) -> Result<Vec<Concept>, StoreError> {
        let mut found = concepts().find(query).await?;
        found.reverse();
        Ok(found)
    }

    async fn count(&self, filter: &Filter<'_>) -> Result<usize, StoreError> {
        concepts().count(filter).await
    }
}

/// A store that cannot be reached.
#[derive(Debug)]
pub struct Unreachable;

impl CodeStore for Unreachable {
    async fn find(&self, _: &Query<'_>) -> Result<Vec<Concept>, StoreError> {
        Err(StoreError("connection terminated".to_owned()))
    }

    async fn count(&self, _: &Filter<'_>) -> Result<usize, StoreError> {
        Err(StoreError("connection terminated".to_owned()))
    }
}
