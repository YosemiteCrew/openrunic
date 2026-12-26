//! What the assistant can reach, and what it cannot.
//!
//! Most of these run a tool against an API that a test makes up, as a person a test makes up, and
//! look at three things: what the tool asked for, what it gave back, and what it refused. The last is
//! the one that matters. A tool that shows a row of the wrong chart looks exactly like one that works,
//! and so does one that offers a time at which the doctor is with somebody else.
//!
//! Everybody in here is invented.

#[cfg(test)]
mod api;
#[cfg(test)]
mod appointments;
#[cfg(test)]
mod audit;
#[cfg(test)]
mod cases;
#[cfg(test)]
mod catalogue;
#[cfg(test)]
mod chart;
#[cfg(test)]
mod coding;
#[cfg(test)]
mod compartment;
#[cfg(test)]
mod denials;
#[cfg(test)]
mod dependencies;
#[cfg(test)]
mod drafts;
#[cfg(test)]
mod encounters;
#[cfg(test)]
mod patient;
#[cfg(test)]
mod referrals;
#[cfg(test)]
mod registry;
#[cfg(test)]
mod support;
