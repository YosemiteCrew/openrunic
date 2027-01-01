//! What is wrong with a value, word by word.
//!
//! These rules also hold where a value cannot be compared with the definition of its property,
//! because a part of it is only known in the browser.

use super::language::{Language, is_sum};
use super::words::{Kind, Word, around, between_commas, inside, items, written};
use std::collections::BTreeSet;

/// What a property is set to, or what stands between the name of an at-rule and its block.
pub struct Value<'v> {
    pub language: &'v Language,
    /// The property in small letters, and nothing for an at-rule.
    pub property: &'v str,
    /// Whether it is no property, but a setting of the at-rule around it.
    pub is_setting: bool,
    pub words: &'v [Word<'v>],
    /// The custom properties that this stylesheet declares.
    pub declared: &'v BTreeSet<String>,
}

/// Where something is wrong, and what.
type Found = Vec<(usize, String)>;

/// A rule, and the name by which an exception calls it.
pub type Rule = (&'static str, fn(&Value<'_>) -> Found);

/// What holds for a property.
pub const FOR_PROPERTIES: &[Rule] = &[
    ("annotation-no-unknown", annotations),
    ("color-named", named_colours),
    ("container-name-pattern", container_names),
    ("custom-property-no-missing-var-function", names_without_var),
    ("custom-property-pattern", custom_properties),
    ("declaration-property-value-disallowed-list", raw_colours),
    (
        "declaration-property-value-keyword-no-deprecated",
        outdated_words,
    ),
    ("font-family-name-quotes", quotes_around_fonts),
    ("font-family-no-duplicate-names", repeated_fonts),
    ("font-family-no-missing-generic-family-keyword", last_font),
    ("function-calc-no-unspaced-operator", spaces_in_sums),
    ("function-name-case", capitals_in_functions),
    ("function-url-quotes", quotes_around_addresses),
    ("hue-degree-notation", hues),
    ("length-zero-no-unit", zeros),
    ("lightness-notation", lightness),
    ("named-grid-areas-no-invalid", grid_areas),
    ("number-max-precision", digits),
    ("shorthand-property-no-redundant-values", repeated_sides),
    ("value-no-vendor-prefix", outdated_prefixes),
];

/// What holds for an at-rule.
pub const FOR_AT_RULES: &[Rule] = &[
    ("function-url-quotes", quotes_around_addresses),
    ("length-zero-no-unit", zeros),
    ("number-max-precision", digits),
];

impl<'v> Value<'v> {
    /// The words of this kind, each with its place among the others.
    fn all(&self, kind: Kind) -> impl Iterator<Item = (usize, &'v Word<'v>)> {
        let words = self.words.iter().enumerate();
        words.filter(move |(_, word)| word.kind == kind)
    }

    fn lists(&self, list: &str, word: &Word<'_>) -> bool {
        self.language.lists(list, &word.name())
    }

    fn is_custom(&self) -> bool {
        self.property.starts_with("--")
    }

    /// Whether a word is part of a sum, however deep in it.
    fn is_in_a_sum(&self, nth: usize) -> bool {
        around(self.words, nth).is_some_and(|(at, word)| is_sum(word) || self.is_in_a_sum(at))
    }

    /// What a function is given, without the signs in between.
    fn arguments(&self, function: usize) -> Vec<&'v [Word<'v>]> {
        let mut arguments = items(inside(self.words, function));
        arguments.retain(|item| item.first().is_some_and(|word| word.kind != Kind::Sign));
        arguments
    }

    /// Where one of these functions is given a plain number for the argument of this place.
    fn plain_numbers(&self, functions: &[(&str, usize)], expected: &str) -> Found {
        let mut found = Vec::new();
        for (nth, word) in self.all(Kind::Function) {
            let Some((_, place)) = functions.iter().find(|(name, _)| *name == word.name()) else {
                continue;
            };
            let arguments = self.arguments(nth);
            // A colour that is made out of another begins with `from` and that colour.
            let first = arguments.first().and_then(|argument| argument.first());
            let place = place
                + if first.is_some_and(|word| word.is("from")) {
                    2
                } else {
                    0
                };
            if let Some([number]) = arguments.get(place)
                && number.kind == Kind::Number
            {
                found.push((number.start, format!("`{}` is not {expected}", number.text)));
            }
        }
        found
    }
}

