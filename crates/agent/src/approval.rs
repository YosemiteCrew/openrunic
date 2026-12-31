//! Changes that wait for a person, and the confirmation that lets one of them through.
//!
//! A confirmation is a signature over the change, what the tool was sent, who asked, for which practice
//! and until when. Only this program can make it, and it goes to the person along with the change. So it
//! fits that one change and no other, it works once, and it runs out. A model never confirms
//! anything: it is not given a session to do it with.
//!
//! What waits is held in memory and is gone when the program stops, and so is what was confirmed. The
//! person is then shown the change again, which is the safe way round. Before that they are asked to look
//! at the record, because the change may have been made.

use std::{
    collections::{HashMap, hash_map::Entry},
    error, fmt,
    sync::{Mutex, MutexGuard, PoisonError},
};

use aws_lc_rs::{constant_time::verify_slices_are_equal, hmac};
use jiff::SignedDuration;
use openrunic_agent_tools::{Error as ToolError, Principal, Proposal, Tool};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    Misconfigured, Unrecorded,
    hash::{hash_of, hex},
    settings::SECRET,
};

/// How long a change waits: long enough to read it, and short enough that what it rests on still holds.
const WAITS: SignedDuration = SignedDuration::from_mins(15);

/// How long it is remembered after that, so that somebody who comes too late is told so.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(24);

/// The rule against a confirmation that somebody has used before.
const USED: &str = "already-used";

/// The rule against one for a change that is not known here, or not any more.
pub(crate) const UNKNOWN: &str = "unknown-proposal";

/// What confirmations are signed with. It does not print.
#[derive(Clone)]
pub struct SigningKey(hmac::Key);

impl SigningKey {
    /// Makes one from a secret.
    ///
    /// # Errors
    ///
    /// When there is none, or when it is shorter than 32 characters and could be guessed.
    pub fn new(secret: &str) -> Result<Self, Misconfigured> {
        if secret.is_empty() {
            return Err(Misconfigured::new(format!(
                "{SECRET} is required to sign confirmations. Without it a confirmation could not be \
                 bound to what it confirms."
            )));
        }
        if secret.chars().count() < 32 {
            let short = format!("{SECRET} must be at least 32 characters.");
            return Err(Misconfigured::new(short));
        }
        Ok(Self(hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes())))
    }
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SigningKey")
    }
}

/// A change a tool has just prepared.
pub(crate) struct Prepared<'a> {
    pub run: Uuid,
    pub principal: &'a Principal,
    pub tool: &'a Tool,
    /// What the tool was sent.
    pub input: &'a Value,
    pub change: Proposal,
}

/// A change that waits.
pub(crate) struct Pending {
    pub run: Uuid,
    pub tool: &'static str,
    /// The hash of what the tool was sent.
    pub arguments: String,
    pub change: Proposal,
    practice: Uuid,
    scopes: &'static [&'static str],
    until: Instant,
    signature: String,
}

/// The changes that wait, and the confirmations that were used.
#[derive(Default)]
pub(crate) struct Approvals(Mutex<Changes>);

#[derive(Default)]
struct Changes {
    pending: HashMap<Uuid, Pending>,
    /// Until when each of them would have been good.
    used: HashMap<String, Instant>,
}

impl Approvals {
    /// Takes in a change under an id, and gives back what confirms it.
    pub fn add(&self, id: Uuid, prepared: Prepared, key: &SigningKey, now: Instant) -> String {
        let Prepared {
            run,
            principal,
            tool,
            input,
            change,
        } = prepared;
        let tool = &tool.definition;
        let until = Instant::from(*now + WAITS);
        let arguments = hash_of(input);
        let signed = [
            id.to_string(),
            principal.practice.to_string(),
            principal.user.to_string(),
            tool.id.to_owned(),
            arguments.clone(),
            hash_of(&json!(change)),
            until.as_millisecond().to_string(),
        ];
        let signature = hex(hmac::sign(&key.0, signed.join("\n").as_bytes()).as_ref());
        let pending = Pending {
            run,
            tool: tool.id,
            arguments,
            change,
            practice: principal.practice,
            scopes: tool.scopes,
            until,
            signature: signature.clone(),
        };

        let mut changes = self.lock();
        let forgotten = Instant::from(*now - REMEMBERED);
        changes.pending.retain(|_, change| change.until > forgotten);
        changes.used.retain(|_, until| *until > forgotten);
        changes.pending.insert(id, pending);
        signature
    }

