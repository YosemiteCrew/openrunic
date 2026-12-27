//! What a token lets a program do, as SMART on FHIR writes it: `patient/Observation.rs`.
//!
//! A scope this process cannot read grants nothing.

/// Whose records a scope is about, the fewest first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Compartment {
    /// The one patient the program was started for.
    Patient,
    /// Whatever the person who uses the program may see.
    User,
    /// Everything, for a program that nobody is in front of.
    System,
}

/// What somebody wants to do with a kind of resource.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interaction {
    /// Add one.
    Create,
    /// Read one.
    Read,
    /// Change one.
    Update,
    /// Remove one.
    Delete,
    /// Look for some.
    Search,
}

impl Interaction {
    /// The letter for it in a scope, and whether it is one of those that change nothing.
    const fn letter(self) -> (char, bool) {
        match self {
            Self::Create => ('c', false),
            Self::Read => ('r', true),
            Self::Update => ('u', false),
            Self::Delete => ('d', false),
            Self::Search => ('s', true),
        }
    }
}

/// One scope: whose records, which kind of resource (`*` for every kind), and what may be done.
struct Scope<'a> {
    compartment: Compartment,
    resource: &'a str,
    may: &'a str,
}

impl<'a> Scope<'a> {
    /// Reads one scope. What follows a `?` narrows it by a search, which is not looked at.
    fn read(text: &'a str) -> Option<Self> {
        let (grant, _) = text.split_once('?').unwrap_or((text, ""));
        let (compartment, rest) = grant.split_once('/')?;
        let (resource, may) = rest.split_once('.')?;
        let compartment = match compartment {
            "patient" => Compartment::Patient,
            "user" => Compartment::User,
            "system" => Compartment::System,
            _ => return None,
        };
        let letters =
            |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphabetic());
        if resource != "*" && !letters(resource) {
            return None;
        }
        let known = matches!(may, "*" | "read" | "write");
        // Each letter once. No server writes one twice, and what cannot be read grants nothing.
        let once = |letter| may.matches(letter).count() == 1 && "cruds".contains(letter);
        (known || !may.is_empty() && may.chars().all(once)).then_some(Self {
            compartment,
            resource,
            may,
        })
    }

    fn grants(&self, resource: &str, interaction: Interaction) -> bool {
        let (letter, reads) = interaction.letter();
        (self.resource == "*" || self.resource == resource)
            && match self.may {
                "*" => true,
                "read" => reads,
                "write" => !reads,
                letters => letters.contains(letter),
            }
    }
}

/// Every scope that can be read. One entry of a list may hold several.
fn each<S: AsRef<str>>(scopes: &[S]) -> impl Iterator<Item = Scope<'_>> {
    let words = scopes
        .iter()
        .flat_map(|entry| entry.as_ref().split_whitespace());
    words.filter_map(Scope::read)
}

/// The fewest records among the scopes that grant this, or none when no scope does.
///
/// A program that was started for one patient often carries a scope of its user as well. The patient
/// is then a limit on what it sees and not a hint about where to begin, so the narrow one counts.
///
/// ```
/// use openrunic_api_core::scope::{Compartment, Interaction, granted};
///
/// let scopes = ["user/*.read", "patient/Observation.rs"];
/// assert_eq!(granted(&scopes, "Observation", Interaction::Read), Some(Compartment::Patient));
/// assert_eq!(granted(&scopes, "Condition", Interaction::Search), Some(Compartment::User));
/// assert_eq!(granted(&scopes, "Condition", Interaction::Create), None);
/// ```
#[must_use]
pub fn granted<S: AsRef<str>>(
    scopes: &[S],
    resource: &str,
    interaction: Interaction,
) -> Option<Compartment> {
    let granting = each(scopes).filter(|scope| scope.grants(resource, interaction));
    granting.map(|scope| scope.compartment).min()
}

/// Whether these are for single kinds of records, such as `user/Observation.rs`, and none is for every kind.
///
/// What kind of record a request is about is known only to the FHIR interface, so nothing else can keep to it.
#[must_use]
pub fn name_kinds<S: AsRef<str>>(scopes: &[S]) -> bool {
    let mut scopes = each(scopes).peekable();
    scopes.peek().is_some() && scopes.all(|scope| scope.resource != "*")
}

/// Whether any of these is about one patient. Whoever holds one is confined to that chart.
#[must_use]
pub fn confine<S: AsRef<str>>(scopes: &[S]) -> bool {
    each(scopes).any(|scope| scope.compartment == Compartment::Patient)
}