/// A name that every custom property, container and animation has to have: words in small letters
/// with one hyphen between them.
pub fn is_kebab(name: &str) -> bool {
    name.starts_with(|sign: char| sign.is_ascii_lowercase()) && name.split('-').all(is_plain_word)
}

fn is_plain_word(word: &str) -> bool {
    let is_plain = |sign: u8| sign.is_ascii_lowercase() || sign.is_ascii_digit();
    !word.is_empty() && word.bytes().all(is_plain)
}

/// `block__element--modifier`, each of them in kebab case.
pub fn is_block_element_modifier(class: &str) -> bool {
    let (rest, modifier) = class.split_once("--").unwrap_or((class, "none"));
    let (block, element) = rest.split_once("__").unwrap_or((rest, "none"));
    let is_part = |part: &str| part.split('-').all(is_plain_word);
    is_kebab(block) && is_part(element) && is_part(modifier)
}

/// Wherever such a space comes from, it is not one to CSS, but part of the word next to it.
pub fn is_irregular_space(sign: char) -> bool {
    matches!(
        sign,
        '\u{b}' | '\u{c}' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{180e}' | '\u{2000}'
            ..='\u{200b}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

fn annotations(value: &Value<'_>) -> Found {
    let signs = value.all(Kind::Sign).filter(|(_, sign)| sign.text == "!");
    let why = "only `!important` can stand after a value";
    signs
        .map(|(_, sign)| (sign.start, why.to_owned()))
        .collect()
}

/// Colour reaches a component through a design token, never as a literal, whether that is in hex
/// digits or in the numbers of a function. A custom property is where a token gets its colour, so
/// the line is drawn there, and not by the names of files: it then holds for every property and
/// for every stylesheet that is still to come.
///
/// Whether a custom property of a single component invents a colour of its own is a question for
/// the review, because no program can answer it.
fn raw_colours(value: &Value<'_>) -> Found {
    // `color-mix()` and its like take whole colours, and each of those is looked at by itself.
    const TAKE_NUMBERS: &[&str] = &[
        "color",
        "device-cmyk",
        "hsl",
        "hsla",
        "hwb",
        "ictcp",
        "jzazbz",
        "jzczhz",
        "lab",
        "lch",
        "oklab",
        "oklch",
        "rgb",
        "rgba",
    ];
    if value.is_custom() {
        return Vec::new();
    }
    let raw = value.words.iter().enumerate().find_map(|(nth, word)| {
        if has_hex_colour(word.text) {
            return Some((word, "hex".to_owned()));
        }
        let name = word.name();
        let is_raw = word.kind == Kind::Function
            && TAKE_NUMBERS.contains(&name.as_str())
            && !begins_with_a_token(inside(value.words, nth));
        is_raw.then(|| (word, format!("`{name}()`")))
    });
    let why = |what| {
        format!(
            "use a design token, not a raw {what} colour. The token files are in \
             crates/ui/styles/tokens"
        )
    };
    raw.map(|(word, what)| (word.start, why(what)))
        .into_iter()
        .collect()
}

/// Whether a function takes its colour from a token. That is so when there is a `var()` in the first
/// argument that is more than a name, which `from` and a colour space are. One in a later argument
/// may only say how much is seen through the colour.
fn begins_with_a_token(arguments: &[Word<'_>]) -> bool {
    let is_name = |item: &&[Word<'_>]| item.iter().all(|word| word.kind == Kind::Name);
    let first = items(arguments).into_iter().find(|item| !is_name(item));
    first.is_some_and(|item| item.iter().any(|word| word.is("var(")))
}

/// Whether there is a colour in this. An address may have one in the picture that is written out in
/// it, but `url(#clip)` names a shape that happens to be spelt in hex digits.
fn has_hex_colour(text: &str) -> bool {
    let is_letter = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    text.match_indices('#').any(|(at, _)| {
        let (before, after) = text.split_at_checked(at).unwrap_or_default();
        let after = after.trim_start_matches('#');
        let rest = after.trim_start_matches(|sign: char| sign.is_ascii_hexdigit());
        [3, 4, 6, 8].contains(&(after.len() - rest.len()))
            && !rest.starts_with(|sign| is_letter(sign) || sign == '-')
            && !before.ends_with(|sign| is_letter(sign) || ['"', '\''].contains(&sign))
            && !before.to_lowercase().ends_with("url(")
    })
}

/// A named colour is a literal as much as one in hex digits, and here even a token is not given
/// one.
fn named_colours(value: &Value<'_>) -> Found {
    // In these, `tan` can be the name that somebody gave to something.
    const TAKE_ANY_NAME: &[&str] = &[
        "animation",
        "animation-name",
        "counter-increment",
        "font",
        "font-family",
        "grid-area",
        "grid-column",
        "grid-row",
        "list-style",
        "list-style-type",
    ];
    if TAKE_ANY_NAME.contains(&value.property) {
        return Vec::new();
    }
    let names = value.all(Kind::Name).filter(|(nth, name)| {
        // In square brackets are the names of the lines of a grid.
        value.lists("<named-color>", name)
            && around(value.words, *nth).is_none_or(|(_, bracket)| bracket.text != "[")
    });
    let why = |name: &str| format!("use a design token, not the named colour `{name}`");
    names
        .map(|(_, name)| (name.start, why(name.text)))
        .collect()
}

/// The browsers have had these under their own names for years.
fn outdated_prefixes(value: &Value<'_>) -> Found {
    let is_word = |word: &&Word<'_>| [Kind::Name, Kind::Function].contains(&word.kind);
    let words = value.words.iter().filter(is_word);
    let words = words.filter(|word| value.lists("<outdated-value>", word));
    let why = |name| format!("`{name}` no longer needs its prefix");
    words.map(|word| (word.start, why(word.name()))).collect()
}

fn outdated_words(value: &Value<'_>) -> Found {
    let list = format!("outdated '{}'", value.property);
    let names = value.all(Kind::Name).filter(|(nth, name)| {
        // Another function than one for colours may have a name of its own there.
        let function = around(value.words, *nth);
        function.is_none_or(|(_, function)| value.lists("<color-function-name>", function))
            && value.lists(&list, name)
    });
    let why = |name| format!("`{name}` is out of date for `{}`", value.property);
    names
        .map(|(_, name)| (name.start, why(name.text)))
        .collect()
}

/// An address without quotes cannot have every sign in it, and breaks when somebody adds one.
fn quotes_around_addresses(value: &Value<'_>) -> Found {
    let addresses = value.all(Kind::Address);
    let why = |text| format!("put quotes around the address in `{text}`");
    addresses
        .map(|(_, address)| (address.start, why(address.text)))
        .collect()
}

/// Zero is the same length in every unit. In a sum it needs one all the same, and so do the parts
/// of a token, which may end up in a sum.
fn zeros(value: &Value<'_>) -> Found {
    if value.is_custom() || ["flex", "line-height"].contains(&value.property) {
        return Vec::new();
    }
    let zeros = value.all(Kind::Measure).filter(|(nth, measure)| {
        // The height of a line is a number, and in `font` it comes after the stroke.
        let before = nth
            .checked_sub(1)
            .and_then(|before| value.words.get(before));
        let is_line_height = value.property == "font" && before.is_some_and(|it| it.text == "/");
        measure.amount() == Some(0.0)
            && value
                .language
                .lists("<length-unit>", &measure.unit.to_lowercase())
            && !is_line_height
            && !value.is_in_a_sum(*nth)
    });
    let why = |text| format!("`{text}` needs no unit");
    zeros
        .map(|(_, zero)| (zero.start, why(zero.text)))
        .collect()
}

fn digits(value: &Value<'_>) -> Found {
    let numbers = value.words.iter().filter(|word| {
        let after = word.text.split_once('.').map_or("", |(_, after)| after);
        let digits = after.len()
            - after
                .trim_start_matches(|sign: char| sign.is_ascii_digit())
                .len();
        word.amount().is_some() && digits > 4
    });
    let why = |text| format!("`{text}` has more than four digits after the point");
    numbers.map(|word| (word.start, why(word.text))).collect()
}

fn hues(value: &Value<'_>) -> Found {
    let functions = [
        ("hsl", 0),
        ("hsla", 0),
        ("hwb", 0),
        ("lch", 2),
        ("oklch", 2),
    ];
    value.plain_numbers(&functions, "an angle, such as `120deg`")
}

fn lightness(value: &Value<'_>) -> Found {
    let functions = [("lab", 0), ("lch", 0), ("oklab", 0), ("oklch", 0)];
    value.plain_numbers(&functions, "a percentage")
}

fn capitals_in_functions(value: &Value<'_>) -> Found {
    let is_function = |word: &&Word<'_>| [Kind::Address, Kind::Function].contains(&word.kind);
    let functions = value.words.iter().filter(is_function);
    let mut found = Vec::new();
    for function in functions {
        let name = function.text.split('(').next().unwrap_or_default();
        let small = name.to_lowercase();
        // The functions that move something along an axis name it with a capital.
        let turned = ["translate", "scale", "rotate", "skew"]
            .iter()
            .find_map(|kind| {
                let axis = small.strip_prefix(kind)?;
                let is_axis = ["x", "y"].contains(&axis) || axis == "z" && *kind != "skew";
                is_axis.then(|| format!("{kind}{}", axis.to_uppercase()))
            });
        let expected = turned.unwrap_or(small);
        if name != expected {
            found.push((function.start, format!("write `{expected}` for `{name}`")));
        }
    }
    found
}

/// Without a space `calc(1px -2px)` is not a sum but two lengths, and the browser drops the
/// declaration.
fn spaces_in_sums(value: &Value<'_>) -> Found {
    let mut found = Vec::new();
    for (nth, word) in value.words.iter().enumerate() {
        let is_bracket = word.text == "(" && {
            let mut outer = around(value.words, nth);
            while let Some((at, _)) = outer.filter(|(_, word)| word.text == "(") {
                outer = around(value.words, at);
            }
            outer.is_some_and(|(_, word)| is_sum(word))
        };
        if !is_bracket && !is_sum(word) {
            continue;
        }
        let mut follows_a_value = false;
        let mut parts = items(inside(value.words, nth)).into_iter().peekable();
        while let Some(part) = parts.next() {
            let Some(first) = part.first() else { continue };
            if ["+", "-"].contains(&first.text) {
                let after = parts.peek().and_then(|part| part.first());
                if !first.is_apart || after.is_some_and(|after| !after.is_apart) {
                    let why = format!("`{}` needs a space on both sides", first.text);
                    found.push((first.start, why));
                }
                follows_a_value = false;
            } else if first.kind == Kind::Sign && first.text != "(" {
                follows_a_value = false;
            } else if follows_a_value {
                let why = "a sign with a space on both sides has to come before";
                found.push((first.start, format!("{why} `{}`", written(part))));
            } else {
                follows_a_value = true;
            }
        }
    }
    found
}

/// A font to try, and whether its name is in quotes.
struct Font<'v> {
    name: String,
    is_quoted: bool,
    word: &'v Word<'v>,
}

/// The fonts that a declaration names.
fn fonts<'v>(value: &Value<'v>) -> Vec<Font<'v>> {
    let mut lists = match value.property {
        "font" | "font-family" => between_commas(value.words),
        _ => Vec::new(),
    };
    if let Some(first) = lists.first_mut().filter(|_| value.property == "font") {
        // The first one comes after the size, the weight and the rest.
        let is_other = |word: &Word<'_>| match word.kind {
            Kind::Name => value.lists("<font-word>", word),
            kind => kind != Kind::Text,
        };
        let begins = first.iter().rposition(is_other).map_or(0, |last| last + 1);
        *first = first.get(begins..).unwrap_or_default();
    }
    let font = |words: &'v [Word<'v>]| {
        let word = words.first()?;
        let is_quoted = word.kind == Kind::Text;
        let name = if is_quoted {
            word.text.trim_matches(['"', '\'']).to_owned()
        } else {
            written(words)
        };
        // A token stands for whole names. With something beside it, it is no name at all.
        if word.kind == Kind::Function && items(words).len() == 1 {
            return None;
        }
        Some(Font {
            name,
            is_quoted,
            word,
        })
    };
    lists.into_iter().filter_map(font).collect()
}

