//! What the fields of several requests have in common: text without the space around it, and figures the
//! ledger can keep.

use openrunic_api_core::Problem;
use openrunic_inventory::{Quantity, QuantityError};
use openrunic_schema::{Broken, Issue};
use serde::{Deserialize, Deserializer, Serialize, de::Error};

/// The most of anything that can be sent. [`Quantity::MAX`] is this and a fraction.
pub(crate) const MOST: i64 = 9_007_199_254;

/// What to say about a text with nothing but space in it.
const BLANK: &str = "Too small: expected string to have >=1 characters";

/// What is left of a text without the space around it.
fn words(text: &str) -> &str {
    // A byte-order mark is as invisible as a space, and is what the first cell of an exported table
    // begins with.
    text.trim_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}')
}

/// Reads a text without the space around it.
///
/// A number that was copied off a delivery note brings some along, and a carton that is filed under it
/// is not found when a recall names the number as it is printed. A text that is nothing but space stays
/// as it is, for [`not_blank`] to refuse.
pub(crate) fn trimmed<'de, D: Deserializer<'de>>(source: D) -> Result<String, D::Error> {
    String::deserialize(source).map(without_space)
}

/// The same, for a text that may be left out.
pub(crate) fn maybe_trimmed<'de, D: Deserializer<'de>>(
    source: D,
) -> Result<Option<String>, D::Error> {
    Ok(Option::deserialize(source)?.map(without_space))
}

/// The same, for something that is looked for. An address has no rules that could refuse a blank.
pub(crate) fn sought<'de, D: Deserializer<'de>>(source: D) -> Result<Option<String>, D::Error> {
    let text = maybe_trimmed(source)?;
    if text.as_deref().is_some_and(|text| words(text).is_empty()) {
        return Err(D::Error::custom(BLANK));
    }
    Ok(text)
}

fn without_space(text: String) -> String {
    match words(&text) {
        "" => text,
        words => words.to_owned(),
    }
}

/// Refuses every one of these texts that is nothing but space. One with nothing in it at all is not
/// reported here, because the description of the field does.
pub(crate) fn not_blank<'a>(
    broken: &mut Broken<'_>,
    texts: impl IntoIterator<Item = (&'a str, Option<&'a String>)>,
) {
    for (path, text) in texts {
        let says_something = text.is_none_or(|text| text.is_empty() || !words(text).is_empty());
        broken.unless(says_something, path, BLANK);
    }
}

/// Refuses a figure that the ledger would have to round. One that is out of range is not reported here,
/// because the description of the field does.
pub(crate) fn kept_exactly(broken: &mut Broken<'_>, path: &str, figure: f64) {
    let too_fine = QuantityError::TooFine;
    let fits = Quantity::exact(figure) != Err(too_fine);
    broken.unless(fits, path, &too_fine.to_string());
}

/// A figure somebody has sent, as the ledger counts it.
pub(crate) fn quantity(path: &str, figure: f64) -> Result<Quantity, Problem> {
    Quantity::exact(figure).map_err(|error| Problem::invalid(path, error.to_string()))
}

/// A figure from a table. The column has six decimals, and what was read is the number nearest to that.
pub(crate) fn stored(figure: f64) -> Result<Quantity, Problem> {
    Quantity::nearest(figure).map_err(Problem::internal)
}

/// A quantity or a balance as the number that stands in an answer.
pub(crate) fn figure(amount: impl Serialize) -> Result<f64, Problem> {
    let number = serde_json::to_value(amount).map_err(Problem::internal)?;
    let number = number.as_f64();
    number.ok_or_else(|| Problem::internal("a quantity was not written as a number"))
}

/// Refuses what was sent because of one field, for a reason that is not in the request itself.
pub(crate) fn refused(
    detail: &str,
    path: impl Into<String>,
    message: impl Into<String>,
) -> Problem {
    let issue = Issue {
        path: path.into(),
        message: message.into(),
    };
    Problem::validation(detail, vec![issue])
}
