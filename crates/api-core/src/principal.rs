//! Who is asking.

use std::collections::BTreeSet;

use uuid::Uuid;

use crate::{Permission, permission};

/// What kind of somebody it is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Actor {
    /// Somebody who works at the practice.
    User,
    /// A patient, in the portal.
    Patient,
    /// A program that nobody is in front of.
    Service,
}

impl Actor {
    /// The word for it in a token and in the audit trail.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Patient => "patient",
            Self::Service => "service",
        }
    }
}

/// Who is asking, as the token says it.
#[derive(Clone, Debug, PartialEq)]
pub struct Principal {
    /// Which person or program: the id of a `User` or of a `Patient`.
    pub subject: String,
    /// The practice they belong to. Nothing of any other is within reach.
    pub practice: Uuid,
    /// What kind of somebody it is.
    pub actor: Actor,
    /// What they are called.
    pub name: Option<String>,
    /// Their roles, which decide what they may do.
    pub roles: Vec<String>,
    /// The sites they were granted. With none they see no row that belongs to a site.
    pub facilities: Vec<Uuid>,
    /// The scopes of the token, as they were written.
    pub scopes: Vec<String>,
    /// The one chart they are confined to.
    pub own_chart: Option<Uuid>,
    /// Why they work with records, as an HL7 PurposeOfUse code.
    pub purpose_of_use: String,
}

impl Principal {
    /// What their roles let them do.
    #[must_use]
    pub fn permissions(&self) -> BTreeSet<Permission> {
        permission::of_roles(&self.roles)
    }

    /// Whether it is a patient, who sees no more than their own chart, and of that what is meant for them. Whoever has
    /// the role of the portal is one as well, whatever the token says they are.
    #[must_use]
    pub fn is_patient(&self) -> bool {
        self.actor == Actor::Patient || self.roles.iter().any(|role| role == "patient-portal")
    }
}
