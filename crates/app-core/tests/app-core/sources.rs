//! What must not stand in the source of any page: a text that is not in the catalogue, a form that is not
//! checked, HTML that nobody has escaped, and what a browser refuses to run.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use openrunic_i18n::TEXTS as CATALOGUE_TEXTS;
use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};

/// The crates whose pages people read, and this one.
pub fn crates() -> Vec<PathBuf> {
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let is_one = |name: &str| {
        ["app-core", "assistant-panel", "portal", "web"].contains(&name)
            || name.starts_with("web-")
            || name.starts_with("portal-")
    };
    let mut found: Vec<_> = fs::read_dir(all)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| is_one(path.file_name().unwrap().to_str().unwrap()))
        .collect();
    found.sort();
    found
}

/// Every source in a folder, with its path.
pub fn sources(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            found.push((path, source));
        }
    }
    found
}

/// Whether a file has nothing but the tests of the one above it: `form/tests.rs` those of `form.rs`. Nobody sees what they
/// make up. A page about tests, which has the same name, is read like every other.
fn is_tests(path: &Path, sources: &[(PathBuf, String)]) -> bool {
    let above = path.parent().map(|folder| folder.with_extension("rs"));
    path.ends_with("tests.rs")
        && sources.iter().any(|(path, source)| {
            Some(path) == above.as_ref() && source.contains("#[cfg(test)]\nmod tests;")
        })
}

/// Fields of a component that somebody reads.
const TEXTS: [&str; 19] = [
    "caption",
    "close",
    "close_label",
    "content",
    "description",
    "error",
    "header",
    "hint",
    "label",
    "menu_label",
    "message",
    "overline",
    "placeholder",
    "question",
    "subject",
    "text",
    "title",
    "tone_label",
    "unit",
];

/// Attributes that somebody reads.
const SAID: [&str; 8] = [
    "alt",
    "aria-description",
    "aria-label",
    "aria-roledescription",
    "aria-valuetext",
    "data-label",
    "placeholder",
    "title",
];

/// Functions that are given a text, and the places of it: as `form.input(..)`, or as `Page::new(..)`.
const METHODS: [(&str, &[usize]); 14] = [
    ("about", &[0]),
    ("at", &[1]),
    ("checkbox", &[0]),
    ("explained", &[1]),
    ("group", &[0]),
    ("input", &[0]),
    ("option", &[0]),
    ("part", &[0, 1]),
    ("pieces", &[1]),
    ("radio", &[0]),
    ("select", &[0]),
    ("switch", &[0]),
    ("textarea", &[0]),
    ("draw", &[0]),
];
const FUNCTIONS: [(&str, &[usize]); 11] = [
    ("Alert::new", &[1]),
    ("Choice::new", &[1]),
    ("Command::new", &[2]),
    ("IconButton::new", &[1]),
    ("Link::new", &[0]),
    ("Message::done", &[0, 1]),
    ("Page::new", &[0]),
    ("Progress::new", &[0]),
    ("SideNavItem::new", &[1]),
    ("Toast::new", &[1]),
    ("option", &[1]),
];

/// These take the name of a text and give the text.
const CATALOGUE: [&str; 4] = ["say", "counted", "message", "search_words"];

/// What is written the same in every language: units, and the names of lists of codes. Beats a minute are not one of
/// them.
const SAME: [&str; 9] = [
    "/min", "Cel", "CVX", "RxNorm", "cm", "kg", "kg/m2", "mm[Hg]", "mmHg",
];

/// Lists of words that go into a record and are no words of the screen. They stay as they are, because whoever signs a
/// note has to find in it what they have read.
const RECORDS: [&str; 1] = ["web-encounter/src/commands.rs"];

/// What is wrong with a source, each with its line.
#[derive(Default)]
struct Reader {
    found: Vec<String>,
}

fn is(token: Option<&TokenTree>, sign: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punct)) if punct.as_char() == sign)
}

fn word(token: Option<&TokenTree>) -> Option<String> {
    match token {
        Some(TokenTree::Ident(word)) => Some(word.to_string()),
        _ => None,
    }
}

