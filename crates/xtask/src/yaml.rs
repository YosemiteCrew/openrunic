//! Reads a YAML file for a check that judges what is in it.
//!
//! Nobody would notice what was left out or guessed on the way. So whatever is not certain is an error
//! here, with its line: a tag that only some programs know, a number that not all of them read alike, a
//! key that stands twice.
//!
//! Words and numbers are those of the core schema of YAML 1.2, and `<<` brings the entries of one
//! mapping into another as it does for Compose.

use regex::Regex;
use saphyr_parser::{Event, Parser, ScalarStyle, Span};
use serde_json::{Map, Number, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::replace;

/// How many lists and mappings can be inside one another.
const DEEPEST: usize = 128;

/// How much can be in a file, in values and letters, once every alias is replaced by what it stands
/// for. A few lines can stand for more than any memory holds.
const MOST: usize = 1_000_000;

/// What is a number to YAML 1.2, or to Compose, which takes a few words more for one. A word is held
/// against it without its `_`, because Compose passes over them.
const NUMBER: &str = r"(?x) ^ [-+]? (?:
      0[xX][0-9a-fA-F]+ | 0[oO][0-7]+ | 0[bB][01]+
    | (?: [0-9]+ (?: \.[0-9]* )? | \.[0-9]+ ) (?: [eE][-+]?[0-9]+ )?
    | \.(?: inf | Inf | INF | nan | NaN | NAN )
) $";

/// An anchor with a colon in its name, at a place where one can begin.
const COLON_IN_ANCHOR: &str = r"(?:^|[ \t\[{,:])&[^ \t\[\]{},]*:";

/// Reads the one document in this text, or says what is not certain in it and in which line.
///
/// A value that is refused is not shown, because it may be a password.
pub fn read(text: &str) -> Result<Value, String> {
    // Some editors put this in front of a text, and it does not belong to it.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    check_lines(&text)?;
    let mut signs: Vec<_> = text.chars().collect();
    let events = loop {
        match Parser::new_from_iter(signs.iter().copied()).collect::<Result<Vec<_>, _>>() {
            Ok(events) => break events,
            // The bracket that closes a list is often no further in than the key of the list, and
            // this parser refuses that behind some values. A space more changes nothing there.
            Err(error) if error.info() == "invalid indentation" => {
                signs.insert(error.marker().index(), ' ');
            }
            Err(error) => return Err(at(error.marker().line(), error.info())),
        }
    };
    let mut reader = Reader {
        signs: &signs,
        events: &events,
        // The first two say that the text begins, and that a document does.
        next: 2,
        anchors: BTreeMap::new(),
        left: MOST,
        number: pattern(NUMBER)?,
    };
    let document = reader.value(0)?.filter(|document| !document.is_null());
    // And the last two say that they end.
    if let Some((Event::DocumentStart(_), place)) = events.get(reader.next + 1) {
        let why = "a second document begins here, and only one is read";
        return Err(at(place.start.line(), why));
    }
    document.ok_or_else(|| at(1, "there is nothing in this file"))
}

/// Refuses what the parser passes over without a word.
fn check_lines(text: &str) -> Result<(), String> {
    let anchor = pattern(COLON_IN_ANCHOR)?;
    for (line, written) in (1..).zip(text.lines()) {
        if written.starts_with('%') {
            let why =
                "a line that begins with `%` says how to read the file, and none is followed here";
            return Err(at(line, why));
        }
        if written.contains(is_unclear) {
            let why =
                "a character here is forbidden in YAML, or ends the line only for some programs";
            return Err(at(line, why));
        }
        if anchor.is_match(written) {
            let why = "the name of an anchor has a `:` in it, and for some programs it ends there";
            return Err(at(line, why));
        }
    }
    Ok(())
}

/// Whether YAML forbids a character, or ends a line with it in version 1.1 and not in 1.2. Compose goes
/// by 1.1 there, so the two would not read the same file.
fn is_unclear(sign: char) -> bool {
    sign.is_control() && sign != '\t'
        || matches!(
            sign,
            '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
        )
}

