//! Loading, describing, finding and refusing codes.
//!
//! Every system, code and display in these tests is invented, and every URI is under
//! `example.invalid`, which can never resolve. Real code systems are licensed content, and a test
//! that quoted one would be the mistake this crate exists to prevent.

#[cfg(test)]
mod loader;
#[cfg(test)]
mod queries;
#[cfg(test)]
mod service;
#[cfg(test)]
mod support;
#[cfg(test)]
mod value_sets;