/// `serif` in quotes is a font of that name, and not the kind of font. And a name with a space or a
/// digit in it is easily written in a way that is no name any more.
fn quotes_around_fonts(value: &Value<'_>) -> Found {
    let mut found = Vec::new();
    for font in fonts(value) {
        let name = &font.name;
        let is_word = !name.is_empty()
            && name
                .chars()
                .all(|sign| sign == '-' || sign.is_ascii_alphabetic());
        let is_known = value
            .language
            .lists("<font-family-keyword>", &name.to_lowercase())
            || value.language.lists("<system-font>", name);
        let needs_quotes = !is_word && !is_known;
        if needs_quotes != font.is_quoted {
            let what = if needs_quotes {
                "needs quotes"
            } else {
                "needs no quotes"
            };
            found.push((font.word.start, format!("the font `{name}` {what}")));
        }
    }
    found
}

fn repeated_fonts(value: &Value<'_>) -> Found {
    let mut before = BTreeSet::new();
    let mut found = Vec::new();
    for font in fonts(value) {
        let is_kind = !font.is_quoted
            && value
                .language
                .lists("<font-family-keyword>", &font.name.to_lowercase());
        let name = if is_kind {
            font.name.to_lowercase()
        } else {
            font.name
        };
        let why = format!("the font `{name}` is there twice");
        if !before.insert((is_kind, name)) {
            found.push((font.word.start, why));
        }
    }
    found
}

