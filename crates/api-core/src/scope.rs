//! What a token lets a program do, as SMART on FHIR writes it: `patient/Observation.rs`.
//!
//! A scope this process cannot read grants nothing. Neither does one with a condition, such as
//! `patient/Observation.rs?category=laboratory`: nothing here can keep to the condition, and all of a kind is
//! more than whoever gave the scope meant.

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

/// One scope: whose records, which kind of resource (`*` for every kind), what may be done, and whether it is
/// only for those that fulfil a condition.
struct Scope<'a> {
    compartment: Compartment,
    resource: &'a str,
    may: &'a str,
    is_conditional: bool,
}

impl<'a> Scope<'a> {
    /// Reads one scope. What follows a `?` is a condition, and all that counts of it is that there is one.
    fn read(text: &'a str) -> Option<Self> {
        let conditional = text.split_once('?').map(|(grant, _)| (grant, true));
        let (grant, is_conditional) = conditional.unwrap_or((text, false));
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
            is_conditional,
        })
    }

    fn grants(&self, resource: &str, interaction: Interaction) -> bool {
        !self.is_conditional && self.names(resource, interaction)
    }

    /// Whether it is about this, for all of the records or for some of them.
    fn names(&self, resource: &str, interaction: Interaction) -> bool {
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

/// Whether it is only a condition that keeps these from granting this, as in `user/Observation.rs?category=laboratory`.
///
/// Whoever gave such a scope meant that there is something to see. So a program that asks for all there is should hear
/// that this is missing.
#[must_use]
pub fn grant_but_for_a_condition<S: AsRef<str>>(
    scopes: &[S],
    resource: &str,
    interaction: Interaction,
) -> bool {
    granted(scopes, resource, interaction).is_none()
        && each(scopes).any(|scope| scope.names(resource, interaction))
}

/// Whether these are for some records only, by their kind as in `user/Observation.rs` or by a condition, and none
/// is for all of every kind.
///
/// What kind of record a request is about is known only to the FHIR interface, so nothing else can keep to it.
#[must_use]
pub fn name_kinds<S: AsRef<str>>(scopes: &[S]) -> bool {
    let mut scopes = each(scopes).peekable();
    scopes.peek().is_some() && scopes.all(|scope| scope.is_conditional || scope.resource != "*")
}

/// Whether any of these is about one patient. Whoever holds one is confined to that chart, also when it has a
/// condition and grants nothing: what was meant to be less than a chart is no token for all patients.
#[must_use]
pub fn confine<S: AsRef<str>>(scopes: &[S]) -> bool {
    each(scopes).any(|scope| scope.compartment == Compartment::Patient)
}
