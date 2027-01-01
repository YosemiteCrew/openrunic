//! Where everything is.
//!
//! An app asks at `path::approve(id)`, and the route itself is described with `path::approve("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Which tools somebody has, and which model answers.
pub const TOOLS: &str = "/bff/v0/agent/tools";

/// Where the assistant is asked something.
pub const TURNS: &str = "/bff/v0/agent/turns";

/// Where a session for dictation begins.
pub const REALTIME_SESSIONS: &str = "/bff/v0/agent/realtime/sessions";

/// Where a change that the assistant prepared is made.
#[must_use]
pub fn approve(proposal: impl Display) -> String {
    format!("/bff/v0/agent/proposals/{proposal}/approve")
}

/// Where a change that the assistant prepared is discarded.
#[must_use]
pub fn reject(proposal: impl Display) -> String {
    format!("/bff/v0/agent/proposals/{proposal}/reject")
}