/// Where none of the fonts is installed, the browser would take one that has nothing to do with
/// them.
fn last_font(value: &Value<'_>) -> Found {
    // The font that `@font-face` gives a name to is a single one.
    let fonts = if value.is_setting {
        Vec::new()
    } else {
        fonts(value)
    };
    let is_kind = |font: &Font<'_>| {
        let name = font.name.to_lowercase();
        !font.is_quoted && value.language.lists("<font-family-keyword>", &name)
    };
    // A token may end in the kind, and `font: caption` is what the system uses for its captions.
    let last = between_commas(value.words)
        .last()
        .and_then(|words| words.last())
        .copied();
    let is_token = last.is_some_and(|word| word.closes());
    let is_system = matches!(value.words, [only] if value.lists("<system-font-family-name>", only));
    match fonts.last() {
        Some(font) if !is_token && !is_system && !fonts.iter().any(is_kind) => {
            let why = "name the kind of font last, such as `sans-serif`";
            vec![(font.word.start, why.to_owned())]
        }
        _ => Vec::new(),
    }
}

/// `margin: 1px 1px` says one thing twice, and the next change is made to only one of them.
fn repeated_sides(value: &Value<'_>) -> Found {
    const FOR_SIDES: &[&str] = &[
        "border-block-color",
        "border-block-style",
        "border-block-width",
        "border-color",
        "border-inline-color",
        "border-inline-style",
        "border-inline-width",
        "border-radius",
        "border-style",
        "border-width",
        "gap",
        "inset",
        "inset-block",
        "inset-inline",
        "margin",
        "margin-block",
        "margin-inline",
        "overflow",
        "overscroll-behavior",
        "padding",
        "padding-block",
        "padding-inline",
        "scroll-margin",
        "scroll-margin-block",
        "scroll-margin-inline",
        "scroll-padding",
        "scroll-padding-block",
        "scroll-padding-inline",
    ];
    if !FOR_SIDES.contains(&value.property) {
        return Vec::new();
    }
    // The corners can have a second radius after a stroke.
    let sides = value
        .words
        .split(|word| word.text == "/" && value.property == "border-radius");
    let is_repeated = |sides: &&[Word<'_>]| {
        let sides: Vec<_> = items(sides)
            .into_iter()
            .map(|side| written(side).to_lowercase())
            .collect();
        // A token can stand for several sides at once.
        let is_known = !sides
            .iter()
            .any(|side| side.starts_with("var(") || side == ",");
        is_known
            && match sides.as_slice() {
                [first, last] => first == last,
                [top, _, bottom] => top == bottom,
                [_, right, _, left] => right == left,
                _ => false,
            }
    };
    let why = |sides| format!("`{}` says something twice", written(sides));
    let mut found = sides
        .filter(is_repeated)
        .filter_map(|it| Some((it.first()?.start, why(it))));
    found.next().into_iter().collect()
}

