//! The codec's tests.
//!
//! The round trip is the one that matters. A test of the writer asserts that the pipes hold what its
//! author expected, a test of the reader asserts that it reads what its author wrote, and both pass
//! while a field is written into a position nothing reads back. So each message is written, read and
//! compared whole, and the positions a partner depends on are asserted on the bytes as well.

#[cfg(test)]
mod acknowledgement;
#[cfg(test)]
mod adt;
#[cfg(test)]
mod format;
#[cfg(test)]
mod injection;
#[cfg(test)]
mod orm;
#[cfg(test)]
mod oru;
#[cfg(test)]
mod patient;
#[cfg(test)]
mod support;
#[cfg(test)]
mod time;
#[cfg(test)]
mod vxu;
