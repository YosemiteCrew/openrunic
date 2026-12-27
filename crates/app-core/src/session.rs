//! Who is signed in, and for how long.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

/// A session ends after this long without a sign of the person.
pub const IDLE: SignedDuration = SignedDuration::from_mins(15);

/// A session ends after this long whatever happens: one shift.
pub const LONGEST: SignedDuration = SignedDuration::from_hours(12);

/// Who is signed in.
///
/// It is what the page shows in its corner, and nothing is decided from it: what somebody may do is
/// the API's decision, each time.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Person {
    /// The name the API knows them by. It is what the audit trail records.
    pub subject: String,
    /// What the page calls them.
    pub display_name: String,
    /// What they are in the practice, such as `clinician`.
    pub roles: Vec<String>,
}

/// What the cookie holds.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Session {
    /// New each time somebody signs in, so that signing out can end this session and no other.
    pub number: String,
    /// What the API is shown. It leaves this server in the direction of the API and in no other.
    pub token: String,
    pub person: Person,
    #[serde(with = "jiff::fmt::serde::timestamp::millisecond::required")]
    pub started: Timestamp,
    /// The last time somebody was there.
    #[serde(with = "jiff::fmt::serde::timestamp::millisecond::required")]
    pub seen: Timestamp,
}

impl Session {
    /// Both limits are reached when the time is up, not a moment after it.
    pub fn is_live(&self, now: Timestamp) -> bool {
        now < self.started + LONGEST && now < self.seen + IDLE
    }
}

/// The sessions somebody has signed out of.
///
/// Taking the cookie away is not enough. An answer that was on its way while somebody signed out
/// brings a cookie with it and would sign them in again, and a copy of the cookie would go on
/// working. A number stays here until its session would have been over anyway. It is this server's
/// memory only: when it starts again, or when there are two of them, the fifteen minutes decide.
#[derive(Default)]
pub(crate) struct Ended(Mutex<HashMap<String, Timestamp>>);

impl Ended {
    pub fn add(&self, session: &Session, now: Timestamp) {
        let mut ended = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        ended.retain(|_, until| *until > now);
        ended.insert(session.number.clone(), session.started + LONGEST);
    }

    pub fn has(&self, session: &Session) -> bool {
        let ended = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        ended.contains_key(&session.number)
    }
}