/// `color: --ink` is not a colour. The browser drops it without a word.
fn names_without_var(value: &Value<'_>) -> Found {
    // These take a name that somebody made up, and it may look like that of a custom property.
    const TAKE_ANY_NAME: &[&str] = &[
        "anchor-name",
        "anchor-scope",
        "animation",
        "animation-name",
        "animation-timeline",
        "container-name",
        "counter-increment",
        "counter-reset",
        "counter-set",
        "grid-column",
        "grid-column-end",
        "grid-column-start",
        "grid-row",
        "grid-row-end",
        "grid-row-start",
        "list-style",
        "list-style-type",
        "position-anchor",
        "position-try",
        "position-try-fallbacks",
        "timeline-scope",
        "transition",
        "transition-property",
        "view-transition-name",
        "will-change",
    ];
    if TAKE_ANY_NAME.contains(&value.property) {
        return Vec::new();
    }
    let names = value.all(Kind::Name).filter(|(nth, name)| {
        let is_expected = around(value.words, *nth).is_some_and(|(at, function)| {
            let mut before = value.words.get(at + 1..*nth).unwrap_or_default().iter();
            match function.name().as_str() {
                "var" => at + 1 == *nth,
                "anchor" | "anchor-size" => !before.any(|word| word.text == ","),
                "running" => true,
                "style" => !before.any(|word| word.text == ":"),
                _ => false,
            }
        });
        value.declared.contains(name.text) && !is_expected
    });
    let why = |name| format!("write `var({name})` for `{name}`");
    names
        .map(|(_, name)| (name.start, why(name.text)))
        .collect()
}

