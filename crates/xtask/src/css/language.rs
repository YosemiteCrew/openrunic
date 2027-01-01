//! What there is in CSS, and whether what somebody wrote is part of it.

use super::words::{Kind, Word, between_commas, closing};
use std::collections::{BTreeSet, HashMap};

/// Every property and every at-rule there is, and what may be written in each of them.
///
/// `language.txt` says it in the notation of the specifications, and explains the notation.
pub struct Language {
    definitions: HashMap<&'static str, Syntax>,
}

/// What may be written in a place.
#[derive(Debug)]
pub enum Syntax {
    Word(String),
    /// A comma between two parts, one of which may be left out, and the comma with it.
    Comma,
    /// Whatever stands under this name in the list, or a kind of value that a list cannot give. A
    /// number has to lie between the two.
    Named(String, f64, f64),
    InThisOrder(Vec<Self>),
    OneOf(Vec<Self>),
    /// Each part at most once, and with `every` none of them missing.
    InAnyOrder {
        parts: Vec<Self>,
        every: bool,
    },
    Repeated {
        part: Box<Self>,
        least: usize,
        most: usize,
        with_commas: bool,
    },
    NotEmpty(Box<Self>),
}

impl Language {
    /// Reads the list.
    pub fn read() -> Result<Self, String> {
        let lines = include_str!("language.txt").lines();
        let definitions = lines
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let (name, syntax) = line.split_once(" =").unwrap_or((line, ""));
                Ok((name, Syntax::read(syntax)?))
            })
            .collect::<Result<_, String>>()?;
        Ok(Self { definitions })
    }

    /// Whether a name is one of those that a list gives.
    pub fn lists(&self, list: &str, name: &str) -> bool {
        self.definitions
            .get(list)
            .is_some_and(|syntax| self.names(syntax, name))
    }

    fn names(&self, syntax: &Syntax, name: &str) -> bool {
        match syntax {
            Syntax::Word(word) => word == name,
            Syntax::Named(list, ..) => self.lists(list, name),
            Syntax::OneOf(parts) => parts.iter().any(|part| self.names(part, name)),
            _ => false,
        }
    }

    /// Whether an at-rule has settings of its own in its block, and not rules or properties.
    pub fn has_settings(&self, at_rule: &str) -> bool {
        let settings = format!("@{at_rule} '");
        self.definitions
            .keys()
            .any(|name| name.starts_with(&settings))
    }

    /// Whether these words may stand in a place, or nothing when there is no such place.
    pub fn allows(&self, place: &str, words: &[Word<'_>]) -> Option<bool> {
        let syntax = self.definitions.get(place)?;
        Some(self.fits(syntax, words))
    }

    /// Whether these words are what the definition asks for, from the first to the last.
    pub fn fits(&self, syntax: &Syntax, words: &[Word<'_>]) -> bool {
        let reading = Reading {
            language: self,
            words,
            range: ANY,
        };
        reading.read(syntax, 0).contains(&words.len())
    }
}

impl Syntax {
    /// Reads one definition.
    pub fn read(definition: &str) -> Result<Self, String> {
        let mut definition = Definition { rest: definition };
        let syntax = definition.joined(&["|", "||", "&&"])?;
        if definition.rest.is_empty() {
            return Ok(syntax);
        }
        Err(format!(
            "nothing opens the bracket before `{}`",
            definition.rest
        ))
    }
}

/// What is left to read of a definition.
struct Definition<'d> {
    rest: &'d str,
}

impl<'d> Definition<'d> {
    fn take(&mut self, sign: &str) -> bool {
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    /// Takes everything up to this sign, and the sign.
    fn up_to(&mut self, sign: char) -> Result<&'d str, String> {
        let (before, after) = self
            .rest
            .split_once(sign)
            .ok_or_else(|| format!("there is no `{sign}` in `{}`", self.rest))?;
        self.rest = after;
        Ok(before)
    }