/// The content of a text in quotes.
fn literal(token: &TokenTree) -> Option<String> {
    let TokenTree::Literal(literal) = token else {
        return None;
    };
    let written = literal.to_string();
    let content = written.trim_start_matches(['r', '#']).strip_prefix('"')?;
    Some(content.trim_end_matches('#').strip_suffix('"')?.to_owned())
}

/// Whether there is anything to translate in it: a letter, outside of the places for values. A number with letters,
/// such as `OR-100482`, is the same everywhere.
fn is_language(text: &str) -> bool {
    let text = text.trim();
    let is_number = text.contains(|c: char| c.is_ascii_digit())
        && !text.contains(|c: char| c.is_lowercase() || c.is_whitespace());
    if is_number || SAME.contains(&text) {
        return false;
    }
    let mut depth = 0;
    let mut previous = ' ';
    text.chars().any(|c| {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        // The letter after a backslash is a sign, such as the end of a line.
        let is_letter = c.is_alphabetic() && depth == 0 && previous != '\\';
        previous = c;
        is_letter
    })
}

/// Whether it says how something looks and not what it says.
fn is_class(text: &str) -> bool {
    let is_ours = |word: &str| word.starts_with("or-") || word.starts_with("portal-");
    text.split_whitespace().all(is_ours)
}

/// Whether it is the name of a struct, and neither that of a value nor that of a constant.
fn is_type(name: &str) -> bool {
    name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase)
}

/// The arguments of a call.
fn arguments(call: &Group) -> Vec<Vec<TokenTree>> {
    let mut all = vec![Vec::new()];
    for token in call.stream() {
        if is(Some(&token), ',') {
            all.push(Vec::new());
        } else if let Some(last) = all.last_mut() {
            last.push(token);
        }
    }
    all
}

impl Reader {
    fn reports(&mut self, token: &TokenTree, what: &str) {
        self.found
            .push(format!("{}: {what}: {token}", token.span().start().line));
    }

    /// Refuses every text in an expression that is not looked up.
    ///
    /// A piece of a page and a component inside of it are left out. [`Reader::code`] comes to them as well and knows
    /// what a class or a step is there.
    fn text(&mut self, tokens: &[TokenTree]) {
        for (place, token) in tokens.iter().enumerate() {
            if literal(token).is_some_and(|text| is_language(&text) && !is_class(&text)) {
                self.reports(token, "a text that is not in the catalogue");
            }
            if let TokenTree::Group(group) = token {
                let before =
                    |steps: usize| place.checked_sub(steps).and_then(|place| tokens.get(place));
                let is_read_elsewhere = if is(before(1), '!') {
                    word(before(2)).is_some_and(|name| {
                        CATALOGUE.contains(&name.as_str()) || name.starts_with("html")
                    })
                } else {
                    group.delimiter() == Delimiter::Brace
                        && word(before(1)).is_some_and(|name| is_type(&name))
                };
                if !is_read_elsewhere {
                    self.text(&group.stream().into_iter().collect::<Vec<_>>());
                }
            }
        }
    }

