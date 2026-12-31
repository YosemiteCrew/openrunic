//! The gallery, and what has to be true of every component in every state.

use crate::support::{Shown, by_id, classes};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::LazyLock;
use std::time::Duration;
use std::{fs, thread};

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_openrunic-gallery"))
}

fn run(arguments: &[&str]) -> Output {
    program()
        .args(arguments)
        .output()
        .expect("the program starts")
}

/// Where the gallery is written to for these tests.
static FOLDER: LazyLock<PathBuf> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gallery");
    // A page that is not there any more must not make a link good.
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    let done = run(&["--write", folder.to_str().unwrap()]);
    assert!(done.status.success(), "{done:?}");
    folder
});

/// Every page of the gallery by its address.
fn pages() -> BTreeMap<String, Shown> {
    let files = fs::read_dir(&*FOLDER).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    names
        .filter(|name| name.ends_with(".html"))
        .map(|name| {
            let page = fs::read_to_string(FOLDER.join(&name)).unwrap();
            (name, Shown::page(&page))
        })
        .collect()
}

#[test]
fn the_first_page_leads_to_every_component_in_every_state() {
    let mut pages = pages();
    let first = pages.remove("index.html").unwrap();
    let mut components = BTreeSet::new();
    for link in first.all("nav a") {
        let address = link.attr("href").unwrap();
        // The program does not know any other way of writing one, such as `%20` for a space.
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-.".contains(c);
        assert!(address.chars().all(plain), "{address}");
        let title: String = link.text().collect();
        let page = pages.remove(address).expect(&title);
        // A test finds a story by what its link says, and the page says the same.
        assert_eq!(page.text("title"), title);
        assert_eq!(page.attribute("html", "lang"), Some("en"));
        components.insert(title.split_once(": ").unwrap().0.to_owned());
    }
    assert!(pages.is_empty(), "nothing leads to {:?}", pages.keys());
    let components: Vec<_> = components.iter().map(String::as_str).collect();
    assert_eq!(
        components,
        [
            "Alert",
            "Badge",
            "Button",
            "Card",
            "Checkbox",
            "DescriptionList",
            "Drawer",
            "EmptyState",
            "Footer",
            "Glyph",
            "IconButton",
            "Input",
            "Logo",
            "Modal",
            "NavBar",
            "Progress",
            "Radio",
            "Select",
            "SideNav",
            "Switch",
            "Symbol",
            "Table",
            "Tabs",
            "Tag",
            "Textarea",
            "Toast",
            "Tooltip",
            "VitalStat",
        ]
    );
}

#[test]
fn every_file_that_a_page_asks_for_is_there() {
    let mut asked = BTreeSet::new();
    for (name, page) in pages() {
        for element in page.all("link[href], img[src], iframe[src]") {
            let address = element.attr("href").or(element.attr("src")).unwrap();
            assert!(FOLDER.join(address).is_file(), "{name}: {address}");
            asked.insert(address.to_owned());
        }
    }
    assert!(asked.iter().any(|address| address.ends_with(".css")));
    assert!(asked.iter().any(|address| address.ends_with(".svg")));
}

#[test]
fn whatever_refers_to_something_on_the_page_finds_it() {
    let mut found = 0;
    for (name, page) in pages() {
        let ids = page.all("[id]");
        let ids: Vec<_> = ids.iter().map(|one| one.attr("id").unwrap()).collect();
        let distinct: BTreeSet<_> = ids.iter().collect();
        assert_eq!(ids.len(), distinct.len(), "{name} has an id twice: {ids:?}");
        for attribute in [
            "for",
            "aria-labelledby",
            "aria-describedby",
            "aria-controls",
            "popovertarget",
            "data-counter",
            "data-needs",
        ] {
            for element in page.all(&format!("[{attribute}]")) {
                for id in element.attr(attribute).unwrap().split_whitespace() {
                    let id = id.trim_start_matches('#');
                    assert!(page.has(&by_id(id)), "{name}: {attribute} {id}");
                    found += 1;
                }
            }
        }
    }
    assert!(found > 200, "{found}");
}