fn at(line: usize, why: &str) -> String {
    format!("line {line}: {why}")
}

/// One of the patterns above.
fn pattern(text: &str) -> Result<Regex, String> {
    Regex::new(text).map_err(|error| error.to_string())
}

struct Reader<'e, 't> {
    /// The text, which every [`Span`] is a part of.
    signs: &'e [char],
    /// What the parser found in it, one after the other.
    events: &'e [(Event<'t>, Span)],
    /// Which of it comes next.
    next: usize,
    /// Where each value begins that was read to its end, by the number of its anchor. Those without one
    /// share the 0.
    anchors: BTreeMap<usize, usize>,
    /// How much more there can be of [`MOST`].
    left: usize,
    /// [`NUMBER`].
    number: Regex,
}

impl Reader<'_, '_> {
    /// The value that comes next, or nothing where the list, the mapping or the text ends.
    fn value(&mut self, depth: usize) -> Result<Option<Value>, String> {
        let begins = self.next;
        self.next += 1;
        let Some((event, place)) = self.events.get(begins) else {
            return Ok(None);
        };
        let refused = |why: &str| at(place.start.line(), why);
        if depth > DEEPEST {
            let why = format!("this is inside more than {DEEPEST} lists and mappings");
            return Err(refused(&why));
        }
        let size = match event {
            Event::Scalar(text, ..) => text.len() + 1,
            _ => 1,
        };
        let too_much = "there is too much in this file, with what its aliases stand for";
        let left = self.left.checked_sub(size);
        self.left = left.ok_or_else(|| refused(too_much))?;
        let (anchor, tag, value) = match event {
            Event::Scalar(text, style, anchor, tag) => {
                if self.is_cut_off(text, *style, place) {
                    let why = "this text goes on to the end of the file, which needs a line break";
                    return Err(refused(why));
                }
                // No block of text can begin between brackets, but the parser reads its sign as text.
                if *style == ScalarStyle::Plain && text.starts_with(['|', '>']) {
                    return Err(refused("a word that begins with `|` or `>` needs quotes"));
                }
                let name = tag.as_deref().map(|tag| tag.suffix.as_str());
                (anchor, tag, self.scalar(text, *style, name))
            }
            Event::SequenceStart(anchor, tag) => {
                let mut list = Vec::new();
                while let Some(value) = self.value(depth + 1)? {
                    list.push(value);
                }
                (anchor, tag, Some(Value::Array(list)))
            }
            Event::MappingStart(anchor, tag) => {
                let entries = self.mapping(depth + 1)?;
                (anchor, tag, Some(Value::Object(entries)))
            }
            // What it stands for is read again.
            Event::Alias(anchor) => {
                let Some(begins) = self.anchors.get(anchor) else {
                    return Err(refused("this alias is inside what it stands for"));
                };
                let after = replace(&mut self.next, *begins);
                let value = self.value(depth);
                self.next = after;
                return value;
            }
            _ => return Ok(None),
        };
        if let Some(tag) = tag {
            let fits = value.as_ref().is_none_or(|value| tag.suffix == kind(value));
            if !fits || !tag.is_yaml_core_schema() {
                let why = "a tag here is not one of YAML itself, or does not fit the value";
                return Err(refused(why));
            }
        }
        let unclear = "not every program reads the same number here. Write it in another way, or put \
                       quotes around it when it is text";
        let value = value.ok_or_else(|| refused(unclear))?;
        self.anchors.insert(*anchor, begins);
        Ok(Some(value))
    }