    /// Reads parts that the first of these signs joins. Each one after it binds tighter, and a
    /// space binds tightest.
    fn joined(&mut self, signs: &[&str]) -> Result<Syntax, String> {
        let Some((sign, tighter)) = signs.split_first() else {
            return self.in_this_order();
        };
        let mut parts = vec![self.joined(tighter)?];
        while self.take(sign) {
            parts.push(self.joined(tighter)?);
        }
        Ok(match *sign {
            _ if parts.len() == 1 => parts.swap_remove(0),
            "|" => Syntax::OneOf(parts),
            sign => Syntax::InAnyOrder {
                parts,
                every: sign == "&&",
            },
        })
    }

    fn in_this_order(&mut self) -> Result<Syntax, String> {
        let mut parts = Vec::new();
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.is_empty() || self.rest.starts_with(['|', '&', ']']) {
                break;
            }
            let part = self.part()?;
            parts.push(self.how_often(part)?);
        }
        Ok(match parts.len() {
            1 => parts.swap_remove(0),
            _ => Syntax::InThisOrder(parts),
        })
    }

    fn part(&mut self) -> Result<Syntax, String> {
        if self.take("[") {
            let group = self.joined(&["|", "||", "&&"])?;
            self.up_to(']')?;
            return Ok(group);
        }
        if self.take("<") {
            let named = self.up_to('>')?;
            let (name, range) = named.split_once(" [").unwrap_or((named, "-∞,∞"));
            // The library that reads numbers knows infinity by another name, and no units.
            let end = |end: &str| {
                let end = end.replace('∞', "inf");
                let number = end.trim_end_matches(char::is_alphabetic).parse();
                number
                    .or_else(|_| end.parse())
                    .map_err(|_| format!("what is `{named}`?"))
            };
            let (least, most) = range
                .trim_end_matches(']')
                .split_once(',')
                .unwrap_or_default();
            // The name of another property is in quotes, and stands under it in the list.
            let list = match name.starts_with('\'') {
                true => name.to_owned(),
                false => format!("<{name}>"),
            };
            return Ok(Syntax::Named(list, end(least)?, end(most)?));
        }
        if self.take("'") {
            let sign = self.up_to('\'')?;
            return Ok(Syntax::Word(sign.to_owned()));
        }
        if self.take(",") {
            return Ok(Syntax::Comma);
        }
        let is_letter = |sign: char| sign.is_alphanumeric() || "-_@%.".contains(sign);
        let length = self
            .rest
            .find(|sign| !is_letter(sign))
            .unwrap_or(self.rest.len());
        let after = self.rest.get(length..).unwrap_or_default();
        // A bracket belongs to the name before it, and any other sign stands for itself.
        let length = match length == 0 || after.starts_with('(') {
            true => length + after.chars().next().map_or(0, char::len_utf8),
            false => length,
        };
        let (word, rest) = self
            .rest
            .split_at_checked(length)
            .unwrap_or((self.rest, ""));
        self.rest = rest;
        Ok(Syntax::Word(word.to_owned()))
    }

    fn how_often(&mut self, mut part: Syntax) -> Result<Syntax, String> {
        loop {
            let with_commas = self.take("#");
            let (least, most) = if self.take("{") {
                let times = self.up_to('}')?;
                let (least, most) = times.split_once(',').unwrap_or((times, times));
                let number =
                    |text: &str| text.parse().map_err(|_| format!("how often is `{times}`?"));
                (number(least)?, number(most)?)
            } else if with_commas || self.take("+") {
                (1, usize::MAX)
            } else if self.take("*") {
                (0, usize::MAX)
            } else if self.take("?") {
                (0, 1)
            } else if self.take("!") {
                part = Syntax::NotEmpty(Box::new(part));
                continue;
            } else {
                return Ok(part);
            };
            part = Syntax::Repeated {
                part: Box::new(part),
                least,
                most,
                with_commas,
            };
        }
    }
}

/// Where a definition does not say how large a number can be.
const ANY: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);

/// What a number can count, each with the list of its units.
const MEASURES: &[(&str, &str)] = &[
    ("length", "<length-unit>"),
    ("angle", "<angle-unit>"),
    ("time", "<time-unit>"),
    ("frequency", "<frequency-unit>"),
    ("resolution", "<resolution-unit>"),
    ("flex", "<flex-unit>"),
    ("decibel", "<decibel-unit>"),
    ("semitones", "<semitones-unit>"),
];