#[test]
fn whatever_somebody_can_use_has_a_name() {
    for (name, page) in pages() {
        for control in page.all("a, button, input, select, textarea, dialog") {
            let said = |id: &str| page.text(&by_id(id));
            let labels = page.all("label[for]");
            let label = labels
                .iter()
                .find(|label| label.attr("for") == control.attr("id"));
            let called = control
                .attr("aria-label")
                .map(str::to_owned)
                .or_else(|| control.attr("aria-labelledby").map(said))
                .or_else(|| label.map(|label| label.text().collect()))
                // What stands in a link or a button is its name. In a dialog or a list of options it is not.
                .or_else(|| {
                    let named_by_text = ["a", "button"].contains(&control.value().name());
                    named_by_text.then(|| control.text().collect())
                })
                .unwrap_or_default();
            assert!(!called.trim().is_empty(), "{name}: {}", control.html());
        }
    }
}

#[test]
fn no_page_has_a_script_or_a_style_in_it() {
    // The apps forbid both, so whatever needed one would be broken there.
    for (name, page) in pages() {
        assert!(!page.has("script, style, [style]"), "{name}");
        for element in page.all("*") {
            let handler = element
                .value()
                .attrs()
                .find(|(name, _)| name.starts_with("on"));
            assert_eq!(handler, None, "{name}");
        }
    }
}

#[test]
fn what_waits_for_the_browser_program_can_be_looked_at_without_it() {
    let pages = pages();
    assert!(pages["feedback-alert--dismissible.html"].has("[data-dismiss]"));
    for (name, page) in pages {
        assert!(!page.has("[hidden]"), "{name}");
    }
}

#[test]
fn every_class_that_a_component_writes_is_one_the_stylesheet_knows() {
    let pages = pages();
    let styles = pages["index.html"].attribute("link[rel=stylesheet]", "href");
    let styles = fs::read_to_string(FOLDER.join(styles.unwrap())).unwrap();
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let known: BTreeSet<_> = styles
        .split('}')
        .filter_map(|rule| Some(rule.rsplit_once('{')?.0))
        .flat_map(|selectors| selectors.split('.').skip(1))
        .map(|class| class.split(|c| !is_part(c)).next().unwrap())
        .collect();
    let written = pages.values().flat_map(|page| page.all("[class]"));
    let written: BTreeSet<_> = written
        .flat_map(|element| classes(&element))
        // An icon says which one it is.
        .filter(|class| !class.starts_with("lucide"))
        .collect();
    // These look like what they stand in, and say what they are.
    let without_a_rule: Vec<_> = written.difference(&known).copied().collect();
    let plain = ["or-nav-bar--bone", "or-tabs__label", "or-tag__remove-icon"];
    assert_eq!(without_a_rule, plain);
    // And these are for the texts of a page, which no component writes.
    let without_an_element: Vec<_> = known.difference(&written).copied().collect();
    let for_pages = ["or-editorial", "or-hero", "or-visually-hidden"];
    assert_eq!(without_an_element, for_pages);
}

/// The program while it serves the gallery.
struct Served {
    program: Child,
    address: String,
}

impl Served {
    fn start() -> Self {
        let mut program = program();
        let program = program.arg("127.0.0.1:0").stdout(Stdio::piped());
        let mut served = Self {
            program: program.spawn().unwrap(),
            address: String::new(),
        };
        let mut said = String::new();
        let output = served.program.stdout.take().unwrap();
        BufReader::new(output).read_line(&mut said).unwrap();
        let address = said.trim_end().strip_prefix("The gallery is at http://");
        served.address = address.expect(&said).trim_end_matches('/').to_owned();
        served
    }

    /// The head and the body of the answer to a request.
    fn answer(&self, request: &str) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        write!(stream, "{request}\r\nHost: gallery\r\n\r\n").unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let end = answer
            .windows(4)
            .position(|four| four == b"\r\n\r\n")
            .unwrap();
        let body = answer.split_off(end + 4);
        (String::from_utf8(answer).unwrap(), body)
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.program.kill().unwrap();
        self.program.wait().unwrap();
    }
}