    /// Reads Rust.
    fn code(&mut self, tokens: TokenStream) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        for (place, token) in tokens.iter().enumerate() {
            let before =
                |steps: usize| place.checked_sub(steps).and_then(|place| tokens.get(place));
            let next = tokens.get(place + 1);
            match token {
                // What stands in an attribute is a remark, or something for the compiler.
                TokenTree::Group(_) if is(before(1), '#') => {}
                // Nobody sees what the tests of a file make up.
                TokenTree::Group(_)
                    if word(before(2)).as_deref() == Some("mod")
                        && before(3).is_some_and(|remark| remark.to_string() == "[cfg (test)]") => {
                }
                TokenTree::Group(group) if is(before(1), '!') => match word(before(2)).as_deref() {
                    Some("html" | "html_lazy") => self.page(group.stream(), false),
                    _ => self.code(group.stream()),
                },
                TokenTree::Group(group) => {
                    if group.delimiter() == Delimiter::Parenthesis {
                        self.call(&tokens, place, group);
                    }
                    self.code(group.stream());
                }
                TokenTree::Ident(name) => {
                    let name = name.to_string();
                    let is_field =
                        is(next, ':') && !is(tokens.get(place + 2), ':') && !is(before(1), ':');
                    if is_field && TEXTS.contains(&name.as_str()) {
                        let value = tokens
                            .iter()
                            .skip(place + 2)
                            .take_while(|token| !is(Some(token), ',') && !is(Some(token), ';'));
                        self.text(&value.cloned().collect::<Vec<_>>());
                    }
                    if ["from_already_escaped", "push_already_escaped", "PreEscaped"]
                        .contains(&name.as_str())
                    {
                        self.reports(token, "HTML that nobody has escaped");
                    }
                }
                _ => {}
            }
        }
    }

    /// Looks at the texts that a function is given.
    fn call(&mut self, tokens: &[TokenTree], place: usize, call: &Group) {
        let before = |steps: usize| place.checked_sub(steps).and_then(|place| tokens.get(place));
        let Some(name) = word(before(1)) else { return };
        let places = if is(before(2), '.') {
            METHODS.iter().find(|(known, _)| *known == name)
        } else {
            let path = word(before(4)).filter(|_| is(before(2), ':'));
            let path = path.map_or(name.clone(), |path| format!("{path}::{name}"));
            FUNCTIONS.iter().find(|(known, _)| *known == path)
        };
        let Some((_, places)) = places else { return };
        for (place, argument) in arguments(call).iter().enumerate() {
            if places.contains(&place) {
                self.text(argument);
            }
        }
    }

    /// Reads the inside of `html!`. What stands on the cap of a key is the same in every language.
    fn page(&mut self, tokens: TokenStream, is_key: bool) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let mut place = 0;
        let mut opens_key = false;
        while let Some(token) = tokens.get(place) {
            let next = tokens.get(place + 1);
            match token {
                _ if is(Some(token), '@') => {
                    place = self.control(&tokens, place + 1);
                    continue;
                }
                _ if is(Some(token), '=') => {
                    if let Some(value) = next {
                        self.attribute(&attribute(&tokens, place), value);
                    }
                    place += 2;
                    continue;
                }
                TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
                    self.page(group.stream(), is_key || opens_key);
                    opens_key = false;
                }
                TokenTree::Group(group) => self.code(group.stream()),
                TokenTree::Ident(name) if *name == "kbd" => opens_key = true,
                _ if !is_key && literal(token).is_some_and(|text| is_language(&text)) => {
                    self.reports(token, "a text that is not in the catalogue");
                }
                _ => {}
            }
            place += 1;
        }
    }

    /// Reads `@if`, `@for`, `@match` and `@let`, and says where the page goes on.
    fn control(&mut self, tokens: &[TokenTree], from: usize) -> usize {
        let kind = word(tokens.get(from)).unwrap_or_default();
        let ends = |token: &TokenTree| match token {
            TokenTree::Group(group) => group.delimiter() == Delimiter::Brace && kind != "let",
            token => kind == "let" && is(Some(token), ';'),
        };
        let end = tokens
            .iter()
            .skip(from)
            .position(ends)
            .map_or(tokens.len(), |length| from + length);
        self.code(
            tokens
                .get(from..end)
                .unwrap_or_default()
                .iter()
                .cloned()
                .collect(),
        );
        if let (Some(TokenTree::Group(arms)), "match") = (tokens.get(end), kind.as_str()) {
            let arms: Vec<_> = arms.stream().into_iter().collect();
            // Each is a pattern, an arrow, and something for the page.
            for arm in arms.split(|token| is(Some(token), ',')) {
                let arrow = arm
                    .iter()
                    .position(|token| is(Some(token), '>'))
                    .map_or(0, |arrow| arrow + 1);
                self.page(
                    arm.get(arrow..)
                        .unwrap_or_default()
                        .iter()
                        .cloned()
                        .collect(),
                    false,
                );
            }
            return end + 1;
        }
        end
    }

    fn attribute(&mut self, name: &str, value: &TokenTree) {
        if name == "style" || name.starts_with("on") {
            self.reports(
                value,
                &format!("`{name}`, which no browser runs on our pages"),
            );
        }
        if name == "method"
            && literal(value).is_some_and(|method| method.eq_ignore_ascii_case("post"))
        {
            self.reports(value, "a form that is no `PostForm`");
        }
        if SAID.contains(&name) {
            self.text(std::slice::from_ref(value));
        }
        if let TokenTree::Group(group) = value {
            self.code(group.stream());
        }
    }
}