    /// Takes out the change somebody confirms, or names the rule that is in the way. What was handed
    /// out counts as used, whatever becomes of it.
    pub fn confirm(
        &self,
        id: Uuid,
        signature: &str,
        input: &Value,
        approver: &Principal,
        now: Instant,
    ) -> Result<Pending, &'static str> {
        let mut changes = self.lock();
        let Changes { pending, used } = &mut *changes;
        // The change is gone by then. That it was confirmed before is the better answer.
        if used.contains_key(signature) {
            return Err(USED);
        }
        let Entry::Occupied(waiting) = pending.entry(id) else {
            return Err(UNKNOWN);
        };
        let change = waiting.get();
        let signature_fits =
            verify_slices_are_equal(change.signature.as_bytes(), signature.as_bytes()).is_ok();
        let holds = |scope: &&str| approver.scopes.iter().any(|held| held == scope);
        let rules = [
            (signature_fits, "signature-mismatch"),
            (now <= change.until, "expired"),
            (hash_of(input) == change.arguments, "input-changed"),
            (approver.practice == change.practice, "wrong-tenant"),
            (change.scopes.iter().all(holds), "approver-lacks-permission"),
        ];
        if let Some((_, rule)) = rules.into_iter().find(|(holds, _)| !holds) {
            return Err(rule);
        }
        let change = waiting.remove();
        used.insert(change.signature.clone(), change.until);
        Ok(change)
    }

    /// Takes out a change nobody wants. Only somebody of the practice it is for can say so.
    pub fn discard(&self, id: Uuid, practice: Uuid) -> Option<Pending> {
        match self.lock().pending.entry(id) {
            Entry::Occupied(waiting) if waiting.get().practice == practice => {
                Some(waiting.remove())
            }
            _ => None,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Changes> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Why nothing came of what somebody decided about a change.
#[derive(Debug)]
pub enum ApprovalError {
    /// The confirmation does not hold, because of this rule. Nothing was done.
    Refused(&'static str),
    /// The API did not make the change, or did not say whether it did. The confirmation is used up all the
    /// same.
    NotSaved(ToolError),
    /// It could not be written down what somebody decided about the change, and then nothing was changed, or
    /// what became of it.
    Unrecorded,
}

impl ApprovalError {
    /// The code a program looks at.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Refused(_) => "AGENT_APPROVAL_INVALID",
            Self::NotSaved(_) | Self::Unrecorded => "AGENT_TOOL_FAILED",
        }
    }
}

impl From<Unrecorded> for ApprovalError {
    fn from(Unrecorded: Unrecorded) -> Self {
        Self::Unrecorded
    }
}

impl fmt::Display for ApprovalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Whoever asks for a change again that was made already has it twice. So they are only told that
        // nothing came of it when that is known.
        match self {
            Self::Refused(USED) => f.write_str(
                "That change was confirmed before. Look at the record before you ask for it again.",
            ),
            Self::Refused(UNKNOWN) => write!(
                f,
                "That confirmation is no longer valid ({UNKNOWN}). Look at the record before you ask for it \
                 again."
            ),
            Self::Refused(rule) => write!(
                f,
                "That confirmation is no longer valid ({rule}). Ask for it again."
            ),
            Self::NotSaved(error) if error.may_have_been_done() => f.write_str(
                "It is not known whether that change was made. Look at the record before you try again.",
            ),
            Self::NotSaved(error) => error.fmt(f),
            Self::Unrecorded => f.write_str(
                "What happened to that change could not be recorded. Look at the record before you \
                 try again.",
            ),
        }
    }
}

impl error::Error for ApprovalError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::NotSaved(error) => Some(error),
            _ => None,
        }
    }
}
