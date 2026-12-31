//! The demo tokens: a short list that everybody knows, for the people of the demo practice.
//!
//! They are for a laptop or an evaluation. They are published here, so whoever can reach an
//! installation that accepts them can do what these people can, and the log says so when it starts.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use openrunic_database::{
    Database, Filter,
    tables::{
        practice::{Facility, User},
        registration::Patient,
    },
};
use uuid::Uuid;

use crate::{
    Problem,
    principal::{Actor, Principal},
};

/// Where the people of the demo practice work on the day that a demonstration shows, as its own table of buildings
/// calls it.
pub const DEMO_FACILITY: &str = "Cedar Clinic";

const READS: &[&str] = &["user/*.read"];
const READS_AND_WRITES: &[&str] = &["user/*.read", "user/*.write"];

/// Somebody of the demo practice whom everybody can be. An app that is there to be looked at offers them
/// where one signs in.
#[derive(Clone, Copy, Debug)]
pub struct DemoPerson {
    /// What they sign in with.
    pub token: &'static str,
    /// What the practice calls them.
    pub name: &'static str,
    /// What they are there.
    pub role: &'static str,
    email: &'static str,
    /// Why they work with records.
    purpose_of_use: &'static str,
    /// What their token lets a program do. It is written out and does not follow from the role, so that a
    /// role that gets more does not quietly widen a token.
    scopes: &'static [&'static str],
}

/// The staff.
pub const DEMO_STAFF: [DemoPerson; 6] = [
    DemoPerson {
        token: "dev-clinician-a",
        name: "Adaeze Okafor, MD",
        role: "clinician",
        email: "a.okafor@demo.invalid",
        purpose_of_use: "TREAT",
        scopes: READS_AND_WRITES,
    },
    DemoPerson {
        token: "dev-frontdesk-a",
        name: "Fronta Deskly",
        role: "front-desk",
        email: "f.deskly@demo.invalid",
        purpose_of_use: "HOPERAT",
        scopes: READS_AND_WRITES,
    },
    DemoPerson {
        token: "dev-biller-a",
        name: "Reva Claimsworth",
        role: "biller",
        email: "r.claimsworth@demo.invalid",
        purpose_of_use: "HPAYMT",
        scopes: READS_AND_WRITES,
    },
    DemoPerson {
        token: "dev-auditor-a",
        name: "Audita Trailmore, CHC",
        role: "auditor",
        email: "a.trailmore@demo.invalid",
        purpose_of_use: "HCOMPL",
        scopes: READS,
    },
    DemoPerson {
        token: "dev-stockkeeper-a",
        name: "Stocka Shelfward, CPhT",
        role: "stock-keeper",
        email: "s.shelfward@demo.invalid",
        purpose_of_use: "HOPERAT",
        scopes: READS_AND_WRITES,
    },
    DemoPerson {
        token: "dev-readonly-a",
        name: "Reada Overlook",
        role: "read-only",
        email: "r.overlook@demo.invalid",
        // The nearest there is for somebody who may look at everything and change nothing: they review.
        purpose_of_use: "HQUALIMP",
        scopes: READS,
    },
];

/// The patient who signs in to the portal while somebody works on the software.
pub const DEMO_PATIENT: DemoPerson = DemoPerson {
    token: "dev-portal-a",
    name: "Testina Patientsson",
    role: "patient-portal",
    email: "testina.patientsson@example.invalid",
    purpose_of_use: "TREAT",
    scopes: &["patient/*.read", "launch/patient"],
};

/// Who is behind each token.
pub struct DemoTokens {
    database: Database,
    practice: Uuid,
    /// Whether the patient's token counts too.
    portal: bool,
    known: Mutex<HashMap<String, Principal>>,
}

impl DemoTokens {
    /// The tokens for a copy of the demo practice.
    #[must_use]
    pub fn new(database: Database, practice: Uuid, portal: bool) -> Self {
        Self {
            database,
            practice,
            portal,
            known: Mutex::default(),
        }
    }

    /// Whose token this is.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn who(&self, token: &str) -> Result<Option<Principal>, Problem> {
        if self.known(|known| known.is_empty()) {
            // The API can be there before the demo practice is. Nobody is remembered as unknown.
            let people = self.people().await?;
            self.known(|known| known.extend(people));
        }
        Ok(self.known(|known| known.get(token).cloned()))
    }

    /// Everybody who has a token.
    #[cfg(feature = "testing")]
    pub(crate) async fn everybody(&self) -> Result<Vec<Principal>, Problem> {
        self.who("").await?;
        Ok(self.known(|known| known.values().cloned().collect()))
    }

    /// Lets somebody else in with a token of their own.
    #[cfg(feature = "testing")]
    pub(crate) fn add(&self, token: String, principal: Principal) {
        self.known(|known| known.insert(token, principal));
    }

    fn known<T>(&self, look: impl FnOnce(&mut HashMap<String, Principal>) -> T) -> T {
        look(&mut self.known.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Everybody the tokens are for who is in the practice.
    async fn people(&self) -> Result<Vec<(String, Principal)>, Problem> {
        let practice = self.database.practice(self.practice).await?;
        let everything = Filter::default();
        let sites: Vec<Facility> = practice.list(&everything, &[], 0..u32::MAX).await?;
        let sites: Vec<_> = sites.into_iter().map(|site| site.id).collect();
        let emails = DEMO_STAFF.map(|person| person.email);
        let filter = Filter::default().is_one_of("email", emails);
        let users: Vec<User> = practice.list(&filter, &[], 0..u32::MAX).await?;

        let mut people = Vec::new();
        for known in DEMO_STAFF {
            let Some(user) = users.iter().find(|user| user.email == known.email) else {
                continue;
            };
            let name = format!("{} {}", user.given_name, user.family_name);
            let name = match &user.credential {
                Some(credential) => format!("{name}, {credential}"),
                None => name,
            };
            let person = Principal {
                subject: user.id.to_string(),
                practice: self.practice,
                actor: Actor::User,
                name: Some(name),
                roles: vec![known.role.to_owned()],
                facilities: sites.clone(),
                scopes: known.scopes.iter().map(|&scope| scope.to_owned()).collect(),
                own_chart: None,
                purpose_of_use: known.purpose_of_use.to_owned(),
            };
            people.push((known.token.to_owned(), person));
        }
        let known = DEMO_PATIENT;
        let filter = Filter::default().is("email", known.email);
        if self.portal
            && let Some(patient) = practice.find::<Patient>(&filter).await?
        {
            let person = Principal {
                subject: patient.id.to_string(),
                practice: self.practice,
                actor: Actor::Patient,
                name: Some(format!("{} {}", patient.given_name, patient.family_name)),
                roles: vec![known.role.to_owned()],
                facilities: sites,
                scopes: known.scopes.iter().map(|&scope| scope.to_owned()).collect(),
                own_chart: Some(patient.id),
                purpose_of_use: known.purpose_of_use.to_owned(),
            };
            people.push((known.token.to_owned(), person));
        }
        Ok(people)
    }
}
