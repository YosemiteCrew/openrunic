//! JSON as JavaScript writes it, down to the last character.
//!
//! Two readers depend on the exact text. The audit log hashes its entries as JSON, so an entry has
//! to come out the same for as long as the log is kept. And a program that reads the API has always
//! been sent `30` for thirty, where Rust would write `30.0` for a number that can have a fraction.

use std::io::{self, Write};

use serde::Serialize;
use serde_json::ser::{Formatter, Serializer};

/// Writes a value as JSON.
///
/// # Errors
///
/// When the value cannot be JSON, such as a map with lists for keys.
pub fn write(value: &impl Serialize) -> Result<Vec<u8>, serde_json::Error> {
    let mut written = Vec::new();
    value.serialize(&mut Serializer::with_formatter(&mut written, JavaScript))?;
    Ok(written)
}

struct JavaScript;

impl Formatter for JavaScript {
    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        // Beyond where the exponent starts, the two languages part on the last digit when a number
        // is exactly between two: JavaScript takes the even one.
        writer.write_all(ryu_js::Buffer::new().format(value).as_bytes())
    }
}