#[test]
fn a_browser_gets_the_same_pages() {
    let served = Served::start();
    // The first page has a short address too, and what comes after the name is not a part of it.
    for (address, file) in [
        ("/", "index.html"),
        ("/index.html", "index.html"),
        (
            "/forms-checkbox--default.html?again",
            "forms-checkbox--default.html",
        ),
    ] {
        let (head, body) = served.answer(&format!("GET {address} HTTP/1.1"));
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{address}: {head}");
        assert!(head.contains("\r\nContent-Type: text/html; charset=utf-8\r\n"));
        assert!(head.contains(&format!("\r\nContent-Length: {}\r\n", body.len())));
        // Somebody who changes a rule wants to see it.
        assert!(head.contains("\r\nCache-Control: no-cache\r\n"));
        assert_eq!(body, fs::read(FOLDER.join(file)).unwrap(), "{address}");
    }
    let page = String::from_utf8(served.answer("GET / HTTP/1.1").1).unwrap();
    let page = Shown::page(&page);
    let styles = page.attribute("link[rel=stylesheet]", "href").unwrap();
    let (head, body) = served.answer(&format!("GET /{styles} HTTP/1.1"));
    assert!(head.contains("\r\nContent-Type: text/css; charset=utf-8\r\n"));
    assert_eq!(body, fs::read(FOLDER.join(styles)).unwrap());
}

#[test]
fn nothing_works_in_the_gallery_that_would_not_work_in_an_app() {
    let (head, _) = Served::start().answer("GET / HTTP/1.1");
    let policy = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Security-Policy: "))
        .unwrap();
    assert!(policy.starts_with("default-src 'none';"), "{policy}");
    assert!(
        !policy.contains("unsafe") && !policy.contains("script-src"),
        "{policy}"
    );
}

#[test]
fn what_is_not_there_is_not_found_and_nothing_is_changed() {
    let served = Served::start();
    for address in [
        "/forms-checkbox--unknown.html",
        "/../Cargo.toml",
        "//etc/hosts",
    ] {
        let (head, _) = served.answer(&format!("GET {address} HTTP/1.1"));
        assert!(
            head.starts_with("HTTP/1.1 404 Not Found\r\n"),
            "{address}: {head}"
        );
    }
    for request in ["POST / HTTP/1.1", ""] {
        let (head, _) = served.answer(request);
        assert!(
            head.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"),
            "{head}"
        );
    }
}

#[test]
fn a_connection_that_says_nothing_keeps_nobody_waiting() {
    // Browsers open them ahead of time.
    let served = Served::start();
    let silent = TcpStream::connect(&served.address).unwrap();
    let (head, _) = served.answer("GET / HTTP/1.1");
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
    drop(silent);
}

#[test]
fn whoever_starts_it_wrongly_is_told_how() {
    for arguments in [
        &["--help"][..],
        &["--write"],
        &["--write", "here", "there"],
        &["a", "b"],
    ] {
        let done = run(arguments);
        assert_eq!(done.status.code(), Some(2), "{arguments:?}");
        let said = String::from_utf8(done.stderr).unwrap();
        assert_eq!(said, "openrunic-gallery [ADDRESS | --write FOLDER]\n");
    }
}

#[test]
fn what_goes_wrong_is_said() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let in_a_file = file.join("gallery");
    for arguments in [&[&*address][..], &["--write", in_a_file.to_str().unwrap()]] {
        let done = run(arguments);
        assert_eq!(done.status.code(), Some(1), "{arguments:?}");
        let said = String::from_utf8(done.stderr).unwrap();
        assert!(said.starts_with("The gallery cannot be shown: "), "{said}");
    }
}

#[test]
fn an_answer_arrives_whole_however_much_the_browser_says() {
    // It says with every request what other programs on this machine have asked it to keep.
    let served = Served::start();
    let mut stream = TcpStream::connect(&served.address).unwrap();
    let cookie = format!("Cookie: kept={}\r\n", "x".repeat(12_000));
    for part in ["GET / HTTP/1.1\r\n", &cookie, "Accept: text/html\r\n\r\n"] {
        stream.write_all(part.as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(100));
    }
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 200 OK\r\n"));
    assert!(answer.ends_with(&fs::read(FOLDER.join("index.html")).unwrap()));
}

#[test]
fn many_can_look_at_once() {
    let served = Served::start();
    thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                let (head, _) = served.answer("GET / HTTP/1.1");
                assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
            });
        }
    });
}
