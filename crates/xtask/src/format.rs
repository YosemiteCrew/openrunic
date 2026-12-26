//! Every document is laid out the same way: Markdown, YAML, JSON and CSS.
//!
//! Nobody then has to discuss a line break in review, and a change shows what changed. Rust has
//! `rustfmt` for this.
//!
//! A library for each language does the laying out. What is decided here is their settings, which
//! say to a program what `.editorconfig` says to an editor, and how a list in a stylesheet is
//! written. And no document is ever changed in what it says: another reading of it, before and
//! after, has to be the same.

use crate::Failure;
use crate::chosen_files::chosen_files;
use dprint_plugin_json::configuration::TrailingCommaKind;
use raffia::ast::{ComponentValue, Declaration, DelimiterKind, Statement, Stylesheet};
use raffia::token::Comment;
use raffia::{ParserBuilder, ParserOptions, Spanned};
use regex::{Captures, Match, Regex};
use std::fs;
use std::ops::Range;
use std::panic::catch_unwind;
use std::path::Path;

/// The length at which a line is broken, where its language lets it be broken.
const LINE_WIDTH: u8 = 100;

/// How far in each step goes.
const INDENT: u8 = 2;

/// How often a document is laid out again when that still changes something.
const MOST_RUNS: usize = 10;

/// The package manager writes this file, and would undo the layout the next time it runs.
const LEFT_ALONE: &str = "pnpm-lock.yaml";

/// A language that documents are written in.
struct Language {
    /// How the names of its files end, and what a code block in Markdown calls it.
    names: &'static [&'static str],
    /// Lays a text out, or says why it cannot be read.
    layout: fn(&str) -> Result<String, String>,
    /// What a text says, piece by piece, however it is laid out.
    meaning: fn(&str) -> Result<Vec<String>, String>,
}

const LANGUAGES: &[Language] = &[
    Language {
        names: &["css"],
        layout: css,
        meaning: css_meaning,
    },
    Language {
        names: &["json"],
        layout: |text| json(text, TrailingCommaKind::Never),
        meaning: json_meaning,
    },
    Language {
        names: &["jsonc"],
        layout: |text| json(text, TrailingCommaKind::Always),
        meaning: json_meaning,
    },
    Language {
        names: &["md", "markdown"],
        layout: markdown,
        meaning: markdown_meaning,
    },
    Language {
        names: &["yaml", "yml"],
        layout: yaml,
        meaning: yaml_meaning,
    },
];

/// Lays out the files that are named, or every document there is. With `--check` it leaves them
/// alone and says which it would change.
///
/// A file in another language is passed over, so that a hook can name whatever is being committed.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let (options, named): (Vec<&str>, Vec<&str>) = arguments
        .iter()
        .map(String::as_str)
        .partition(|argument| argument.starts_with('-'));
    let check = match options.as_slice() {
        [] => false,
        ["--check"] => true,
        _ => {
            let why = "it takes --check and the names of files".to_owned();
            return Err(Failure::CouldNotRun(why));
        }
    };

    let mut looked_at = 0;
    let mut wrong = Vec::new();
    for path in chosen_files(root, &named)? {
        let file = root.join(&path);
        let refused = |error| Failure::CouldNotRun(format!("{path}: {error}"));
        let written = fs::read(&file).map_err(refused)?;
        let Some(laid_out) = laid_out(&path, &written) else {
            continue;
        };
        looked_at += 1;
        match laid_out {
            Ok(laid_out) if laid_out.as_bytes() == written => {}
            Ok(_) if check => wrong.push(format!("{path}: `cargo xtask format` would change it")),
            Ok(laid_out) => {
                fs::write(&file, laid_out).map_err(refused)?;
                println!("format: laid out {path}");
            }
            Err(why) => wrong.push(format!("{path}: {why}")),
        }
    }
    if looked_at == 0 && named.is_empty() {
        let why = "there is no document in this repository".to_owned();
        return Err(Failure::CouldNotRun(why));
    }
    if wrong.is_empty() {
        println!("format: {looked_at} files are laid out as they should be.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "format: these files are not laid out as they should be:\n  {}",
        wrong.join("\n  ")
    )))
}

