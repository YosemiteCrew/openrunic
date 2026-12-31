//! Every stylesheet is checked for what a browser would drop without a word, for what somebody
//! would misread, and for the rules of the house, above all that colour comes from a design token.
//!
//! A rule is here because it catches something that is drawn wrong or read wrong. One that only
//! prefers one way to write a thing over another is noise, and noise teaches people to make
//! exceptions. So nothing is said about
//!
//! - blank lines, indents and line breaks. `format` places them, and keeps a blank line where it
//!   is;
//! - the way a colour is written. `rgba(46, 33, 26, 0.05)` is `rgb(46 33 26 / 5%)`, and the token
//!   files write it as the design does that they come from, so that the two can be compared;
//! - capitals in a value. `Georgia` is a font, and no program can tell such a name from a word of
//!   CSS;
//! - `:not(.a):not(.b)`. `:not(.a, .b)` asks for the same but weighs less, and can lose to another
//!   rule;
//! - longhands that could be one shorthand. Each of them can have its own reason in a comment
//!   beside it.
//!
//! A colour in a picture that is written out in an address can be missed.
//!
//! The rules keep the names they have elsewhere, so that a finding can be looked up.

mod language;
mod selectors;
mod values;
mod words;

pub use language::Language;

use crate::Failure;
use crate::chosen_files::chosen_files;
use language::Syntax;
use raffia::ast::{
    AtRule, Declaration, InterpolableIdent, KeyframeBlock, KeyframeSelector, QualifiedRule,
    SimpleBlock, Statement, Stylesheet,
};
use raffia::token::Comment;
use raffia::{ParserBuilder, Spanned};
use selectors::{Reader, Selector, Weight, sorted};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::panic::catch_unwind;
use std::path::Path;
use values::{
    FOR_AT_RULES, FOR_PROPERTIES, Rule, Value, is_irregular_space, is_kebab, not_kebab,
    wrong_container_names,
};
use words::{Kind, Word, between_commas, inside, items, written};

/// Something in a stylesheet that has to be corrected.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// The line it is on.
    pub line: usize,
    /// The rule it goes against.
    pub rule: &'static str,
    /// What is wrong, and what to do about it where that is not the same.
    pub message: String,
}

/// Checks the stylesheets that are named, or every one there is.
///
/// A file in another language is passed over, so that a hook can name whatever is being committed.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let named: Vec<_> = arguments.iter().map(String::as_str).collect();
    let language = Language::read().map_err(Failure::CouldNotRun)?;
    let mut looked_at = 0;
    let mut found = Vec::new();
    for path in chosen_files(root, &named)? {
        if !path.ends_with(".css") {
            continue;
        }
        let css = fs::read_to_string(root.join(&path))
            .map_err(|error| Failure::CouldNotRun(format!("{path}: {error}")))?;
        looked_at += 1;
        // The library that reads it sometimes breaks off, and that is a finding about this file.
        let here = catch_unwind(|| findings(&language, &css))
            .unwrap_or_else(|_| vec![unreadable(&css, 0, "the library that reads it broke off")]);
        found.extend(here.iter().map(|finding| {
            format!(
                "{path}:{}: {} [{}]",
                finding.line, finding.message, finding.rule
            )
        }));
    }
    if looked_at == 0 && named.is_empty() {
        let why = "there is no stylesheet in this repository".to_owned();
        return Err(Failure::CouldNotRun(why));
    }
    if found.is_empty() {
        println!("css: {looked_at} stylesheets are in order.");
        return Ok(());
    }
    let found = found.join("\n  ");
    Err(Failure::Found(format!(
        "css: these stylesheets need a correction:\n  {found}"
    )))
}

