//! The four questions the rest of the product asks about a coded value.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use crate::{
    CodeStore, Concept, DisplayMatch, Filter, Order, Query, Rule, StoreError, ValueSet, trimmed,
};

/// How many search results a request gets when it does not say. Sized for a drop-down.
pub const DEFAULT_SEARCH_PAGE: usize = 20;
/// How many members of a value set a request gets when it does not say.
pub const DEFAULT_PAGE: usize = 100;
/// The most any one request gets.
pub const MAX_PAGE: usize = 1000;
/// How many members a value set may have before it is refused. Well above any list built by hand,
/// and well below somebody pointing it at an entire code system.
pub const DEFAULT_MAX_EXPANSION: usize = 10_000;

/// Codes and the value sets built from them.
///
/// Coded data is stored as plain strings, which is what lets a deployment load only the systems it
/// is licensed for. The cost is that a string alone cannot render a problem list, fill a picker or
/// refuse a typo. This is where that cost is paid, once.
///
/// No order is left to chance, so a picker does not reshuffle between two runs and the pages of an
/// expansion do not overlap. See [`Order`] for what a store has to keep to.
#[derive(Debug)]
pub struct Terminology<S> {
    store: S,
    value_sets: HashMap<String, ValueSet>,
    max_expansion: usize,
}

/// A code somebody wrote down.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Code<'a> {
    /// The canonical URI of its system.
    pub system: &'a str,
    /// The code.
    pub code: &'a str,
    /// The release it comes from. The newest one loaded when there is none.
    ///
    /// Releases are compared as text. A label may be a version, a date or a serial number, and
    /// guessing which would be worse than saying so.
    pub version: Option<&'a str>,
}

/// Whether a code may be recorded, and if not, why not.
pub type Verdict = Result<Concept, Refusal>;

/// Why a code may not be recorded. Its text is written for a clinician.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// The deployment never loaded this system.
    SystemNotLoaded {
        /// The system asked about.
        system: String,
    },
    /// The system has no such code.
    NoSuchCode {
        /// The system asked about.
        system: String,
        /// The code it does not have.
        code: String,
    },
    /// The publisher has retired the code.
    Retired(Concept),
    /// A good code, and not one this field takes.
    NotInValueSet {
        /// The code.
        concept: Concept,
        /// The value set it is not in.
        value_set: String,
    },
}

/// One page of the codes in a value set.
#[derive(Clone, Debug, PartialEq)]
pub struct Expansion {
    /// How many codes there are in all, so a picker can say "20 of 340".
    pub total: usize,
    /// How many come before this page.
    pub offset: usize,
    /// The page.
    pub concepts: Vec<Concept>,
}

/// Which part of a value set to return.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Page<'a> {
    /// Only codes whose display contains this, in any case.
    pub filter: Option<&'a str>,
    /// How many to pass over first.
    pub offset: usize,
    /// How many to return. Always at least one and never more than [`MAX_PAGE`]: a picker that
    /// asks for none or for a million has made a mistake, and a page serves it better than an
    /// error it cannot show.
    pub limit: Option<usize>,
}

/// Why a question could not be answered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// No code from this system has been loaded: an operator's problem, not a typo.
    SystemNotFound {
        /// The system asked about.
        system: String,
    },
    /// The system is loaded and has no such code.
    CodeNotFound {
        /// The system asked about.
        system: String,
        /// The code it does not have.
        code: String,
        /// The release asked about, when there was one.
        version: Option<String>,
    },
    /// The deployment has no value set of this name.
    ValueSetNotFound {
        /// The name.
        value_set: String,
    },
    /// The value set has more codes than may be listed.
    ExpansionTooLarge {
        /// Its name.
        value_set: String,
        /// The most it may have.
        limit: usize,
    },
    /// The store did not answer.
    StoreUnavailable(StoreError),
}

impl<S: CodeStore> Terminology<S> {
    /// A service over a store and the value sets a practice has defined.
    pub fn new(store: S, value_sets: impl IntoIterator<Item = ValueSet>) -> Self {
        let named = value_sets.into_iter().map(|set| (set.url.clone(), set));
        Self {
            store,
            value_sets: named.collect(),
            max_expansion: DEFAULT_MAX_EXPANSION,
        }
    }

    /// Changes how many codes a value set may have before it is refused.
    #[must_use]
    pub fn with_max_expansion(self, max_expansion: usize) -> Self {
        Self {
            max_expansion,
            ..self
        }
    }