fn custom_properties(value: &Value<'_>) -> Found {
    let mut found = Vec::new();
    for (nth, function) in value
        .all(Kind::Function)
        .filter(|(_, word)| word.is("var("))
    {
        let words = inside(value.words, nth);
        let name = words.first().map_or("", |word| word.text);
        if !name.starts_with("--") || words.get(1).is_some_and(|after| after.text != ",") {
            let why = "`var()` takes the name of a custom property, and what to use without it after a comma";
            found.push((function.start, why.to_owned()));
        } else if !name.strip_prefix("--").is_some_and(is_kebab) {
            found.push((function.start, not_kebab("custom property", name)));
        }
    }
    found
}

fn container_names(value: &Value<'_>) -> Found {
    if !["container", "container-name"].contains(&value.property) {
        return Vec::new();
    }
    // What comes after the stroke is what kind of container it is.
    let names = value.words.iter().take_while(|word| word.text != "/");
    let names = names.filter(|name| name.kind == Kind::Name);
    wrong_container_names(names.filter(|name| !value.lists("<css-wide-keyword>", name)))
}

/// The names of containers that are not in kebab case. They may begin with two hyphens.
pub fn wrong_container_names<'w>(names: impl Iterator<Item = &'w Word<'w>>) -> Found {
    let wrong = names.filter(|name| !is_kebab(name.text.strip_prefix("--").unwrap_or(name.text)));
    wrong
        .map(|name| (name.start, not_kebab("container", name.text)))
        .collect()
}