/// What is wrong with a stylesheet, from the first line to the last.
pub fn findings(language: &Language, css: &str) -> Vec<Finding> {
    // The library passes over this mark and counts from what comes after it. `format` takes it out.
    let css = css.trim_start_matches('\u{feff}');
    let mut comments = Vec::new();
    let mut parser = ParserBuilder::new(css).comments(&mut comments).build();
    let sheet = parser.parse::<Stylesheet>();
    let mut errors = parser.recoverable_errors().to_vec();
    let (sheet, words) = match (sheet, words::words(css)) {
        (Ok(sheet), Ok(words)) => (sheet, words),
        (sheet, words) => {
            errors.extend(sheet.err());
            // Where it cannot be read, everything else would be guesswork.
            let errors = errors
                .into_iter()
                .map(|error| (error.span.start, error.kind.to_string()));
            let errors = errors
                .chain(words.err())
                .map(|(at, why)| unreadable(css, at, &why));
            return errors.collect::<BTreeSet<_>>().into_iter().collect();
        }
    };
    let mut check = Check {
        language,
        css,
        words: &words,
        comments: &comments,
        declared: BTreeSet::new(),
        typed: HashMap::new(),
        rules: HashMap::new(),
        weights: HashMap::new(),
        imports: BTreeMap::new(),
        is_after_the_imports: false,
        found: Vec::new(),
    };
    check.declarations_of_custom_properties(&sheet.statements);
    check.statements(&sheet.statements, Place::default());
    check.text();

    let exceptions = check.exceptions();
    let found = std::mem::take(&mut check.found).into_iter();
    let found: Vec<_> = found
        .map(|(at, rule, message)| Finding {
            line: line(css, at),
            rule,
            message,
        })
        .collect();
    // No exception lifts what is wrong with another one.
    let lifts = |exception: &Exception<'_>, finding: &Finding| {
        (exception.line, exception.rule) == (finding.line, finding.rule)
            && finding.rule != "exception"
    };
    // One that lifts nothing would do so for whatever is written there later, and nobody would hear of it.
    let is_needed = |exception: &&Exception<'_>| found.iter().any(|it| lifts(exception, it));
    let idle = exceptions.iter().filter(|exception| !is_needed(exception));
    let idle = idle.map(|exception| Finding {
        line: line(css, exception.at),
        rule: "exception",
        message: format!(
            "nothing on the next line goes against `{}`: correct the name, or take this out",
            exception.rule
        ),
    });
    let is_lifted = |finding: &&Finding| exceptions.iter().any(|it| lifts(it, finding));
    let errors = errors
        .iter()
        .map(|error| unreadable(css, error.span.start, &error.kind.to_string()));
    let found: BTreeSet<_> = found
        .iter()
        .filter(|finding| !is_lifted(finding))
        .cloned()
        .chain(idle)
        .chain(errors)
        .collect();
    found.into_iter().collect()
}

fn unreadable(css: &str, at: usize, why: &str) -> Finding {
    Finding {
        line: line(css, at),
        rule: "syntax",
        message: format!("this cannot be read: {why}"),
    }
}

fn line(css: &str, at: usize) -> usize {
    1 + css.bytes().take(at).filter(|byte| *byte == b'\n').count()
}

/// A stylesheet, and what was seen of it so far.
struct Check<'c> {
    language: &'c Language,
    css: &'c str,
    words: &'c [Word<'c>],
    comments: &'c [Comment<'c>],
    /// The custom properties that it declares.
    declared: BTreeSet<String>,
    /// Those of them that say with `@property` what they can be set to.
    typed: HashMap<String, Syntax>,
    /// The rules, by the at-rule around them and their selectors, each with the place where it
    /// stands.
    rules: HashMap<(usize, String), usize>,
    /// What the selectors for an element weigh, by the at-rule around them and that element.
    weights: HashMap<(usize, String), Vec<(Weight, usize)>>,
    /// The stylesheets that are imported, each with the conditions.
    imports: BTreeMap<String, BTreeSet<String>>,
    is_after_the_imports: bool,
    /// Where something is wrong, against which rule, and what.
    found: Vec<(usize, &'static str, String)>,
}

/// What a comment says about a rule that does not hold.
struct Exception<'c> {
    /// Where the comment stands.
    at: usize,
    /// The line that it is for.
    line: usize,
    rule: &'c str,
}