    /// Finds one code, retired or not.
    ///
    /// # Errors
    ///
    /// When it is not there, told apart from a system that was never loaded, or when the store
    /// does not answer.
    pub async fn lookup(&self, code: Code<'_>) -> Result<Concept, Error> {
        if let Some(concept) = self.resolve(code).await? {
            return Ok(concept);
        }
        let system = code.system.to_owned();
        if !self.is_loaded(code.system).await? {
            return Err(Error::SystemNotFound { system });
        }
        Err(Error::CodeNotFound {
            system,
            code: code.code.to_owned(),
            version: code.version.map(ToOwned::to_owned),
        })
    }

    /// Whether a code may be recorded in a field, which may be bound to a value set.
    ///
    /// A retired code is refused unless `retired` allows it, or the value set exists to describe
    /// old records. Allow it when checking what was written years ago: refusing would make the
    /// record unopenable.
    ///
    /// # Errors
    ///
    /// Only for what a clinician cannot cause: a value set nobody defined, or a store that does
    /// not answer. Everything else is a [`Refusal`].
    pub async fn validate(
        &self,
        code: Code<'_>,
        value_set: Option<&str>,
        retired: bool,
    ) -> Result<Verdict, Error> {
        // The value set comes first. Reporting a missing one as "that code is not in it" would
        // send an operator's problem to a clinician.
        let value_set = value_set.map(|url| self.value_set(url)).transpose()?;
        let Some(concept) = self.resolve(code).await? else {
            let system = code.system.to_owned();
            return Ok(Err(if self.is_loaded(code.system).await? {
                Refusal::NoSuchCode {
                    system,
                    code: code.code.to_owned(),
                }
            } else {
                Refusal::SystemNotLoaded { system }
            }));
        };
        let retired = retired || value_set.is_some_and(|set| set.include_retired);
        if !concept.is_active && !retired {
            return Ok(Err(Refusal::Retired(concept)));
        }
        Ok(match value_set {
            Some(set) if !set.contains(&concept) => Err(Refusal::NotInValueSet {
                concept,
                value_set: set.url.clone(),
            }),
            _ => Ok(concept),
        })
    }

    /// One page of the codes in a value set.
    ///
    /// # Errors
    ///
    /// When nobody defined the value set, when it has more codes than may be listed, or when the
    /// store does not answer.
    pub async fn expand(&self, value_set: &str, page: Page<'_>) -> Result<Expansion, Error> {
        let set = self.value_set(value_set)?;
        let too_large = || Error::ExpansionTooLarge {
            value_set: value_set.to_owned(),
            limit: self.max_expansion,
        };
        let limit = page_size(page.limit, DEFAULT_PAGE);

        // One rule and nothing to take away is what almost every field has, and the store can
        // count and page that by itself.
        if let ([rule], [], None) = (set.include.as_slice(), set.exclude.as_slice(), page.filter) {
            let filter = rule.filter(set.include_retired);
            let total = self.store.count(&filter).await?;
            if total > self.max_expansion {
                return Err(too_large());
            }
            let query = Query {
                filter,
                order: Order::Expansion,
                offset: page.offset,
                limit,
            };
            return Ok(Expansion {
                total,
                offset: page.offset,
                concepts: self.store.find(&query).await?,
            });
        }

        // Two rules may select the same code, so members are kept by what makes them that code.
        let mut members = BTreeMap::new();
        for rule in &set.include {
            let query = Query {
                filter: rule.filter(set.include_retired),
                order: Order::Expansion,
                offset: 0,
                // One more than allowed is enough to know there are too many.
                limit: self.max_expansion.saturating_add(1),
            };
            for concept in self.store.find(&query).await? {
                let (system, code, version) = concept.identity();
                let identity = (system.to_owned(), code.to_owned(), version.to_owned());
                members.insert(identity, concept);
            }
            if members.len() > self.max_expansion {
                return Err(too_large());
            }
        }
        let mut concepts: Vec<_> = members
            .into_values()
            .filter(|concept| !set.excludes(concept))
            .filter(|concept| page.filter.is_none_or(|text| concept.mentions(text)))
            .collect();
        concepts.sort_by(|a, b| a.expansion_order().cmp(&b.expansion_order()));
        Ok(Expansion {
            total: concepts.len(),
            offset: page.offset,
            concepts: concepts.into_iter().skip(page.offset).take(limit).collect(),
        })
    }

