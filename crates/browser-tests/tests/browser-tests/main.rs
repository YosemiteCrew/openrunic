//! Whether the harness sees what is on a page, does what somebody would do there, and says so when a
//! page is not what a test says it is.
//!
//! The last one matters most. A harness that finds nothing wrong looks the same as an app in which
//! nothing is wrong, so for every way of looking there is a page here on which it has to fail, and the
//! words it fails with are part of what is tested: they are all that somebody has who was not there.
//!
//! The pages are made up here, and the browser is a real one.

#[cfg(test)]
mod accessibility;
#[cfg(test)]
mod acting;
#[cfg(test)]
mod finding;
#[cfg(test)]
mod hearing;
#[cfg(test)]
mod opening;
#[cfg(test)]
mod programs;
#[cfg(test)]
mod reports;
#[cfg(test)]
mod runs;
#[cfg(test)]
mod sessions;
#[cfg(test)]
mod support;
