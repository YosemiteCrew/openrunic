//! An API that answers from a test, and somebody to ask it.
//!
//! Whatever runs a tool needs these for its tests. Two made-up APIs would be two chances that one of
//! them no longer behaves like the real one. Everybody in here is invented.

use std::{
    future,
    sync::{Arc, Mutex, PoisonError},
};

use serde_json::{Value, json};
use uuid::{Uuid, uuid};

use crate::{Answer, ApiClient, Credential, Error, Principal, Request, Surface};

/// The practice the turn is for.
pub const PRACTICE: Uuid = uuid!("018f2b40-0000-7000-8000-000000000001");

/// A practice the turn is not for.
pub const OTHER_PRACTICE: Uuid = uuid!("018f2b40-0000-7000-8000-0000000000ff");

/// Who is asking.
pub const USER: Uuid = uuid!("018f2b40-0000-7000-8000-000000000002");

/// A patient of that practice.
pub const PATIENT: Uuid = uuid!("018f2b40-0000-7000-8000-000000000003");

/// A clinician with no chart open, and the permissions of one.
#[must_use]
pub fn principal() -> Principal {
    let owned = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
    Principal {
        practice: PRACTICE,
        user: USER,
        roles: owned(&["clinician"]),
        surface: Surface::Staff,
        purpose_of_use: "TREAT".to_owned(),
        chart: None,
        scopes: owned(&[
            "patient.read",
            "appointment.read",
            "appointment.write",
            "encounter.read",
            "encounter.write",
            "task.read",
            "task.write",
            "form.read",
            "form.write",
            "user.read",
        ]),
    }
}

/// A credential that is good for nothing.
#[must_use]
pub fn credential() -> Credential {
    Credential::new("Bearer test-token")
}

/// Something that was asked, and as whom.
#[derive(Clone, Debug)]
pub struct Call {
    /// What was asked.
    pub request: Request,
    /// Who asked.
    pub principal: Principal,
    /// What they asked with.
    pub credential: Credential,
}

type Handler = dyn Fn(&Request) -> Result<Value, Error> + Send + Sync;

/// An API that answers what a test tells it to, and remembers what it was asked.
pub struct RecordedApi {
    answer: Box<Handler>,
    calls: Mutex<Vec<Call>>,
}

impl RecordedApi {
    /// An API that gives these answers. An error is what a refusal of the real one would be.
    pub fn new(
        answer: impl Fn(&Request) -> Result<Value, Error> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            answer: Box::new(answer),
            calls: Mutex::default(),
        })
    }

    /// An API that has nothing.
    #[must_use]
    pub fn empty() -> Arc<Self> {
        Self::new(|_| Ok(json!({ "data": [], "page": { "total": 0 } })))
    }

    /// What it was asked, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ApiClient for RecordedApi {
    fn call<'a>(
        &'a self,
        request: Request,
        principal: &'a Principal,
        credential: &'a Credential,
    ) -> Answer<'a> {
        let answer = (self.answer)(&request);
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Call {
                request,
                principal: principal.clone(),
                credential: credential.clone(),
            });
        Box::pin(future::ready(answer))
    }
}