/// What is in a file, laid out, or why it cannot be. Nothing when the file is left as it is.
pub fn laid_out(path: &str, written: &[u8]) -> Option<Result<String, String>> {
    let language = Language::of(path)?;
    let text = str::from_utf8(written).map_err(|error| error.to_string());
    Some(text.and_then(|text| {
        let text = text.trim_start_matches('\u{feff}');
        language.lay_out(&text.replace("\r\n", "\n").replace('\r', "\n"))
    }))
}

impl Language {
    fn of(path: &str) -> Option<&'static Self> {
        let name = path.rsplit('/').next()?;
        let (_, ending) = name.rsplit_once('.')?;
        Self::called(ending).filter(|_| name != LEFT_ALONE)
    }

    fn called(name: &str) -> Option<&'static Self> {
        LANGUAGES
            .iter()
            .find(|language| language.names.contains(&name))
    }

    /// Lays a text out, unless it would then say something else.
    ///
    /// It is laid out until that changes nothing any more, because a library sometimes leaves a
    /// mark to its next run. And one that breaks off does not take the program with it, or nobody
    /// would learn which file it was.
    fn lay_out(&self, text: &str) -> Result<String, String> {
        // Two of the libraries would write a line break into a file with nothing in it.
        if text.trim_ascii().is_empty() {
            return Ok(String::new());
        }
        let lay_out = || {
            let mut laid_out = text.to_owned();
            for _ in 0..MOST_RUNS {
                let next = (self.layout)(&laid_out)?;
                if next == laid_out {
                    return self.with_the_same_meaning(text, laid_out);
                }
                laid_out = next;
            }
            let why =
                "it has to be written another way, because it is laid out differently each time";
            Err(why.to_owned())
        };
        catch_unwind(lay_out)
            .unwrap_or_else(|_| Err("a library that reads it broke off".to_owned()))
    }

    fn with_the_same_meaning(&self, text: &str, laid_out: String) -> Result<String, String> {
        if text == laid_out {
            return Ok(laid_out);
        }
        let (before, after) = ((self.meaning)(text)?, (self.meaning)(&laid_out)?);
        let longest = before.len().max(after.len());
        let Some(changed) = (0..longest).find(|&nth| before.get(nth) != after.get(nth)) else {
            return Ok(laid_out);
        };
        let piece = |pieces: &[String]| pieces.get(changed).cloned().unwrap_or_default();
        Err(format!(
            "it has to be written another way, because laying it out would turn {:?} into {:?}",
            piece(&before),
            piece(&after)
        ))
    }
}

/// A paragraph keeps its line breaks, because where they are is the author's business. So does
/// HTML, and so does a code block in a language that is not one of these.
fn markdown(text: &str) -> Result<String, String> {
    use dprint_plugin_markdown::{ArenaPool, configuration::ConfigurationBuilder, format_text};
    let settings = ConfigurationBuilder::new()
        .line_width(LINE_WIDTH.into())
        .table_min_column_width(3)
        .html_skip_format(true)
        .code_block_preserve_indentation(true)
        .code_block_preserve_blank_lines(true)
        .build();
    // An example that is not a whole document, with three dots in it say, is left as it is.
    let example = |tag: &str, code: &str, _| {
        Ok(Language::called(tag).and_then(|language| language.lay_out(code).ok()))
    };
    match format_text(text, &settings, &ArenaPool::new(), example) {
        Ok(laid_out) => Ok(laid_out.unwrap_or_else(|| text.to_owned())),
        Err(error) => Err(error.to_string()),
    }
}

