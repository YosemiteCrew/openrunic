//! Where the codes are kept.

use std::{fmt, future::Future};

use crate::Concept;

/// Somewhere codes can be read from. Nothing in this crate writes to one.
///
/// A store answers for one practice. Whoever builds it says which, and since no [`Filter`] can
/// name a practice, no request can reach another's codes.
///
/// The queries are shaped for the indexes the table has: a code is found by practice, system, code
/// and version; an expansion reads practice, system and display in order; and a search asks first
/// for displays that start with the text, which an index can answer, and only then for the rest.
pub trait CodeStore {
    /// One page of the codes a query selects, in its order.
    fn find(
        &self,
        query: &Query<'_>,
    ) -> impl Future<Output = Result<Vec<Concept>, StoreError>> + Send;

    /// How many codes a filter selects.
    fn count(&self, filter: &Filter<'_>) -> impl Future<Output = Result<usize, StoreError>> + Send;
}

/// What the store said when it could not answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoreError(pub String);

/// Which codes, in what order, and which page of them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Query<'a> {
    /// Which codes.
    pub filter: Filter<'a>,
    /// In what order.
    pub order: Order,
    /// How many to pass over first.
    pub offset: usize,
    /// How many to return at most.
    pub limit: usize,
}

/// Which codes. Everything left at its default restricts nothing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Filter<'a> {
    /// From this system.
    pub system: Option<&'a str>,
    /// Any of these codes.
    pub codes: Option<&'a [String]>,
    /// From this release.
    pub version: Option<&'a str>,
    /// Directly under this code.
    pub parent_code: Option<&'a str>,
    /// Not retired.
    pub active_only: bool,
    /// With a display like this.
    pub display: Option<DisplayMatch<'a>>,
}

/// How a display has to match, in any case. The text is what somebody typed, so a `%` in it is a
/// percent sign and not a pattern.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DisplayMatch<'a> {
    /// It starts with the text.
    StartsWith(&'a str),
    /// It has the text further in, and does not start with it.
    MentionsLater(&'a str),
}

/// The orders a query can ask for. Each is total, so that pages never overlap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    /// By version, newest first. Asked about one code only, and no two of its releases have the same
    /// version.
    NewestFirst,
    /// By system, display, code and version.
    Expansion,
    /// By display, system, code and version.
    Search,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

impl Filter<'_> {
    /// Whether it selects this code.
    fn selects(&self, concept: &Concept) -> bool {
        self.system.is_none_or(|system| system == concept.system)
            && self.codes.is_none_or(|codes| codes.contains(&concept.code))
            && self
                .version
                .is_none_or(|version| version == concept.version)
            && self
                .parent_code
                .is_none_or(|parent| concept.parent_code.as_deref() == Some(parent))
            && (concept.is_active || !self.active_only)
            && self.display.is_none_or(|display| match display {
                DisplayMatch::StartsWith(text) => concept.starts_with(text),
                DisplayMatch::MentionsLater(text) => {
                    concept.mentions(text) && !concept.starts_with(text)
                }
            })
    }
}

/// A list of codes is a store.
///
/// It is scanned from end to end, which is right for a test or a handful of demo codes and wrong
/// for a real code system.
impl CodeStore for Vec<Concept> {
    async fn find(&self, query: &Query<'_>) -> Result<Vec<Concept>, StoreError> {
        let mut found: Vec<_> = self
            .iter()
            .filter(|code| query.filter.selects(code))
            .collect();
        match query.order {
            Order::NewestFirst => found.sort_by(|a, b| b.version.cmp(&a.version)),
            Order::Expansion => found.sort_by_key(|code| code.expansion_order()),
            Order::Search => found.sort_by_key(|code| code.search_order()),
        }
        let page = found.into_iter().skip(query.offset).take(query.limit);
        Ok(page.cloned().collect())
    }

    async fn count(&self, filter: &Filter<'_>) -> Result<usize, StoreError> {
        Ok(self.iter().filter(|code| filter.selects(code)).count())
    }
}