    /// The entries of the mapping that has begun: its own, and those that `<<` brings from others. Its
    /// own win, and then those of the mapping that is named first.
    fn mapping(&mut self, depth: usize) -> Result<Map<String, Value>, String> {
        let mut entries = Map::new();
        let mut others = Vec::new();
        let mut keys = BTreeSet::new();
        while let Some((event, place)) = self.events.get(self.next)
            && let Some(key) = self.value(depth)?
        {
            let refused = |why: &str| at(place.start.line(), why);
            let Value::String(key) = key else {
                return Err(refused("a key has to be text"));
            };
            if !keys.insert(key.clone()) {
                return Err(refused(&format!("`{key}` stands twice in this mapping")));
            }
            if matches!(event, Event::Scalar(_, ScalarStyle::Plain, ..)) && self.is_open(place) {
                return Err(refused("the colon after this key needs a space after it"));
            }
            let is_alias = matches!(self.events.get(self.next), Some((Event::Alias(_), _)));
            let value = self.value(depth)?.ok_or("a key has no value")?;
            if key != "<<" {
                entries.insert(key, value);
                continue;
            }
            // In quotes it is a key like any other to Compose, but gets lost where its mapping is
            // brought into another.
            if !matches!(event, Event::Scalar(_, ScalarStyle::Plain, _, None)) {
                return Err(refused("`<<` has to stand here as it is, without quotes"));
            }
            let named = match value {
                // Compose does not take an alias for a list.
                Value::Array(list) if !is_alias => list,
                one => vec![one],
            };
            for other in named {
                let Value::Object(other) = other else {
                    return Err(refused(
                        "`<<` takes a mapping, or a list of them that is written here",
                    ));
                };
                others.extend(other);
            }
        }
        for (key, value) in others {
            entries.entry(key).or_insert(value);
        }
        Ok(entries)
    }

    /// Whether a block of text ends with the file, and not with a line break. The parser adds one there,
    /// and Compose does not.
    fn is_cut_off(&self, text: &str, style: ScalarStyle, place: &Span) -> bool {
        let is_block = matches!(style, ScalarStyle::Literal | ScalarStyle::Folded);
        let is_last = place.end.index() == self.signs.len() && !self.signs.ends_with(&['\n']);
        is_block && is_last && text.ends_with('\n')
    }

    /// Whether a colon follows, and then the end of an entry between brackets. For Compose such a colon
    /// belongs to the key.
    fn is_open(&self, place: &Span) -> bool {
        let rest = self.signs.iter().skip(place.end.index());
        let mut rest = rest.skip_while(|sign| sign.is_whitespace());
        rest.next() == Some(&':') && matches!(rest.next(), Some(',' | ']' | '}'))
    }

    /// What a scalar is, or nothing for a number that not every program reads alike.
    fn scalar(&self, text: &str, style: ScalarStyle, tag: Option<&str>) -> Option<Value> {
        match tag {
            Some("str") => Some(text.into()),
            None if style != ScalarStyle::Plain => Some(text.into()),
            // A whole number can stand for one that is not.
            Some("float") => self.plain(text).map(|value| value.as_f64().into()),
            _ => self.plain(text),
        }
    }

    /// What a word without quotes is, or nothing for a number that not every program reads alike.
    fn plain(&self, text: &str) -> Option<Value> {
        match text {
            "" | "~" | "null" | "Null" | "NULL" => Some(Value::Null),
            "true" | "True" | "TRUE" => Some(true.into()),
            "false" | "False" | "FALSE" => Some(false.into()),
            _ if text.starts_with('_') || !self.number.is_match(&text.replace('_', "")) => {
                Some(text.into())
            }
            _ => number(text).map(Value::Number),
        }
    }
}

/// The number that YAML 1.2 reads here, unless Compose reads another one or JSON has none like it.
fn number(text: &str) -> Option<Number> {
    let digits = text.trim_start_matches(['-', '+']);
    let is_whole = digits.chars().all(|digit| digit.is_ascii_digit());
    match text.split_at_checked(2) {
        Some(("0x", digits)) => i64::from_str_radix(digits, 16).ok().map(Number::from),
        Some(("0o", digits)) => i64::from_str_radix(digits, 8).ok().map(Number::from),
        // With a 0 in front it has the base 8 for Compose.
        _ if is_whole && digits.len() > 1 && digits.starts_with('0') => None,
        _ if is_whole => text.parse::<i64>().ok().map(Number::from),
        _ => text.parse().ok().and_then(Number::from_f64),
    }
}

/// What YAML calls a value like this, which is also the name of its tag.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(number) if number.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "seq",
        Value::Object(_) => "map",
    }
}