/// The page that a reader sees, line by line. In place of an example is what the example says.
fn markdown_meaning(text: &str) -> Result<Vec<String>, String> {
    use pulldown_cmark::{
        CodeBlockKind, Event, Options, Parser, Tag, TagEnd, TextMergeStream, html,
    };
    // Settings in YAML can stand above a page, and no page shows them. Anywhere else the lines around
    // them are a rule and a heading.
    let settings = Parser::new_ext(text, Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    let end = match settings.into_offset_iter().next() {
        Some((Event::Start(Tag::MetadataBlock(_)), place)) if place.start == 0 => place.end,
        _ => 0,
    };
    let (settings, text) = text.split_at_checked(end).unwrap_or(("", text));
    let mut lines = yaml_meaning(settings).unwrap_or_else(|_| vec![settings.to_owned()]);

    let extensions = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    let mut example = None;
    let parts = TextMergeStream::new(Parser::new_ext(text, extensions)).map(|part| {
        match (&part, example) {
            (Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(tag))), _) => {
                // The language comes first, and after it whatever else there is to say.
                let tag = tag.split([' ', ',']).next().unwrap_or_default();
                example = Some(Language::called(tag));
            }
            (Event::Start(Tag::CodeBlock(_)), _) => example = Some(None),
            (Event::End(TagEnd::CodeBlock), _) => example = None,
            // An example says nothing, with a blank line in it or without.
            (Event::Text(code), Some(_)) if code.trim_ascii().is_empty() => {
                return Event::Text("".into());
            }
            (Event::Text(code), Some(language)) => {
                let meaning = language.and_then(|language| (language.meaning)(code).ok());
                // The last line break is missing where the file ends without one.
                let code = code.strip_suffix('\n').unwrap_or(code);
                let says = meaning.map_or_else(|| code.to_owned(), |parts| parts.join("\n"));
                // Every space counts here. Anywhere else a browser shows several as one, and none
                // before a line break or at the end of a heading.
                return Event::Text(says.replace(' ', "\u{2423}").into());
            }
            _ => {}
        }
        part
    });
    let mut page = String::new();
    html::push_html(&mut page, parts);
    let words = |line: &str| {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        line.replace(" <br />", "<br />").replace(" </h", "</h")
    };
    lines.extend(page.lines().map(words));
    Ok(lines)
}

fn json(text: &str, commas: TrailingCommaKind) -> Result<String, String> {
    use dprint_plugin_json::{FormatMemory, configuration::ConfigurationBuilder, format_text};
    // The library that lays it out reads on where a comma is missing.
    let strictly = jsonc_parser::ParseOptions {
        allow_missing_commas: false,
        ..Default::default()
    };
    jsonc_parser::parse_to_ast(text, &Default::default(), &strictly)
        .map_err(|error| error.to_string())?;

    let settings = ConfigurationBuilder::new()
        .line_width(LINE_WIDTH.into())
        .trailing_commas(commas)
        .comment_line_force_space_after_slashes(false)
        .build();
    match format_text(Path::new("json"), text, &settings, &FormatMemory::new()) {
        Ok(laid_out) => Ok(laid_out.unwrap_or_else(|| text.to_owned())),
        Err(error) => Err(error.to_string()),
    }
}

/// Every word and sign but the commas. None can be missing, and one that nothing comes after says
/// nothing.
fn json_meaning(text: &str) -> Result<Vec<String>, String> {
    use jsonc_parser::tokens::Token;
    let mut words = Vec::new();
    let mut scanner = jsonc_parser::Scanner::new(text, &Default::default());
    while let Some(word) = scanner.scan().map_err(|error| error.to_string())? {
        if !matches!(word, Token::Comma) {
            words.push(format!("{word:?}"));
        }
    }
    Ok(words)
}

fn yaml(text: &str) -> Result<String, String> {
    use pretty_yaml::config::{FormatOptions, LanguageOptions, LayoutOptions, Quotes};
    let settings = FormatOptions {
        layout: LayoutOptions {
            print_width: LINE_WIDTH.into(),
            indent_width: INDENT.into(),
            ..LayoutOptions::default()
        },
        language: LanguageOptions {
            quotes: Quotes::PreferSingle,
            // At the end of a line in a block of text they are part of the text.
            trim_trailing_whitespaces: false,
            ..LanguageOptions::default()
        },
    };
    pretty_yaml::format_text(text, &settings).map_err(|error| error.to_string())
}

/// Every value, and where a list or a map begins and ends. The comments are not among them, but one
/// that was lost shows in how often there is the sign they begin with.
fn yaml_meaning(text: &str) -> Result<Vec<String>, String> {
    use saphyr_parser::{Event, Parser, ScalarStyle};
    let mut parts = vec![format!("{} times #", text.matches('#').count())];
    // The bracket that closes a list is often no further in than its key. This parser wants it further
    // in, and how far says nothing. But the first line of a block of text says it for all of them.
    let bracket = Regex::new(r"(?m)(^[^#\n]*[|>][-+0-9]* *(?:#.*)?\n[ \n]*)?^ *[\]}]")
        .map_err(|error| error.to_string())?;
    let text = bracket.replace_all(text, |found: &Captures<'_>| match found.get(1) {
        Some(_) => found[0].to_owned(),
        None => format!("{:1$}{2}", "", LINE_WIDTH.into(), &found[0]),
    });
    for part in Parser::new_from_str(&text) {
        parts.push(match part.map_err(|error| error.to_string())? {
            // With quotes around it `true` is a word and not an answer. Which quotes says nothing.
            (Event::Scalar(text, style, anchor, tag), _) if style != ScalarStyle::Plain => {
                format!("'{text}' {anchor} {tag:?}")
            }
            (part, _) => format!("{part:?}"),
        });
    }
    Ok(parts)
}

