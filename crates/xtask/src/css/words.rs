//! A stylesheet as the words and signs it is made of.

use raffia::ParserBuilder;
use raffia::ast::{ComponentValue, Declaration};
use raffia::token::Token;

/// What sort of word it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Name,
    /// The name of a function, with the bracket after it.
    Function,
    Number,
    Percentage,
    /// A number with a unit.
    Measure,
    /// `#` with a colour or a name.
    Hash,
    /// Whatever is in quotes, with the quotes.
    Text,
    /// `url(...)` without quotes, which is one word up to the closing bracket.
    Address,
    /// `@` with a name.
    At,
    Sign,
}

/// A word, or a sign, and where it is.
#[derive(Clone, Copy, Debug)]
pub struct Word<'s> {
    pub kind: Kind,
    pub text: &'s str,
    /// What a number counts, when it is a measure or a percentage.
    pub unit: &'s str,
    pub start: usize,
    pub end: usize,
    /// Whether a space or a line break comes before it. A comment alone is not one to a browser.
    pub is_apart: bool,
}

impl Word<'_> {
    /// Whether it is this word. Capitals make no difference in CSS.
    pub fn is(&self, text: &str) -> bool {
        self.text.eq_ignore_ascii_case(text)
    }

    /// The word in small letters, and a function without its bracket.
    pub fn name(&self) -> String {
        self.text.trim_end_matches('(').to_lowercase()
    }

    pub fn amount(&self) -> Option<f64> {
        match self.kind {
            Kind::Number | Kind::Percentage | Kind::Measure => {
                self.text.strip_suffix(self.unit)?.parse().ok()
            }
            _ => None,
        }
    }

    fn opens(&self) -> bool {
        self.kind == Kind::Function || ["(", "[", "{"].contains(&self.text)
    }

    pub fn closes(&self) -> bool {
        [")", "]", "}"].contains(&self.text)
    }
}

/// Every word of a stylesheet, without the comments, or where it cannot be read, and why.
pub fn words(css: &str) -> Result<Vec<Word<'_>>, (usize, String)> {
    // The library hands out the words of a custom property as they are. With brackets around it, a
    // whole stylesheet can be the value of one.
    const BEFORE: &str = "--all:{";
    let all = format!("{BEFORE}{css}}}");
    let read: Result<Declaration, _> = ParserBuilder::new(&all).build().parse();
    let place = |at: usize| at.saturating_sub(BEFORE.len()).min(css.len());
    let read = read.map_err(|error| (place(error.span.start), error.kind.to_string()))?;
    if read.span.end < all.len() {
        return Err((
            place(read.span.end),
            "nothing opens the bracket that is closed here".to_owned(),
        ));
    }

    let mut words: Vec<Word> = Vec::new();
    for part in &read.value {
        let ComponentValue::TokenWithSpan(token) = part else {
            continue;
        };
        let done = words.last().map_or(0, |word| word.end);
        let start = token.span.start.checked_sub(BEFORE.len());
        // The bracket of a function, and what is in an address, came with the word before.
        let Some(start) = start.filter(|start| (done..css.len()).contains(start)) else {
            continue;
        };
        let end = token.span.end - BEFORE.len();
        let (kind, unit) = match &token.token {
            Token::Ident(_) => (Kind::Name, 0),
            Token::Number(_) => (Kind::Number, 0),
            Token::Percentage(_) => (Kind::Percentage, 1),
            Token::Dimension(measure) => (Kind::Measure, measure.unit.raw.len()),
            Token::Hash(_) => (Kind::Hash, 0),
            Token::Str(_) => (Kind::Text, 0),
            Token::AtKeyword(_) => (Kind::At, 0),
            Token::Cdo(_) | Token::Cdc(_) => {
                return Err((
                    start,
                    "this is a comment in HTML, and not in CSS".to_owned(),
                ));
            }
            _ => (Kind::Sign, 0),
        };
        if css
            .get(start..end - unit)
            .is_some_and(|text| text.ends_with('.'))
            && kind != Kind::Sign
        {
            return Err((start, "a number needs a digit after the point".to_owned()));
        }
        let after = css.get(end..).unwrap_or_default();
        let (kind, end) = match after.strip_prefix('(') {
            Some(inside) if kind == Kind::Name => {
                let is_quoted = inside.trim_start().starts_with(['"', '\'']);
                let is_url = css
                    .get(start..end)
                    .is_some_and(|it| it.eq_ignore_ascii_case("url"));
                match inside.find(')') {
                    Some(length) if is_url && !is_quoted => (Kind::Address, end + length + 2),
                    _ => (Kind::Function, end + 1),
                }
            }
            _ => (kind, end),
        };
        // The library reads some signs as one, `>=` for instance. Here each stands for itself.
        let mut ends = vec![end];
        if kind == Kind::Sign {
            let signs = css.get(start..end).unwrap_or_default().char_indices();
            ends = signs
                .map(|(at, sign)| start + at + sign.len_utf8())
                .collect();
        }
        // Between two words are spaces and comments, and nothing else.
        let gap = css.get(done..start).unwrap_or_default();
        let mut is_apart = gap
            .split("*/")
            .any(|part| !part.is_empty() && !part.starts_with("/*"));
        let mut start = start;
        for end in ends {
            words.push(Word {
                kind,
                text: css.get(start..end).unwrap_or_default(),
                unit: css.get(end - unit..end).unwrap_or_default(),
                start,
                end,
                is_apart,
            });
            start = end;
            is_apart = false;
        }
    }

    // The library only finds at the end of the file that a bracket is missing.
    let open = words
        .iter()
        .enumerate()
        .rfind(|(nth, word)| word.opens() && closing(&words, *nth) == words.len());
    match open {
        Some((_, word)) => Err((
            word.start,
            format!("nothing closes the bracket after `{}`", word.text),
        )),
        None => Ok(words),
    }
}