    /// Finds codes by what they are called, for a picker.
    ///
    /// Displays that start with the text come first, because somebody who has typed three letters
    /// is almost always starting a word. An empty box finds nothing, not everything. Name the
    /// system whenever it is known: without one the whole of a practice's terminology is read.
    ///
    /// # Errors
    ///
    /// When the store does not answer.
    pub async fn search(
        &self,
        text: &str,
        system: Option<&str>,
        limit: Option<usize>,
        retired: bool,
    ) -> Result<Vec<Concept>, Error> {
        let text = trimmed(text);
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let limit = page_size(limit, DEFAULT_SEARCH_PAGE);
        let page = |display, limit| Query {
            filter: Filter {
                system,
                active_only: !retired,
                display: Some(display),
                ..Filter::default()
            },
            order: Order::Search,
            offset: 0,
            limit,
        };
        let starting = page(DisplayMatch::StartsWith(text), limit);
        let mut found = self.store.find(&starting).await?;
        found.sort_by(|a, b| a.search_order().cmp(&b.search_order()));
        // The second question cannot use an index, so it is asked only when the page has room.
        if found.len() < limit {
            let later = page(DisplayMatch::MentionsLater(text), limit - found.len());
            let mut later = self.store.find(&later).await?;
            later.sort_by(|a, b| a.search_order().cmp(&b.search_order()));
            found.append(&mut later);
        }
        Ok(found)
    }

    fn value_set(&self, url: &str) -> Result<&ValueSet, Error> {
        self.value_sets
            .get(url)
            .ok_or_else(|| Error::ValueSetNotFound {
                value_set: url.to_owned(),
            })
    }

    async fn resolve(&self, code: Code<'_>) -> Result<Option<Concept>, StoreError> {
        let codes = [code.code.to_owned()];
        let query = Query {
            filter: Filter {
                system: Some(code.system),
                codes: Some(&codes),
                version: code.version,
                ..Filter::default()
            },
            order: Order::NewestFirst,
            offset: 0,
            limit: 1,
        };
        Ok(self.store.find(&query).await?.into_iter().next())
    }

    /// Whether the system has any codes at all. Asked only once a code was not found, to tell
    /// content nobody loaded from a code somebody mistyped.
    async fn is_loaded(&self, system: &str) -> Result<bool, StoreError> {
        let query = Query {
            filter: Filter {
                system: Some(system),
                ..Filter::default()
            },
            order: Order::Expansion,
            offset: 0,
            limit: 1,
        };
        Ok(!self.store.find(&query).await?.is_empty())
    }
}

impl Rule {
    fn filter(&self, retired: bool) -> Filter<'_> {
        Filter {
            system: Some(&self.system),
            codes: self.codes.as_deref(),
            version: self.version.as_deref(),
            parent_code: self.parent_code.as_deref(),
            active_only: !retired,
            display: None,
        }
    }
}

fn page_size(asked: Option<usize>, default: usize) -> usize {
    asked.unwrap_or(default).clamp(1, MAX_PAGE)
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::StoreUnavailable(error)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SystemNotLoaded { system } => not_loaded(f, system),
            Self::NoSuchCode { system, code } => write!(f, "{code} is not a code in {system}."),
            Self::Retired(concept) => write!(
                f,
                "{} ({}) has been retired in {}.",
                concept.code, concept.display, concept.system
            ),
            Self::NotInValueSet { concept, value_set } => write!(
                f,
                "{} ({}) is not a member of {value_set}.",
                concept.code, concept.display
            ),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SystemNotFound { system } => not_loaded(f, system),
            Self::CodeNotFound {
                system,
                code,
                version,
            } => {
                write!(f, "Code {code} was not found in {system}")?;
                if let Some(version) = version {
                    write!(f, " at version {version}")?;
                }
                f.write_str(".")
            }
            Self::ValueSetNotFound { value_set } => {
                write!(
                    f,
                    "Value set {value_set} is not configured in this deployment."
                )
            }
            Self::ExpansionTooLarge { value_set, limit } => write!(
                f,
                "Value set {value_set} has more than {limit} members; narrow its rules."
            ),
            Self::StoreUnavailable(error) => {
                write!(f, "The terminology store did not answer: {error}")
            }
        }
    }
}

impl std::error::Error for Error {}

fn not_loaded(f: &mut fmt::Formatter<'_>, system: &str) -> fmt::Result {
    write!(f, "Code system {system} is not loaded in this deployment.")
}
