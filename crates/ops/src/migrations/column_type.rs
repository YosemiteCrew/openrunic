//! Postgres types, compared only as deeply as one question needs: does everything a column holds
//! still fit?
//!
//! A type change rewrites the table. When the new type cannot hold what the old one held, the
//! rewrite fails halfway through an upgrade, on the practice's own data. So the answer is no unless
//! the change is known to be safe: a change reported for nothing costs a reviewer thirty seconds,
//! and one that is missed costs a restore.

use std::fmt;

/// A type, with what is in its brackets apart.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ColumnType {
    /// What Postgres calls it, in capitals. A name in quotes stays as it was written.
    name: String,
    /// A length, or a precision and a scale.
    limits: Vec<String>,
    is_array: bool,
}

/// The names a type can also be written with.
const ALIASES: [(&str, &str); 16] = [
    ("BIGINT", "INT8"),
    ("BIT VARYING", "VARBIT"),
    ("BOOL", "BOOLEAN"),
    ("BPCHAR", "CHAR"),
    ("CHARACTER", "CHAR"),
    ("CHARACTER VARYING", "VARCHAR"),
    ("DECIMAL", "NUMERIC"),
    ("DOUBLE PRECISION", "FLOAT8"),
    ("INT", "INT4"),
    ("INTEGER", "INT4"),
    ("REAL", "FLOAT4"),
    ("SMALLINT", "INT2"),
    ("TIME WITH TIME ZONE", "TIMETZ"),
    ("TIME WITHOUT TIME ZONE", "TIME"),
    ("TIMESTAMP WITH TIME ZONE", "TIMESTAMPTZ"),
    ("TIMESTAMP WITHOUT TIME ZONE", "TIMESTAMP"),
];

/// The changes to another type that keep every value, as long as the new type has no limit.
const WIDER: [(&str, &str); 7] = [
    ("CHAR", "TEXT"),
    ("CHAR", "VARCHAR"),
    ("FLOAT4", "FLOAT8"),
    ("INT2", "INT4"),
    ("INT2", "INT8"),
    ("INT4", "INT8"),
    ("VARCHAR", "TEXT"),
];

/// The types that hold more with a larger limit, and the most without one. For any other type a
/// larger limit proves nothing: `BIT(8)` holds exactly eight bits, and `BIT(16)` refuses them.
const LIMITED: [&str; 10] = [
    "CHAR",
    "FLOAT",
    "INTERVAL",
    "NUMERIC",
    "TIME",
    "TIMESTAMP",
    "TIMESTAMPTZ",
    "TIMETZ",
    "VARBIT",
    "VARCHAR",
];

impl ColumnType {
    /// Reads the words a type is written with. Nothing, when there are none.
    pub fn read(words: &[&str]) -> Option<Self> {
        let mut pieces = words.split(|word| matches!(*word, "(" | ")"));
        let before = pieces.next().unwrap_or_default();
        let limits = pieces.next().unwrap_or_default();
        let after = pieces.next().unwrap_or_default();

        let mut name = [before, after].concat();
        // The schema a type is in comes in front of a dot.
        if let Some(dot) = name.iter().position(|word| *word == ".") {
            name.drain(..=dot);
        }
        let is_array = name.iter().any(|word| is_of_array(word));
        name.retain(|word| !is_of_array(word));
        let name: Vec<String> = name.into_iter().map(in_capitals).collect();
        let name = name.join(" ");

        let limits = limits.split(|word| *word == ",");
        let limits = limits.map(|limit| in_capitals(&limit.concat()));
        let mut limits: Vec<String> = limits.filter(|limit| !limit.is_empty()).collect();
        if limits.is_empty() && matches!(name.as_str(), "CHAR" | "CHARACTER") {
            // Without a length these hold a single character.
            limits.push("1".to_owned());
        }
        let alias = ALIASES.iter().find(|(alias, _)| *alias == name);
        let name = alias.map_or(name, |(_, known)| (*known).to_owned());
        (!name.is_empty()).then_some(Self {
            name,
            limits,
            is_array,
        })
    }

    /// Whether every value of this type is also one of the other. The same type counts, because an
    /// unchanged type is written again whenever something else about its column changes.
    pub fn fits_in(&self, other: &Self) -> bool {
        let without_limit = other.limits.is_empty();
        if self == other {
            return true;
        }
        if self.name != other.name {
            let change = (self.name.as_str(), other.name.as_str());
            let is_array = self.is_array || other.is_array;
            return without_limit && !is_array && WIDER.contains(&change);
        }
        let is_larger = match (self.room(), other.room()) {
            (Some((whole, scale)), Some((new_whole, new_scale))) => {
                whole <= new_whole && scale <= new_scale
            }
            _ => false,
        };
        self.is_array == other.is_array
            && LIMITED.contains(&self.name.as_str())
            && (without_limit || is_larger)
    }

    /// How many digits or characters fit in front of the decimal point, and how many behind it.
    /// `NUMERIC(11,4)` has more digits than `NUMERIC(10,2)`, and still one fewer in front.
    fn room(&self) -> Option<(i64, i64)> {
        let limit = |at: usize| self.limits.get(at)?.parse::<i32>().ok().map(i64::from);
        let scale = limit(1).unwrap_or_default();
        Some((limit(0)? - scale, scale))
    }
}

/// Written with its limits, because they are usually the whole story: a report that says a column
/// goes from `VARCHAR` to `VARCHAR` tells a reviewer that nothing happens.
impl fmt::Display for ColumnType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)?;
        if !self.limits.is_empty() {
            write!(f, "({})", self.limits.join(","))?;
        }
        f.write_str(if self.is_array { "[]" } else { "" })
    }
}

fn in_capitals(word: &str) -> String {
    if word.starts_with('"') {
        word.to_owned()
    } else {
        word.to_ascii_uppercase()
    }
}

/// Whether the word is one of those in `[]`, `[3]` and `ARRAY`. Postgres keeps no size.
fn is_of_array(word: &str) -> bool {
    matches!(word, "[" | "]") || word.eq_ignore_ascii_case("array") || word.parse::<u32>().is_ok()
}