fn css(text: &str) -> Result<String, String> {
    use malva::config::{
        BlockSelectorLineBreak, FormatOptions, LanguageOptions, LayoutOptions, Quotes,
    };
    let settings = FormatOptions {
        layout: LayoutOptions {
            print_width: LINE_WIDTH.into(),
            indent_width: INDENT.into(),
            ..LayoutOptions::default()
        },
        language: LanguageOptions {
            quotes: Quotes::PreferSingle,
            block_selector_linebreak: BlockSelectorLineBreak::Always,
            nth_plus_spacing: true,
            align_comments: false,
            ..LanguageOptions::default()
        },
    };
    let library = malva::format_text(text, malva::Syntax::Css, &settings)
        .map_err(|error| error.to_string())?;
    let mut css = library.clone();
    // The library writes the names of all elements in small letters.
    for (name, small) in names(text)?.iter().zip(names(&library)?) {
        let name = name.as_str();
        if has_meant_capitals(name) && name.eq_ignore_ascii_case(small.as_str()) {
            css.replace_range(small.range(), name);
        }
    }
    let mut lists = Vec::new();
    find_lists(&css, &stylesheet(&css, None)?.statements, &mut lists);
    // From the last to the first, so that where the others are stays true.
    for (place, list) in lists.into_iter().rev() {
        css.replace_range(place, &list);
    }
    Ok(css)
}

/// The names in a stylesheet, and where each of them is.
///
/// Only letters in ASCII count, because the library changes no others, and the tables with those of
/// all alphabets would take longer to set up than everything else here.
fn names(css: &str) -> Result<Vec<Match<'_>>, String> {
    // A colour and a number with its unit are no names, and a capital in them says nothing.
    let word = Regex::new(r"(?-u)[#\d][\w-]*|[A-Za-z][\w-]*").map_err(|error| error.to_string())?;
    let is_name = |word: &Match<'_>| word.as_str().starts_with(char::is_alphabetic);
    Ok(word.find_iter(css).filter(is_name).collect())
}

/// Whether the capitals in a name say something. To HTML `A` is the same element as `a`. But SVG has
/// elements such as `linearGradient`, and they are not found under another name.
fn has_meant_capitals(name: &str) -> bool {
    name.starts_with(|sign: char| sign.is_ascii_lowercase())
        && name.contains(|sign: char| sign.is_ascii_uppercase())
}

/// A stylesheet as the library reads it.
fn stylesheet<'s>(
    css: &'s str,
    comments: Option<&mut Vec<Comment<'s>>>,
) -> Result<Stylesheet<'s>, String> {
    let options = ParserOptions {
        try_parsing_value_in_custom_property: true,
        ..ParserOptions::default()
    };
    let mut builder = ParserBuilder::new(css).options(options);
    if let Some(comments) = comments {
        builder = builder.comments(comments);
    }
    let sheet = builder.build().parse();
    sheet.map_err(|error| error.kind.to_string())
}

/// Finds the lists that the library wrote in another way than is wanted, and says where each is and
/// how it is to be written.
fn find_lists(css: &str, statements: &[Statement], lists: &mut Vec<(Range<usize>, String)>) {
    for statement in statements {
        let block = match statement {
            Statement::AtRule(rule) => rule.block.as_ref(),
            Statement::Declaration(declaration) => {
                lists.extend(list(css, declaration));
                None
            }
            Statement::KeyframeBlock(keyframe) => Some(&keyframe.block),
            Statement::QualifiedRule(rule) => Some(&rule.block),
            _ => None,
        };
        if let Some(block) = block {
            find_lists(css, &block.statements, lists);
        }
    }
}

