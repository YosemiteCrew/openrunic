//! Just enough of SQL to say where each statement starts and ends, and which words in it are code.
//!
//! A check that splits on semicolons gets both wrong: it reports a `DROP COLUMN` written in a
//! comment, and misses the one after a semicolon that was inside a string.

/// One statement.
#[derive(Debug, Default)]
pub(super) struct Statement<'a> {
    /// The line its first word is on, counted from one. A comment in front of it does not count,
    /// because whoever reads the report would be sent to the wrong place.
    pub line: usize,
    /// How it was written, without the comments.
    pub text: String,
    /// Its keywords, numbers, names, values and symbols, each as it was written. A name or a value
    /// keeps its quotes, so neither can be mistaken for a keyword.
    pub words: Vec<&'a str>,
}

/// The statements of a file, in order.
pub(super) fn statements(source: &str) -> Vec<Statement<'_>> {
    let mut statements = Vec::new();
    let mut statement = Statement::default();
    let mut line = 1;
    let mut rest = source;
    while let Some((piece, length)) = first(rest) {
        let (text, after) = rest.split_at(length);
        match piece {
            Piece::Blank => statement.text.push(' '),
            Piece::Word => {
                if statement.words.is_empty() {
                    statement.line = line;
                }
                statement.words.push(text);
                statement.text.push_str(text);
            }
            Piece::End => statements.push(std::mem::take(&mut statement)),
        }
        line += text.matches('\n').count();
        rest = after;
    }
    statements.push(statement);
    statements.retain(|statement| !statement.words.is_empty());
    statements
}

enum Piece {
    /// A blank, or a comment, which separates words just as well.
    Blank,
    Word,
    /// The semicolon that ends a statement.
    End,
}

/// What the text starts with, and how many bytes of it that is. What is never closed runs to the
/// end of the text.
fn first(text: &str) -> Option<(Piece, usize)> {
    let first = text.chars().next()?;
    let (piece, end) = if text.starts_with("--") {
        (Piece::Blank, text.find('\n'))
    } else if text.starts_with("/*") {
        (Piece::Blank, comment_end(text))
    } else if first == ';' {
        (Piece::End, Some(1))
    } else if first == '"' {
        (Piece::Word, quote_end(text, '"'))
    } else if ["'", "e'", "E'"]
        .iter()
        .any(|quote| text.starts_with(quote))
    {
        (Piece::Word, quote_end(text, '\''))
    } else if let Some(tag) = dollar_tag(text) {
        let mut ends = text.match_indices(tag).skip(1);
        (Piece::Word, ends.next().map(|(at, _)| at + tag.len()))
    } else if is_blank(first) {
        (Piece::Blank, Some(first.len_utf8()))
    } else if is_letter(first) {
        (Piece::Word, text.find(|next| !is_letter(next)))
    } else {
        (Piece::Word, Some(first.len_utf8()))
    };
    Some((piece, end.unwrap_or(text.len())))
}

/// Where the comment at the start of the text ends. Postgres lets one contain another.
fn comment_end(text: &str) -> Option<usize> {
    let mut depth = 0_usize;
    let mut at = 0;
    loop {
        match text.as_bytes().get(at..at + 2)? {
            b"/*" => depth += 1,
            b"*/" if depth == 1 => return Some(at + 2),
            b"*/" => depth -= 1,
            _ => {
                at += 1;
                continue;
            }
        }
        at += 2;
    }
}

/// Where the quoted text at the start ends. A quote inside it is written twice, and in a value that
/// starts with an `E` it can also follow a backslash.
fn quote_end(text: &str, quote: char) -> Option<usize> {
    let has_escapes = !text.starts_with(quote);
    let mut characters = text.char_indices().peekable();
    characters.find(|(_, opening)| *opening == quote)?;
    while let Some((at, character)) = characters.next() {
        if character == '\\' && has_escapes {
            characters.next();
        } else if character == quote && characters.next_if(|(_, next)| *next == quote).is_none() {
            return Some(at + 1);
        }
    }
    None
}

/// The `$tag$` that opens a quoted value, when the text starts with one. In `$1` the sign opens
/// nothing.
fn dollar_tag(text: &str) -> Option<&str> {
    let (tag, _) = text.strip_prefix('$')?.split_once('$')?;
    let is_tag =
        tag.chars().all(is_letter) && !tag.starts_with(|first: char| first.is_ascii_digit());
    text.get(..tag.len() + 2).filter(|_| is_tag)
}

/// Whether the character can be part of a keyword, a number or a name without quotes.
fn is_letter(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(character, '_' | '$')
        || !character.is_ascii() && !is_blank(character)
}

/// A blank, or the byte-order mark some editors put in front of a file.
fn is_blank(character: char) -> bool {
    character.is_whitespace() || character == '\u{feff}'
}
