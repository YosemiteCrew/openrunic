//! The codec's tests.
//!
//! The round trip is the one that matters. A test of the writer asserts that the document has the
//! elements its author expected, a test of the reader asserts that it reads what its author wrote, and
//! both pass while a field is written into an element nothing reads back. The practice at the other end
//! finds out, as a missing allergy.
//!
//! What is written is looked at through somebody else's XML parser, because the one at the other end is
//! somebody else's too.

#[cfg(test)]
mod header;
#[cfg(test)]
mod import;
#[cfg(test)]
mod narrative;
#[cfg(test)]
mod sections;
#[cfg(test)]
mod standard;
#[cfg(test)]
mod support;
#[cfg(test)]
mod xml;