/// The library puts a list on one line when it fits, and each item on a line of its own when it
/// does not. But a list such as `transition: color 1s, opacity 2s` is a table with a row for each
/// item, and reads as one however short it is. And a list of single names, such as the fonts to
/// try, is wrapped like a sentence.
fn list(css: &str, declaration: &Declaration) -> Option<(Range<usize>, String)> {
    let is_comma = |value: &&ComponentValue| match value {
        ComponentValue::Delimiter(sign) => sign.kind == DelimiterKind::Comma,
        _ => false,
    };
    // The semicolon has to fit on the line as well.
    let place = declaration.colon_span.end..declaration.span.end + 1;
    let mut start = place.start;
    let mut items = Vec::new();
    for comma in declaration.value.iter().filter(is_comma) {
        items.push(css.get(start..comma.span().end)?.trim());
        start = comma.span().end;
    }
    items.push(css.get(start..place.end)?.trim());

    let name = css.get(declaration.name.span().start..declaration.colon_span.start)?;
    let mut parts = declaration.value.split(|value| is_comma(&value));
    let is_table = !name.starts_with("--") && parts.any(|item| item.len() > 1);
    if items.len() == 1 || !is_table && items.iter().any(|item| item.contains('\n')) {
        return None;
    }

    let line = css
        .get(..declaration.span.start)?
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let indent = declaration.span.start - line + usize::from(INDENT);
    let length = |item: &str| 1 + item.chars().count();
    let mut column = place.start - line;
    if column + items.iter().map(|item| length(item)).sum::<usize>() > LINE_WIDTH.into() {
        // Then the first item begins a line as well.
        column = LINE_WIDTH.into();
    }
    let mut list = String::new();
    for item in items {
        column += length(item);
        if is_table || column > LINE_WIDTH.into() {
            list = format!("{list}\n{:indent$}", "");
            column = indent + item.chars().count();
        } else {
            list.push(' ');
        }
        // A row that goes on goes on further in, so that it does not look like the next one. The
        // lines of a comment stay where they are.
        let further = if item.contains("/*") { 0 } else { INDENT };
        list.push_str(&item.replace('\n', &format!("\n{:1$}", "", further.into())));
    }
    Some((place, list))
}

/// Every selector, declaration and comment, as the library understands it.
///
/// How something was spelt is left out, and where it stood: which quotes a text has, whether a
/// letter is a capital, and how many zeros a number has say nothing. Only the names in which the
/// capitals say something are there as they are written.
fn css_meaning(text: &str) -> Result<Vec<String>, String> {
    let mut comments = Vec::new();
    let sheet = stylesheet(text, Some(&mut comments))?;
    let spelling = Regex::new(r#"(?:raw: "(?:[^"\\]|\\.)*", span: )?Span \{[^}]*\}"#)
        .map_err(|error| error.to_string())?;
    let read = spelling
        .replace_all(&format!("{sheet:?}"), "")
        // The value of an attribute is a word or a text, and the library puts quotes around a word.
        .replace(
            "Some(Str(Literal(Str { value",
            "Some(Ident(Literal(Ident { name",
        )
        .to_lowercase();
    let mut parts: Vec<_> = read.split("declaration(").map(str::to_owned).collect();
    let comment = |comment: Comment| comment.content.split_whitespace().collect();
    parts.extend(comments.into_iter().map(comment));
    let names = names(text)?.into_iter().map(|name| name.as_str());
    let names = names.filter(|name| has_meant_capitals(name));
    parts.extend(names.map(str::to_owned));
    parts.extend(brackets_around_var(text)?);
    Ok(parts)
}

/// The brackets in sums that are right around a `var()`.
///
/// The library takes out the ones that a sum can do without. But what a custom property says is put
/// there word for word, and it can be a sum itself: `1px - (2 * var(--gap))` is then another length.
fn brackets_around_var(css: &str) -> Result<Vec<String>, String> {
    let bracket =
        Regex::new(r"(?i-u)var\(\s*(--[\w-]+)|[\w-]*\(|\)").map_err(|error| error.to_string())?;
    let mut around = Vec::new();
    // Whether each bracket that is open is one of a sum, and not one of a function.
    let mut open = Vec::new();
    for found in bracket.captures_iter(css) {
        if let (Some(name), Some(true)) = (found.get(1), open.last()) {
            around.push(format!("brackets around var({})", name.as_str()));
        }
        match &found[0] {
            ")" => {
                open.pop();
            }
            opening => open.push(opening == "("),
        }
    }
    Ok(around)
}