/// The name of the attribute whose `=` stands here: `aria-label`.
fn attribute(tokens: &[TokenTree], equals: usize) -> String {
    let mut name = Vec::new();
    for token in tokens.iter().take(equals).rev() {
        match token {
            TokenTree::Ident(part) if name.len().is_multiple_of(2) => name.push(part.to_string()),
            token if is(Some(token), '-') && !name.len().is_multiple_of(2) => {
                name.push("-".to_owned())
            }
            _ => break,
        }
    }
    name.reverse();
    name.concat()
}

/// What is wrong with a source.
fn found(source: &str) -> Vec<String> {
    let mut reader = Reader::default();
    reader.code(source.parse().unwrap());
    reader.found
}

#[test]
fn no_page_has_a_text_that_is_not_in_the_catalogue_or_a_form_that_is_not_checked() {
    let crates = crates();
    assert!(crates.len() >= 3, "{crates:?}");
    let mut wrong = Vec::new();
    // What a form is, the one that signs somebody out who has left, and the word that puts the cursor into the only
    // field of a form.
    let mut allowed = vec![
        ("app-core/src/form.rs", "a form that is no `PostForm`"),
        ("app-core/src/draw.rs", "a form that is no `PostForm`"),
        ("app-core/src/form.rs", "HTML that nobody has escaped"),
    ];
    for folder in &crates {
        let sources = sources(&folder.join("src"));
        assert!(!sources.is_empty(), "{folder:?}");
        for (path, source) in &sources {
            // The visitor speaks to whoever writes a test.
            if path.starts_with(folder.join("src/testing")) || is_tests(path, &sources) {
                continue;
            }
            let is_record = RECORDS.iter().any(|file| path.ends_with(file));
            for found in found(source) {
                if is_record && found.contains("a text that is not in the catalogue") {
                    continue;
                }
                let is_this =
                    |(file, what): &(&str, &str)| path.ends_with(file) && found.contains(what);
                match allowed.iter().position(is_this) {
                    Some(place) => _ = allowed.remove(place),
                    None => wrong.push(format!("{}:{found}", path.display())),
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(allowed.is_empty(), "nobody needs {allowed:?} any more");
}

#[test]
fn only_a_file_with_the_tests_of_another_is_left_out() {
    let file = |path: &str, source: &str| (PathBuf::from(path), source.to_owned());
    let sources = [
        file("src/form.rs", "fn page() {}\n\n#[cfg(test)]\nmod tests;\n"),
        file("src/orders.rs", "mod tests;\n"),
        file("src/lib.rs", "mod form;\nmod orders;\nmod tests;\n"),
    ];
    let is_left_out = |path: &str| is_tests(Path::new(path), &sources);
    assert!(is_left_out("src/form/tests.rs"));
    // These are pages about the tests of a patient.
    assert!(!is_left_out("src/orders/tests.rs"));
    assert!(!is_left_out("src/tests.rs"));
    assert!(!is_left_out("src/form/list.rs"));
}

#[test]
fn a_text_is_found_wherever_it_can_stand() {
    for source in [
        r#"html! { p { "No patients yet" } }"#,
        r#"html! { @if none { "None" } @else { (count) } }"#,
        r#"html! { @match tone { Tone::Done => { "Done" }, _ => (more) } }"#,
        r#"html! { @match tone { Tone::Done => "Done", _ => (more) } }"#,
        r#"html! { @for row in rows { li { (row) " days" } } }"#,
        r#"html! { button aria-label="Close" {} }"#,
        r#"html! { button aria-label={ "Close " (name) } {} }"#,
        r#"html! { input placeholder=(format!("Search {name}")); }"#,
        r#"html! { (Button { label: "Save", ..Button::default() }) }"#,
        r#"html! { (Button { label: if new { "Register" } else { name }, ..Button::default() }) }"#,
        r#"html! { (Button { label: if IS_NEW { "Register" } else { name }, ..Button::default() }) }"#,
        r#"html! { (Button { content: Some(html! { span class="or-mono" { "Code" } }), ..Button::default() }) }"#,
        r#"html! { (Modal { close: Some(Control { label: "Close", press: step("back") }), ..Modal::default() }) }"#,
        r#"html! { (Input { unit: "days", ..field!(form.supply).input(say!(t, "orders.supply")) }) }"#,
        r#"fn button() { Button { label: "Save", ..Button::default() } }"#,
        r#"html! { (field!(form.name).input("Family name")) }"#,
        r#"fn page() { Page::new("Patients", body) }"#,
        r#"fn page() { Page::new(format!("{count} patients"), body) }"#,
        r#"fn page() { change.done("/patients", Message::done("Registered", "")) }"#,
        r#"fn link() { Link::new("Patients", "/patients") }"#,
        r#"fn command() { Command::new("register", Icon::Plus, "Register", press) }"#,
        r#"fn check() { mistakes.at(name!(self.family), "Enter a name.") }"#,
        r##"html! { p { (r#"Not "yet""#) } p { r#"Not "yet""# } }"##,
        r#"html! { p { "STEP 1" } }"#,
        r#"html! { p { "or-caption" } }"#,
        r#"html! { (Card { title: "or-caption or not", ..Card::default() }) }"#,
        r#"mod tests { fn button() { Button { label: "Save", ..Button::default() } } }"#,
    ] {
        let found = found(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert!(
            found[0].contains("a text that is not in the catalogue"),
            "{found:?}"
        );
    }
}

#[test]
fn what_is_no_text_is_left_alone() {
    for source in [
        r#"html! { p class="or-body" id={ (id) "-hint" } { (say!(t, "patients.none")) ": " (name) } }"#,
        r#"html! { p class={ "or-money" @if total { " or-money--total" } } {} }"#,
        r#"html! { kbd class="or-topbar__kbd" { "Cmd K" } }"#,
        r#"html! { @match kind { "office" => (one), _ => {} } @if kind == "office" { (one) } @let a = "b"; }"#,
        r#"html! { button aria-label=(say!(t, "common.close")) data-tone="warm" {} }"#,
        r#"html! { (Button { label: say!(t, "common.save"), press: Press::SubmitAs { name: "step", value: "save" }, ..x }) }"#,
        r#"html! { (Button { label: &format!("{first} {last}"), id: "save", ..Button::default() }) }"#,
        r#"html! { (Button { content: Some(html! { span class="or-mono" { (code) } }), ..Button::default() }) }"#,
        r#"html! { (Modal { close: Some(Control { label: say!(t, "common.close"), press: step("back") }), ..x }) }"#,
        r#"const WEIGHT: Sign = Sign { id: "weight", unit: "kg", limits: (0.2, 500.0) };"#,
        r#"/// Says "Save" to everybody.
           fn command() { Command::new("register", Icon::Plus, say!(t, "patients.register"), press) }"#,
        r#"struct Shown<'a> { label: &'a str, title: String }"#,
        r#"fn page() { assert!(ready, "the page is ready"); visit.get("/bff/v0/patients") }"#,
        r#"fn link() { Link::new(say!(t, "nav.patients"), "/patients") }"#,
        r#"html! { (ReadAloud { class: "or-assistant__readback", text: "or-caption or-muted", ..x }) }"#,
        r#"fn line() { let line = |text: &str| { let class = gone.then_some("or-line--deleted"); }; }"#,
        r#"html! { (Input { placeholder: "OR-100482", ..x }) span { "CVX " (code) } }"#,
        r##"#[cfg(test)] mod tests { fn button() { Button { label: "Save", ..Button::default() } } }"##,
    ] {
        assert_eq!(found(source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn what_a_browser_must_not_be_given_is_found() {
    for (source, what) in [
        (
            r#"html! { form method="post" action="/patients" {} }"#,
            "a form that is no `PostForm`",
        ),
        (
            r#"html! { form method="POST" action="/patients" {} }"#,
            "a form that is no `PostForm`",
        ),
        (r#"html! { p style="color: red" {} }"#, "`style`"),
        (r#"html! { p onclick=(what) {} }"#, "`onclick`"),
        (
            r#"fn raw(note: String) { Html::from_already_escaped(note) }"#,
            "HTML that nobody has escaped",
        ),
        (
            r#"html! { (PreEscaped(note)) }"#,
            "HTML that nobody has escaped",
        ),
    ] {
        let found = found(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert!(found[0].contains(what), "{found:?}");
    }
    assert!(found(r#"html! { form method="get" action="/patients" {} }"#).is_empty());
}

/// Everything that stands in quotes in a source. A remark is not a part of it.
fn quoted(tokens: TokenStream, found: &mut HashSet<String>) {
    for token in tokens {
        match &token {
            TokenTree::Group(group) => quoted(group.stream(), found),
            token => found.extend(literal(token)),
        }
    }
}

/// The compiler refuses the name of a text that does not exist. It does not notice a text that no page says any more,
/// and somebody would go on translating it.
#[test]
fn every_text_is_said_by_a_page() {
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut said = HashSet::new();
    for folder in fs::read_dir(all).unwrap() {
        for (_, source) in sources(&folder.unwrap().path().join("src")) {
            quoted(source.parse().unwrap(), &mut said);
        }
    }
    let names = CATALOGUE_TEXTS.iter().map(|text| text.name);
    let silent: Vec<_> = names.filter(|name| !said.contains(*name)).collect();
    assert!(silent.is_empty(), "no page says {silent:#?}");
}

/// The names that a stylesheet uses and nobody defines.
fn unknown<'a>(styles: &'a str, known: &[&str]) -> Vec<&'a str> {
    let used = styles.split("var(").skip(1);
    used.filter_map(|after| after.split([')', ',']).next())
        .map(str::trim)
        .filter(|name| {
            let defined = format!("{name}:");
            !known.iter().any(|known| known.contains(&defined))
        })
        .collect()
}

#[test]
fn a_stylesheet_takes_its_colours_and_sizes_from_the_design_system() {
    let styles = "a { color: var(--ink); gap: calc(2 * var( --gap, 1px)); top: var(--in) }";
    assert_eq!(unknown(styles, &["--ink: #111", "b{--in:0}"]), ["--gap"]);

    let system = openrunic_ui::stylesheet("");
    let system = String::from_utf8(system.bytes.into_owned()).unwrap();
    let of = |folder: &Path| fs::read_to_string(folder.join("src/styles.css"));
    let mut read = 0;
    let mut wrong = Vec::new();
    for folder in crates() {
        let Ok(own) = of(&folder) else { continue };
        read += 1;
        // The styles of the frame, such as those of `web`, are there on every page of its app. And a style that is
        // the same but for a number is made in Rust.
        let name = folder.file_name().unwrap().to_str().unwrap();
        let app = name.split('-').next().unwrap();
        let frame = of(&folder.with_file_name(app)).unwrap_or_default();
        let made = sources(&folder.join("src"));
        let mut known = vec![system.as_str(), &frame, &own];
        known.extend(made.iter().map(|(_, source)| source.as_str()));
        let unknown = unknown(&own, &known).into_iter();
        wrong.extend(unknown.map(|unknown| format!("{name}: nobody defines {unknown}")));
    }
    assert!(read >= 3);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