/// What to say about a name that is not in kebab case.
pub fn not_kebab(what: &str, name: &str) -> String {
    format!("the {what} `{name}` needs a name in small letters, with hyphens between the words")
}

/// The areas of a grid are drawn as a picture. A row that is too short, or an area that is not a
/// rectangle, makes the browser drop the whole of it.
fn grid_areas(value: &Value<'_>) -> Found {
    if !["grid", "grid-template", "grid-template-areas"].contains(&value.property) {
        return Vec::new();
    }
    let rows: Vec<_> = value.all(Kind::Text).map(|(_, row)| row).collect();
    let cells = |row: &Word<'_>| -> Vec<String> {
        row.text
            .trim_matches(['"', '\''])
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    };
    let picture: Vec<_> = rows.iter().map(|row| cells(row)).collect();
    let mut found = Vec::new();
    for (row, cells) in rows.iter().zip(&picture) {
        if cells.is_empty() {
            found.push((row.start, "a row of the grid has no area in it".to_owned()));
        } else if picture
            .first()
            .is_some_and(|first| first.len() != cells.len())
        {
            found.push((
                row.start,
                "every row of the grid has to have as many areas".to_owned(),
            ));
        }
        if row.text.contains(is_irregular_space) {
            found.push((row.start, "a space that is not one to CSS".to_owned()));
        }
    }
    if !found.is_empty() {
        return found;
    }
    let names: BTreeSet<_> = picture
        .iter()
        .flatten()
        .filter(|name| name.contains(|sign| sign != '.'))
        .collect();
    for name in names {
        let is_name = |cell: &String| cell == name;
        let in_rows = picture
            .iter()
            .enumerate()
            .filter(|(_, row)| row.iter().any(is_name));
        let in_rows: Vec<_> = in_rows
            .map(|(nth, row)| {
                (
                    nth,
                    row.iter().position(is_name),
                    row.iter().rposition(is_name),
                )
            })
            .collect();
        let (Some(first), Some(last)) = (in_rows.first(), in_rows.last()) else {
            continue;
        };
        let is_filled = in_rows.len() == last.0 - first.0 + 1
            && in_rows.iter().all(|(nth, left, right)| {
                let row = picture.get(*nth).map(Vec::as_slice).unwrap_or_default();
                let (left, right) = (left.unwrap_or_default(), right.unwrap_or_default());
                (left, right) == (first.1.unwrap_or_default(), first.2.unwrap_or_default())
                    && row
                        .get(left..=right)
                        .is_some_and(|area| area.iter().all(is_name))
            });
        if !is_filled {
            let at = rows.get(first.0).map_or(0, |row| row.start);
            found.push((at, format!("the area `{name}` is not one rectangle")));
        }
    }
    found
}

/// Whether a value has a part in it that only the browser knows.
pub fn is_decided_in_the_browser(words: &[Word<'_>]) -> bool {
    let has = |function: &str| words.iter().any(|word| word.is(function));
    // An attribute gives a text, unless `type()` says what else.
    has("env(") || has("if(") || has("var(") || has("attr(") && has("type(")
}