/// Where a statement stands.
#[derive(Clone, Copy, Default)]
struct Place<'p> {
    /// The at-rule around it, when it has settings of its own and no properties.
    settings: Option<&'p str>,
    /// Whether something around it says what the declarations are for.
    has_subject: bool,
    is_in_keyframes: bool,
    /// Where the block of the at-rule around it begins, and zero outside every at-rule.
    at_rule: usize,
    /// The selectors of the rule around it.
    parent: Option<&'p Selector>,
}

/// The at-rules that say when or in which order something holds, and leave open what it is.
const TRANSPARENT: &[&str] = &[
    "container",
    "layer",
    "media",
    "scope",
    "starting-style",
    "supports",
];

fn name<'a>(name: &'a InterpolableIdent<'_>) -> &'a str {
    match name {
        InterpolableIdent::Literal(name) => name.raw,
        _ => "",
    }
}

impl<'c> Check<'c> {
    fn find(&mut self, at: usize, rule: &'static str, message: impl Into<String>) {
        self.found.push((at, rule, message.into()));
    }

    /// The words from here to there.
    fn between(&self, start: usize, end: usize) -> &'c [Word<'c>] {
        let first = self.words.partition_point(|word| word.start < start);
        let end = self.words.partition_point(|word| word.start < end);
        self.words.get(first..end).unwrap_or_default()
    }

    /// The words between the name of an at-rule and its block, or its end.
    fn prelude(&self, rule: &AtRule<'_>) -> &'c [Word<'c>] {
        let end = rule
            .block
            .as_ref()
            .map_or(rule.span.end, |block| block.span.start);
        self.between(rule.name.span.end, end)
    }

    /// Notes which custom properties there are, before anything asks for them.
    fn declarations_of_custom_properties(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            let block = match statement {
                Statement::Declaration(declaration) => {
                    let name = name(&declaration.name);
                    if name.starts_with("--") {
                        self.declared.insert(name.to_owned());
                    }
                    None
                }
                Statement::QualifiedRule(rule) => Some(&rule.block),
                Statement::KeyframeBlock(keyframe) => Some(&keyframe.block),
                Statement::AtRule(rule) => {
                    if rule.name.raw.eq_ignore_ascii_case("property") {
                        self.type_of_custom_property(rule);
                    }
                    rule.block.as_ref()
                }
                _ => None,
            };
            if let Some(block) = block {
                self.declarations_of_custom_properties(&block.statements);
            }
        }
    }

    fn type_of_custom_property(&mut self, rule: &AtRule<'_>) {
        let property = written(self.prelude(rule));
        self.declared.insert(property.clone());
        for statement in rule.block.iter().flat_map(|block| &block.statements) {
            let Statement::Declaration(declaration) = statement else {
                continue;
            };
            if !name(&declaration.name).eq_ignore_ascii_case("syntax") {
                continue;
            }
            for text in self
                .value(declaration)
                .iter()
                .filter(|word| word.kind == Kind::Text)
            {
                let syntax = text.text.trim_matches(['"', '\'']).trim();
                let words = words::words(syntax).unwrap_or_default();
                if self.language.allows("<syntax>", &words) != Some(true) {
                    let why = format!("`{syntax}` is not a kind of value");
                    self.find(text.start, "syntax-string-no-invalid", why);
                } else if let Ok(syntax) = Syntax::read(syntax)
                    && text.text.len() > "'*'".len()
                {
                    self.typed.insert(property.clone(), syntax);
                }
            }
        }
    }

    /// What a declaration sets its property to, with everything after the colon.
    fn value(&self, declaration: &Declaration<'_>) -> &'c [Word<'c>] {
        self.between(declaration.colon_span.end, declaration.span.end)
    }

    fn block(&mut self, block: &SimpleBlock<'_>, place: Place<'_>) {
        let has_comment = self.comments.iter().any(|comment| {
            (block.span.start..block.span.end).contains(&comment.span.start)
                && !is_exception(comment)
        });
        if block.statements.is_empty() && !has_comment {
            self.find(
                block.span.start,
                "block-no-empty",
                "there is nothing in this block",
            );
        }
        self.statements(&block.statements, place);
    }

    fn statements(&mut self, statements: &[Statement<'_>], place: Place<'_>) {
        self.declarations_of_one_block(statements);
        for statement in statements {
            match statement {
                Statement::AtRule(rule) => self.at_rule(rule, place),
                Statement::Declaration(declaration) => self.declaration(declaration, place),
                Statement::KeyframeBlock(keyframe) => {
                    let place = Place {
                        has_subject: true,
                        is_in_keyframes: true,
                        ..place
                    };
                    self.block(&keyframe.block, place);
                }
                Statement::QualifiedRule(rule) => self.rule(rule, place),
                _ => {}
            }
        }
    }

    /// What one declaration does to another in the same block.
    fn declarations_of_one_block(&mut self, statements: &[Statement<'_>]) {
        let mut before: Vec<(String, Vec<(Kind, String)>)> = Vec::new();
        let mut last = String::new();
        for statement in statements {
            let Statement::Declaration(declaration) = statement else {
                continue;
            };
            let at = declaration.span.start;
            let name = name(&declaration.name);
            let is_custom = name.starts_with("--");
            let name = if is_custom {
                name.to_owned()
            } else {
                name.to_lowercase()
            };

            // A shorthand sets everything it is short for, also what was set a line before.
            let plain = name.strip_prefix("-webkit-").unwrap_or(&name);
            let prefix = name.strip_suffix(plain).unwrap_or_default();
            let longhands = format!("longhands '{plain}'");
            for (earlier, _) in &before {
                let longhand = earlier.strip_prefix(prefix);
                if longhand.is_some_and(|longhand| self.language.lists(&longhands, longhand)) {
                    let why = format!("`{name}` undoes `{earlier}`, which is set before it");
                    self.find(at, "declaration-block-no-shorthand-property-overrides", why);
                }
            }

            // Two in a row, of which an old browser understands only the first, are meant. The
            // addresses of a font come one after the other as well.
            let shape = shape(self.value(declaration));
            let earlier = before.iter().find(|(earlier, _)| *earlier == name);
            let is_fallback = |earlier: &(String, Vec<_>)| last == name && earlier.1 != shape;
            match earlier {
                Some(_) if is_custom => {
                    let why = format!("`{name}` is set twice in this block");
                    self.find(at, "declaration-block-no-duplicate-custom-properties", why);
                }
                Some(earlier) if name != "src" && !is_fallback(earlier) => {
                    let why = format!("`{name}` is set twice in this block");
                    self.find(at, "declaration-block-no-duplicate-properties", why);
                }
                Some(_) => {}
                None => before.push((name.clone(), shape)),
            }
            if !is_custom {
                last = name;
            }
        }
    }

    fn declaration(&mut self, declaration: &Declaration<'_>, place: Place<'_>) {
        let at = declaration.span.start;
        let name = name(&declaration.name);
        let is_custom = name.starts_with("--");
        let lower = name.to_lowercase();
        let property = if is_custom { name } else { lower.as_str() };
        if !self
            .between(declaration.name.span().end, declaration.colon_span.start)
            .is_empty()
        {
            let why = format!("this cannot be read: `{name}` is not all there is before the colon");
            self.find(at, "syntax", why);
        }
        let mut words = self.value(declaration);
        if let [value @ .., sign, word] = words
            && sign.text == "!"
            && word.is("important")
        {
            words = value;
            if place.is_in_keyframes {
                let why = "a browser ignores `!important` in an animation";
                self.find(sign.start, "keyframe-declaration-no-important", why);
            }
        }
        self.check(FOR_PROPERTIES, property, place.settings.is_some(), words);
        if is_custom && !name.strip_prefix("--").is_some_and(is_kebab) {
            self.find(
                at,
                "custom-property-pattern",
                not_kebab("custom property", name),
            );
        }

        if let Some(at_rule) = place.settings {
            let setting = format!("@{at_rule} '{property}'");
            let any = format!("@{at_rule} '*'");
            let allowed = self.language.allows(&setting, words);
            match allowed.or_else(|| self.language.allows(&any, words)) {
                Some(true) => {}
                Some(false) => {
                    let why = format!("`{property}` cannot be `{}` here", written(words));
                    self.find(at, "at-rule-descriptor-value-no-unknown", why);
                }
                None => {
                    let why = format!("`@{at_rule}` has no setting `{property}`");
                    self.find(at, "at-rule-descriptor-no-unknown", why);
                }
            }
            return;
        }
        if !place.has_subject {
            let why = format!("nothing says what `{property}` is for");
            self.find(at, "no-invalid-position-declaration", why);
        }
        self.property(property, words, at);
    }

    /// Whether there is such a property, and whether it can be set to this.
    fn property(&mut self, property: &str, words: &[Word<'_>], at: usize) {
        let is_for_all =
            matches!(words, [only] if self.language.lists("<css-wide-keyword>", &only.name()));
        let is_open = is_for_all || values::is_decided_in_the_browser(words);
        let allowed = match self.typed.get(property) {
            Some(syntax) => Some(self.language.fits(syntax, words)),
            None if property.starts_with("--") => return,
            None => self.language.allows(&format!("'{property}'"), words),
        };
        match allowed {
            None => {
                let why = format!("there is no property `{property}`, or no longer");
                self.find(at, "property-no-unknown", why);
            }
            Some(false) if !is_open => {
                let why = format!("`{property}` cannot be `{}`", written(words));
                self.find(at, "declaration-property-value-no-unknown", why);
            }
            Some(_) => {}
        }
    }

    /// Applies the rules that look at the words.
    fn check(&mut self, rules: &[Rule], property: &str, is_setting: bool, words: &[Word<'_>]) {
        let value = Value {
            language: self.language,
            property,
            is_setting,
            words,
            declared: &self.declared,
        };
        for (rule, check) in rules {
            let found = check(&value).into_iter();
            self.found
                .extend(found.map(|(at, message)| (at, *rule, message)));
        }
    }

    fn rule(&mut self, rule: &QualifiedRule<'_>, place: Place<'_>) {
        self.is_after_the_imports = true;
        let at = rule.span.start;
        let mut reader = Reader {
            language: self.language,
            words: self.words,
            parent: place.parent,
            found: Vec::new(),
        };
        let selectors = reader.list(&rule.selector);
        self.found.append(&mut reader.found);

        let mut own = BTreeSet::new();
        for selector in &selectors {
            if !own.insert(&selector.text) {
                let why = format!("`{}` is there twice", selector.text);
                self.find(selector.start, "no-duplicate-selectors", why);
            }
        }
        let list = written(self.between(rule.selector.span.start, rule.selector.span.end));
        if list == "&" && place.parent.is_some() {
            let why = "`&` alone is the rule around it, so its declarations can stand there";
            self.find(at, "block-no-redundant-nested-style-rules", why);
        }
        let key = (place.at_rule, sorted(&selectors));
        match self.rules.get(&key).copied() {
            Some(first) => {
                let why = format!(
                    "`{list}` has a rule already, on line {}",
                    line(self.css, first)
                );
                self.find(at, "no-duplicate-selectors", why);
            }
            None => _ = self.rules.insert(key, at),
        }

        // In a list, one selector may weigh less than an earlier rule without the two ever setting
        // the same property, so only a rule that stands for itself is looked at.
        if let [selector] = selectors.as_slice()
            && !selector.element.is_empty()
            && has_declaration(&rule.block)
        {
            let key = (place.at_rule, selector.element.clone());
            let before = self.weights.entry(key).or_default();
            let heavier = before
                .iter()
                .find(|(weight, _)| *weight > selector.weight)
                .copied();
            before.push((selector.weight, at));
            if let Some((_, heavier)) = heavier {
                let line = line(self.css, heavier);
                let why = format!(
                    "`{list}` weighs less than the rule on line {line}, and has to come before it"
                );
                self.find(at, "no-descending-specificity", why);
            }
        }

        let parent = Selector::of_the_rule(selectors);
        let place = Place {
            settings: None,
            has_subject: true,
            parent: Some(&parent),
            ..place
        };
        self.block(&rule.block, place);
    }

    fn at_rule(&mut self, rule: &AtRule<'_>, place: Place<'_>) {
        let at = rule.span.start;
        let name = rule.name.raw.to_lowercase();
        let prelude = self.prelude(rule);
        if name == "import" {
            self.import(prelude, at);
        } else if name != "charset" && (name != "layer" || rule.block.is_some()) {
            self.is_after_the_imports = true;
        }

        // The boxes in the margin of a page all have the same settings, and so do the lists of
        // glyphs.
        let shared = [
            ("page-margin-box", "<page-margin-box>"),
            ("font-feature-type", "<font-feature-type>"),
        ];
        let shared = shared
            .iter()
            .find(|(_, names)| self.language.lists(names, &name));
        let kind = shared.map_or(name.as_str(), |(kind, _)| kind);
        match self.language.allows(&format!("@{kind}"), prelude) {
            None => {
                let why = format!("there is no at-rule `@{name}`, or no longer");
                self.find(at, "at-rule-no-unknown", why);
            }
            // Safari understands a comparison only since version 16.4 and Chrome since 104, and a
            // practice cannot always choose its browsers.
            Some(false)
                if ["custom-media", "import", "media"].contains(&name.as_str())
                    && prelude.iter().any(is_comparison) =>
            {
                let why = "write `(min-width: 768px)`, which every browser understands";
                self.find(at, "media-feature-range-notation", why);
            }
            Some(false) => {
                let why = format!("`{}` cannot stand after `@{name}`", written(prelude));
                self.find(at, "at-rule-prelude-no-invalid", why);
            }
            Some(true) => {}
        }
        self.check(FOR_AT_RULES, "", false, prelude);
        self.names(&name, prelude);

        let Some(block) = &rule.block else { return };
        if name == "keyframes" {
            self.keyframes(block);
        }
        let is_transparent = TRANSPARENT.contains(&name.as_str());
        let scope = Selector::of_the_scope();
        let place = Place {
            settings: match self.language.has_settings(kind) {
                true => Some(kind),
                false => place.settings.filter(|_| is_transparent),
            },
            has_subject: name == "scope" || place.has_subject && is_transparent,
            is_in_keyframes: false,
            at_rule: block.span.start,
            parent: match name.as_str() {
                "scope" => Some(&scope),
                _ => place.parent,
            },
        };
        self.block(block, place);
    }

    /// Whether the names that an at-rule gives are written like all the others.
    fn names(&mut self, at_rule: &str, prelude: &'c [Word<'c>]) {
        let first = prelude.first();
        let custom = first.and_then(|word| Some((word.start, word.text.strip_prefix("--")?)));
        match (at_rule, first, custom) {
            ("keyframes", Some(name), _) if !is_kebab(name.text) => {
                self.find(
                    name.start,
                    "keyframes-name-pattern",
                    not_kebab("animation", name.text),
                );
            }
            ("custom-media", _, Some((at, name))) if !is_kebab(name) => {
                self.find(at, "custom-media-pattern", not_kebab("media query", name));
            }
            ("property", _, Some((at, name))) if !is_kebab(name) => {
                self.find(
                    at,
                    "custom-property-pattern",
                    not_kebab("custom property", name),
                );
            }
            ("container", ..) => {
                let names = items(prelude).into_iter().filter_map(|item| match item {
                    [name] if name.kind == Kind::Name => Some(name),
                    _ => None,
                });
                let names = names
                    .filter(|name| !["and", "none", "not", "or"].contains(&name.name().as_str()));
                for (at, why) in wrong_container_names(names) {
                    self.find(at, "container-name-pattern", why);
                }
            }
            ("layer", ..) => self.layers(prelude),
            ("import", ..) => {
                for (nth, _) in prelude
                    .iter()
                    .enumerate()
                    .filter(|(_, word)| word.is("layer("))
                {
                    self.layers(inside(prelude, nth));
                }
            }
            _ => {}
        }
    }

    fn layers(&mut self, names: &[Word<'_>]) {
        for name in between_commas(names) {
            // A layer in a layer has a point in its name.
            let text = written(name);
            if let Some(first) = name.first().filter(|_| !is_kebab(&text.replace('.', "-"))) {
                self.find(first.start, "layer-name-pattern", not_kebab("layer", &text));
            }
        }
    }

    /// A browser reads an import only at the top, and one that is there twice is fetched for
    /// nothing.
    fn import(&mut self, prelude: &[Word<'_>], at: usize) {
        if self.is_after_the_imports {
            let why = "a browser ignores an import that comes after a rule";
            self.find(at, "no-invalid-position-at-import-rule", why);
        }
        let mut parts = items(prelude).into_iter().peekable();
        let Some(address) = parts.next() else { return };
        let first = address.first();
        if let Some(text) = first.filter(|word| word.kind == Kind::Text) {
            let why = format!("write `url({0})` for `{0}`, as everywhere else", text.text);
            self.find(at, "import-notation", why);
        }
        let quoted = address.iter().find(|word| word.kind == Kind::Text);
        let address = quoted
            .or(first)
            .map(|word| word.text.trim_matches(['"', '\'']));

        let mut shared = String::new();
        while let Some(part) = parts.next_if(|part| part.first().is_some_and(is_layer_or_support)) {
            shared.push_str(&written(part));
        }
        let rest: Vec<_> = parts.flatten().copied().collect();
        let conditions = between_commas(&rest)
            .into_iter()
            .map(|query| format!("{shared} {}", written(query)));
        let conditions: BTreeSet<_> = conditions.filter(|condition| condition != " ").collect();
        let before = self.imports.entry(address.unwrap_or_default().to_owned());
        let is_new = matches!(before, std::collections::btree_map::Entry::Vacant(_));
        let before = before.or_default();
        let is_twice = match conditions.is_empty() {
            true => !is_new,
            false => conditions
                .iter()
                .any(|condition| before.contains(condition)),
        };
        before.extend(conditions);
        if is_twice {
            let why = format!("`{}` is imported already", written(prelude));
            self.find(at, "no-duplicate-at-import-rules", why);
        }
    }

    fn keyframes(&mut self, block: &SimpleBlock<'_>) {
        let keyframes = block
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::KeyframeBlock(keyframe) => Some(keyframe),
                _ => None,
            });
        let of = |keyframe: &KeyframeBlock<'_>| -> Vec<(usize, String)> {
            let selectors = keyframe.selectors.iter().map(|selector| match selector {
                KeyframeSelector::Ident(word) => (word.span().start, name(word).to_lowercase()),
                KeyframeSelector::Percentage(percentage) => {
                    (percentage.span.start, format!("{}%", percentage.value.raw))
                }
            });
            selectors.collect()
        };
        let selectors: Vec<_> = keyframes.flat_map(of).collect();
        let is_word = |selector: &str| ["from", "to"].contains(&selector);
        let has_only_words = selectors.iter().all(|(_, selector)| is_word(selector));
        let mut before = BTreeSet::new();
        for (at, selector) in &selectors {
            if !before.insert(selector) {
                let why = format!("`{selector}` is there twice in this animation");
                self.find(*at, "keyframe-block-no-duplicate-selectors", why);
            }
            if is_word(selector) && !has_only_words {
                let why = format!(
                    "write a percentage for `{selector}`, as in the rest of this animation"
                );
                self.find(*at, "keyframe-selector-notation", why);
            }
        }
    }

    /// What is wrong between the words.
    fn text(&mut self) {
        if self.css.trim().is_empty() {
            self.find(0, "no-empty-source", "there is nothing in this stylesheet");
        }
        for comment in self.comments {
            let at = comment.span.start;
            let text = comment.content.trim_matches('*');
            let is_space = |sign: char| sign.is_ascii_whitespace();
            // `/*! ` begins a notice that has to stay, and `/*# ` says where a map is.
            let marked = comment.content.strip_prefix(['#', '!']);
            let is_marked = marked.is_some_and(|text| text.starts_with(is_space));
            if comment.content.trim().is_empty() {
                self.find(at, "comment-no-empty", "there is nothing in this comment");
            } else if !is_marked && !(text.starts_with(is_space) && text.ends_with(is_space)) {
                let why = "a comment needs a space after it opens and before it closes";
                self.find(at, "comment-whitespace-inside", why);
            }
        }
        for (at, _) in self
            .css
            .char_indices()
            .filter(|(_, sign)| is_irregular_space(*sign))
        {
            let is_in = |start: usize, end: usize| (start..end).contains(&at);
            let mut texts = self.words.iter().filter(|word| word.kind == Kind::Text);
            let mut comments = self.comments.iter();
            if !texts.any(|word| is_in(word.start, word.end))
                && !comments.any(|comment| is_in(comment.span.start, comment.span.end))
            {
                self.find(
                    at,
                    "no-irregular-whitespace",
                    "a space that is not one to CSS",
                );
            }
        }
    }

    /// Where a rule does not hold, because somebody wrote down why.
    fn exceptions(&mut self) -> Vec<Exception<'c>> {
        let mut exceptions = Vec::new();
        for comment in self.comments.iter().filter(|comment| is_exception(comment)) {
            let at = comment.span.start;
            let text = comment.content.trim().strip_prefix("css-allow-next-line ");
            let parts = text.and_then(|text| text.split_once(" -- "));
            // A reason has a word in it. Any sign at all would otherwise be one.
            let parts = parts.filter(|(_, reason)| reason.contains(char::is_alphabetic));
            let Some((rules, _)) = parts else {
                let why = "an exception is for the next line, and says for which rule and why: \
                           `css-allow-next-line <rule> -- <reason>`";
                self.find(at, "exception", why);
                continue;
            };
            let line = line(self.css, comment.span.end) + 1;
            let rules = rules.split(',').map(str::trim);
            exceptions.extend(rules.map(|rule| Exception { at, line, rule }));
        }
        exceptions
    }
}

/// Whether a comment is there to say that a rule does not hold.
///
/// Many people write the one of Stylelint by habit. It does nothing here, so it is refused, and whoever
/// wrote it reads how it is done.
fn is_exception(comment: &Comment<'_>) -> bool {
    let text = comment.content.trim_start();
    text.starts_with("css-allow") || text.starts_with("stylelint-")
}

fn has_declaration(block: &SimpleBlock<'_>) -> bool {
    block.statements.iter().any(|statement| match statement {
        Statement::Declaration(_) => true,
        Statement::AtRule(rule) => rule.block.as_ref().is_some_and(has_declaration),
        _ => false,
    })
}

fn is_comparison(word: &Word<'_>) -> bool {
    ["<", ">", "="].contains(&word.text)
}

fn is_layer_or_support(word: &Word<'_>) -> bool {
    ["layer", "supports"].contains(&word.name().as_str())
}

/// What a value looks like when its numbers do not count, and neither does `!important`. Where two
/// values look the same, a browser that understands one of them understands the other.
fn shape(words: &[Word<'_>]) -> Vec<(Kind, String)> {
    let words = words.iter().take_while(|word| word.text != "!");
    let shape = words.map(|word| {
        let name = match word.kind {
            Kind::Name if word.text.starts_with("--") => String::new(),
            Kind::Name | Kind::Function => word.name(),
            _ => word.unit.to_owned(),
        };
        (word.kind, name)
    });
    shape.collect()
}