/// The functions that calculate, and what comes out, or nothing where it is the kind of value that
/// goes in.
const SUMS: &[(&str, Option<&str>)] = &[
    ("abs", None),
    ("acos", Some("angle")),
    ("asin", Some("angle")),
    ("atan", Some("angle")),
    ("atan2", Some("angle")),
    ("calc", None),
    ("calc-size", Some("length")),
    ("clamp", None),
    ("cos", Some("number")),
    ("exp", Some("number")),
    ("hypot", None),
    ("log", Some("number")),
    ("max", None),
    ("min", None),
    ("mod", None),
    ("pow", Some("number")),
    ("rem", None),
    ("round", None),
    ("sign", Some("number")),
    ("sin", Some("number")),
    ("sqrt", Some("number")),
    ("tan", Some("number")),
];

/// The numbers that have a name in a sum.
const CONSTANTS: &[&str] = &["e", "pi", "infinity", "-infinity", "nan"];

/// Whether a function calculates.
pub fn is_sum(word: &Word<'_>) -> bool {
    word.kind == Kind::Function && SUMS.iter().any(|(name, _)| *name == word.name())
}

/// The kinds of value that a sum is made of. None are named when only the browser can know.
type Kinds = BTreeSet<&'static str>;

/// Words that are being compared with a definition.
struct Reading<'r> {
    language: &'r Language,
    words: &'r [Word<'r>],
    /// Between which two a number has to lie, unless the definition says so where it asks for it.
    range: (f64, f64),
}