/// Which word closes the bracket that this one opens.
pub fn closing(words: &[Word<'_>], opener: usize) -> usize {
    let mut open = 0;
    for (nth, word) in words.iter().enumerate().skip(opener) {
        if word.opens() {
            open += 1;
        } else if word.closes() {
            open -= 1;
        }
        if open == 0 {
            return nth;
        }
    }
    words.len()
}

/// The word that opens the innermost bracket around this one.
pub fn around<'w, 's>(words: &'w [Word<'s>], nth: usize) -> Option<(usize, &'w Word<'s>)> {
    let mut closed = 0;
    for (nth, word) in words.iter().enumerate().take(nth).rev() {
        if word.closes() {
            closed += 1;
        } else if word.opens() && closed == 0 {
            return Some((nth, word));
        } else if word.opens() {
            closed -= 1;
        }
    }
    None
}

/// What is in the bracket that this word opens.
pub fn inside<'w, 's>(words: &'w [Word<'s>], opener: usize) -> &'w [Word<'s>] {
    words
        .get(opener + 1..closing(words, opener))
        .unwrap_or_default()
}

/// Each word for itself, but a function or a bracket together with what is in it.
pub fn items<'w, 's>(words: &'w [Word<'s>]) -> Vec<&'w [Word<'s>]> {
    let mut items = Vec::new();
    let mut at = 0;
    while let Some(word) = words.get(at) {
        let next = if word.opens() {
            closing(words, at) + 1
        } else {
            at + 1
        };
        items.extend(words.get(at..next.min(words.len())));
        at = next;
    }
    items
}

/// The parts of a list, without the commas.
pub fn between_commas<'w, 's>(words: &'w [Word<'s>]) -> Vec<&'w [Word<'s>]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut at = 0;
    for item in items(words) {
        if item.first().is_some_and(|word| word.text == ",") {
            parts.extend(words.get(start..at));
            start = at + 1;
        }
        at += item.len();
    }
    parts.extend(words.get(start..));
    parts
}

/// The words as they are written, with one space where there was a space, a line break or a
/// comment.
pub fn written(words: &[Word<'_>]) -> String {
    let mut text = String::new();
    let mut end = words.first().map_or(0, |word| word.start);
    for word in words {
        if word.start > end {
            text.push(' ');
        }
        text.push_str(word.text);
        end = word.end;
    }
    text
}