impl Reading<'_> {
    /// Where one can have got to after reading this from here. That can be more than one place,
    /// because a definition can often be read in several ways.
    fn read(&self, syntax: &Syntax, from: usize) -> BTreeSet<usize> {
        match syntax {
            Syntax::Word(text) => {
                let word = self.words.get(from).filter(|word| word.is(text));
                word.map(|_| from + 1).into_iter().collect()
            }
            Syntax::Comma => self.comma(from).into_iter().collect(),
            Syntax::Named(name, least, most) => {
                let own = (*least, *most);
                let range = if own == ANY { self.range } else { own };
                let reading = Reading { range, ..*self };
                match self.language.definitions.get(name.as_str()) {
                    Some(syntax) => reading.read(syntax, from),
                    None => reading.value(name, from).into_iter().collect(),
                }
            }
            Syntax::InThisOrder(parts) => {
                parts.iter().fold(BTreeSet::from([from]), |places, part| {
                    places
                        .iter()
                        .flat_map(|&place| self.read(part, place))
                        .collect()
                })
            }
            Syntax::OneOf(parts) => parts
                .iter()
                .flat_map(|part| self.read(part, from))
                .collect(),
            Syntax::InAnyOrder { parts, every } => self.in_any_order(parts, *every, from),
            Syntax::Repeated {
                part,
                least,
                most,
                with_commas,
            } => {
                let mut places = BTreeSet::from([from]);
                let mut ends = BTreeSet::new();
                for time in 0..=*most {
                    if time >= *least {
                        ends.extend(&places);
                    }
                    if time == *most || places.is_empty() {
                        break;
                    }
                    let next = places
                        .iter()
                        .filter_map(|&place| match *with_commas && time > 0 {
                            true => self.comma(place),
                            false => Some(place),
                        });
                    let next = next.flat_map(|place| self.read(part, place));
                    // Coming to the same place once more leads nowhere new.
                    places = next.filter(|place| !ends.contains(place)).collect();
                }
                ends
            }
            Syntax::NotEmpty(part) => {
                let mut places = self.read(part, from);
                places.remove(&from);
                places
            }
        }
    }

    fn in_any_order(&self, parts: &[Syntax], every: bool, from: usize) -> BTreeSet<usize> {
        // Which parts were read, as the bits of a number, and where that led.
        let mut found = BTreeSet::from([(0_u64, from)]);
        let mut open = vec![(0_u64, from)];
        while let Some((read, place)) = open.pop() {
            for (nth, part) in parts.iter().enumerate() {
                let bit = 1 << nth;
                if read & bit != 0 {
                    continue;
                }
                for end in self.read(part, place) {
                    if (every || end > place) && found.insert((read | bit, end)) {
                        open.push((read | bit, end));
                    }
                }
            }
        }
        let all = (1 << parts.len()) - 1;
        let is_enough = |read: u64| if every { read == all } else { read != 0 };
        let found = found.into_iter().filter(|(read, _)| is_enough(*read));
        found.map(|(_, place)| place).collect()
    }

    /// A comma stands between two parts. Where one of them is missing, there is none.
    fn comma(&self, from: usize) -> Option<usize> {
        let is_start = from
            .checked_sub(1)
            .and_then(|before| self.words.get(before));
        let is_start = is_start.is_none_or(|before| {
            before.kind == Kind::Function || before.kind == Kind::Sign && !before.closes()
        });
        let is_end = |at: usize| {
            let after = self.words.get(at);
            after.is_none_or(|after| after.closes() || after.text == "/")
        };
        if self.words.get(from).is_some_and(|word| word.text == ",") {
            return (!is_start && !is_end(from + 1)).then_some(from + 1);
        }
        (is_start || is_end(from)).then_some(from)
    }

    /// Reads a kind of value that a list cannot give, and says where it ends.
    fn value(&self, name: &str, from: usize) -> Option<usize> {
        let word = self.words.get(from)?;
        let is_name = word.kind == Kind::Name;
        let fits = match name {
            "<ident>" | "<ident-token>" | "<style-feature-name>" => is_name,
            "<custom-ident>" | "<line-name>" => {
                let is_taken = self.language.lists("<css-wide-keyword>", &word.name());
                let is_line = name != "<line-name>" || !word.is("span") && !word.is("auto");
                is_name && !is_taken && !word.is("default") && is_line
            }
            "<dashed-ident>" | "<custom-property-name>" => is_name && word.text.starts_with("--"),
            "<string>" | "<string-token>" => word.kind == Kind::Text,
            "<url-token>" => word.kind == Kind::Address,
            "<function-token>" => word.kind == Kind::Function,
            "<at-keyword-token>" => word.kind == Kind::At,
            "<id-selector>" => word.kind == Kind::Hash,
            "<hex-color>" => word.kind == Kind::Hash && is_hex_colour(word.text),
            "<attr-unit>" => is_name || word.text == "%",
            "<any-value>" | "<declaration-value>" => {
                return self.anything(name == "<any-value>", from);
            }
            "<urange>" => return self.characters(from),
            _ => return self.amount(name, from),
        };
        fits.then_some(from + 1)
    }

    /// Everything up to the bracket that closes, or to a sign that ends a value.
    fn anything(&self, with_every_sign: bool, from: usize) -> Option<usize> {
        let mut at = from;
        while let Some(word) = self.words.get(at) {
            if word.closes() || !with_every_sign && ["!", ";"].contains(&word.text) {
                break;
            }
            at = closing(self.words, at) + 1;
        }
        (at > from).then_some(at)
    }

    /// The characters that a font is for, such as `U+0025-00FF`. It is not made of words.
    fn characters(&self, from: usize) -> Option<usize> {
        let words = self.words.get(from..)?;
        let part = *between_commas(words).first()?;
        let text: String = part.iter().map(|word| word.text).collect();
        let is_number = |number: &str| {
            let is_digit = |sign: char| sign == '?' || sign.is_ascii_hexdigit();
            (1..=6).contains(&number.len()) && number.chars().all(is_digit)
        };
        let range = text.strip_prefix(['U', 'u'])?.strip_prefix('+')?;
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        (is_number(first) && is_number(last)).then_some(from + part.len())
    }

    /// A number, or a sum that comes to one.
    fn amount(&self, name: &str, from: usize) -> Option<usize> {
        let (least, most) = self.range;
        let word = self.words.get(from)?;
        let amount = word.amount();
        if amount.is_none() && !is_sum(word) || amount.is_some_and(|it| it < least || it > most) {
            return None;
        }
        let (kinds, end) = self.operand(from)?;
        let is_number = kinds.contains("number");
        let is_whole = amount.is_none() || !word.text.contains(['.', 'e', 'E']);
        let fits = match name {
            "<integer>" => is_number && is_whole,
            "<zero>" => is_number && amount == Some(0.0),
            "<dimension>" => !is_number && !kinds.contains("percentage"),
            // A percentage of a length can be added to a length, and what comes out is a length.
            "<percentage>" => kinds == Kinds::from(["percentage"]),
            // The only length that needs no unit.
            "<length>" if is_number => amount == Some(0.0),
            _ => kinds.contains(name.trim_matches(['<', '>'])),
        };
        (fits || kinds.is_empty()).then_some(end)
    }

    /// Reads a sum, and says what kind of value comes out and where it ends, or nothing when it
    /// does not work out.
    fn sum(&self, from: usize) -> Option<(Kinds, usize)> {
        let (mut kinds, mut at) = self.product(from)?;
        while self
            .words
            .get(at)
            .is_some_and(|word| ["+", "-"].contains(&word.text))
        {
            let (next, end) = self.product(at + 1)?;
            kinds = added(&kinds, &next)?;
            at = end;
        }
        Some((kinds, at))
    }

    fn product(&self, from: usize) -> Option<(Kinds, usize)> {
        let (mut kinds, mut at) = self.operand(from)?;
        while let Some(sign @ ("*" | "/")) = self.words.get(at).map(|word| word.text) {
            let (next, end) = self.operand(at + 1)?;
            let number = Kinds::from(["number"]);
            kinds = match (kinds == number, next == number) {
                (_, true) => kinds,
                (true, _) if sign == "*" => next,
                // A length by a length, say. Whether that comes out right is not decided here.
                _ => Kinds::new(),
            };
            at = end;
        }
        Some((kinds, at))
    }

    fn operand(&self, at: usize) -> Option<(Kinds, usize)> {
        let word = self.words.get(at)?;
        let kind = match word.kind {
            Kind::Number => "number",
            Kind::Percentage => "percentage",
            Kind::Measure => {
                let unit = word.unit.to_lowercase();
                let measure = MEASURES
                    .iter()
                    .find(|(_, units)| self.language.lists(units, &unit));
                measure?.0
            }
            Kind::Name if CONSTANTS.contains(&word.name().as_str()) => "number",
            Kind::Name => return Some((Kinds::new(), at + 1)),
            Kind::Function => return self.function(word, at),
            _ if word.text == "(" => {
                let (kinds, end) = self.sum(at + 1)?;
                return (end == closing(self.words, at)).then_some((kinds, end + 1));
            }
            _ => return None,
        };
        Some((Kinds::from([kind]), at + 1))
    }

    fn function(&self, word: &Word<'_>, at: usize) -> Option<(Kinds, usize)> {
        let end = closing(self.words, at);
        let name = word.name();
        let Some((_, result)) = SUMS.iter().find(|(sum, _)| *sum == name) else {
            return Some((Kinds::new(), end + 1));
        };
        let mut given = None;
        for words in between_commas(self.words.get(at + 1..end)?) {
            // How to round, or that there is no limit, is not a value.
            let is_option = |word: &Word<'_>| {
                word.kind == Kind::Name && !CONSTANTS.contains(&word.name().as_str())
            };
            if matches!(words, [only] if is_option(only)) {
                continue;
            }
            let reading = Reading { words, ..*self };
            let (kinds, _) = reading.sum(0).filter(|(_, end)| *end == words.len())?;
            given = Some(match given {
                Some(before) => added(&before, &kinds)?,
                None => kinds,
            });
        }
        let given = given.unwrap_or_default();
        Some((result.map_or(given, |kind| Kinds::from([kind])), end + 1))
    }
}

/// What adding the two gives, or nothing when they cannot be added. A percentage goes with any
/// measure, because it is a part of one, but not with a plain number.
fn added(one: &Kinds, other: &Kinds) -> Option<Kinds> {
    if one.is_empty() || other.is_empty() {
        return Some(Kinds::new());
    }
    let both: Kinds = one.union(other).copied().collect();
    let fits = match both.contains("percentage") {
        true => both.len() <= 2 && !both.contains("number"),
        false => both.len() == 1,
    };
    fits.then_some(both)
}

/// Whether what comes after `#` is a colour.
fn is_hex_colour(text: &str) -> bool {
    let digits = text.trim_start_matches('#');
    [3, 4, 6, 8].contains(&digits.len()) && digits.chars().all(|sign| sign.is_ascii_hexdigit())
}
