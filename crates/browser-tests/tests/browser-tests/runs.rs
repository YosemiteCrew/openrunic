//! The program that runs the tests of the apps, from outside: what it says, and what its exit code is.

use crate::support::{folder, page, rules, without_browser};
use openrunic_browser_tests::{Answer, Request, StandIn};
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};

/// The program, told to look for these words in the names of its tests.
fn program(words: &[&str]) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_openrunic-browser-tests"));
    program.args(words);
    for setting in [
        "CI",
        "OPENRUNIC_E2E_BASE_URL",
        "OPENRUNIC_E2E_GALLERY_URL",
        "OPENRUNIC_E2E_SIGN_IN",
        "OPENRUNIC_PORTAL_E2E_API_PORT",
        "OPENRUNIC_PORTAL_E2E_BASE_URL",
    ] {
        program.env_remove(setting);
    }
    program
}

fn printed(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_run_without_a_browser_is_no_pass() {
    let run = program(&[])
        .env("OPENRUNIC_E2E_BROWSER", "/no/such/browser")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    let said = printed(&run);
    assert!(
        said.contains("could not run: there is no browser."),
        "{said}"
    );
    // Nobody has looked anywhere else.
    assert!(said.contains("Looked for /no/such/browser\n"), "{said}");
}

#[test]
fn a_run_that_cannot_fetch_the_accessibility_rules_is_no_pass() {
    // Nobody answers at this address, so nothing gets out.
    let run = program(&["components"])
        .env("CARGO_TARGET_DIR", folder("offline"))
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    let said = printed(&run);
    assert!(
        said.contains("could not run: the accessibility rules cannot be had: curl"),
        "{said}"
    );
}

/// A gallery with a page for each of these examples.
fn gallery(examples: &'static [(&str, &str)]) -> StandIn {
    StandIn::start(move |request: &Request| {
        let links = examples.iter().enumerate();
        let links = links.map(|(at, (name, _))| format!("<li><a href=/{at}>{name}</a>"));
        let index = format!(
            "<h1>Gallery</h1><a href=/>Top</a><ul>{}</ul>",
            links.collect::<String>()
        );
        let at = request.address.trim_start_matches('/').parse::<usize>();
        match at.ok().and_then(|at| examples.get(at)) {
            Some((_, markup)) => page(markup),
            None if request.address == "/" => page(&index),
            None => Answer::json(404, &"nothing here".into()),
        }
    })
    .unwrap()
}

/// A folder for the results of one test, with the rules in it so that they need not be fetched again.
fn target(name: &str) -> PathBuf {
    let target = folder(name);
    let (_, rules) = rules();
    fs::create_dir(target.join("accessibility-rules")).unwrap();
    for package in fs::read_dir(rules).unwrap().flatten() {
        let place = target.join("accessibility-rules").join(package.file_name());
        fs::copy(package.path(), place).unwrap();
    }
    target
}

/// Runs what has this word in its name with these settings: the exit code, and what was printed.
fn run(name: &str, word: &str, settings: &[(&str, &str)]) -> (Option<i32>, String) {
    let target = target(name);
    let mut run = program(&[word]);
    run.envs(settings.iter().copied())
        .env("CARGO_TARGET_DIR", &target);
    let run = without_browser(|| run.output().unwrap());
    (run.status.code(), printed(&run))
}

fn look_at(gallery: &str, name: &str) -> (Option<i32>, String) {
    run(
        name,
        "components",
        &[("OPENRUNIC_E2E_GALLERY_URL", gallery)],
    )
}

/// Nothing has to run for it, so it can be looked at the way it was written.
#[test]
fn a_gallery_may_be_a_folder_with_files_in_it() {
    let folder = folder("files");
    let page = |markup: &str| {
        let head = "<title>A page</title><link rel=stylesheet href=gallery.css>";
        format!("<!doctype html><html lang=en>{head}{markup}")
    };
    let list = page("<h1>Gallery</h1><a href=button.html>Button: Primary</a>");
    fs::write(folder.join("index.html"), list).unwrap();
    fs::write(folder.join("button.html"), page("<button>Book</button>")).unwrap();
    fs::write(
        folder.join("gallery.css"),
        "button{color:#999;background:#fff}",
    )
    .unwrap();
    let address = format!("file://{}/index.html", folder.display());
    let (code, said) = look_at(&address, "gallery-of-files");
    assert_eq!(code, Some(1), "{said}");
    // The stylesheet counts, and reading it is no mistake of the page.
    assert!(said.contains("rule color-contrast (1 elements)"), "{said}");
    assert!(!said.contains("the browser reports an error"), "{said}");
}

#[test]
fn every_component_a_gallery_lists_is_looked_at() {
    let gallery = gallery(&[
        ("Button: Primary", "<button>Book</button>"),
        (
            "Card: No overflow on a long title",
            "<div data-testid=overflow-wrapper><h3 class=or-card__title>Fits</h3></div>",
        ),
    ]);
    let (code, said) = look_at(&gallery.address(), "good-gallery");
    assert_eq!(code, Some(0), "{said}");
    assert!(
        said.contains("4 tests in 2 projects and 1 suites"),
        "{said}"
    );
}

#[test]
fn a_component_somebody_cannot_use_fails_the_run() {
    let gallery = gallery(&[
        (
            "Button: Pale",
            "<button style='color:#999;background:#fff'>Book</button>",
        ),
        (
            "Input: Switched off",
            "<label class=or-input--disabled><span style='color:#999;background:#fff'>Off</span>
             <input disabled></label>",
        ),
        (
            "Card: With a long title",
            "<h3 class=or-card__title style='width:99px;overflow:hidden'>Muchtoolongforthat</h3>",
        ),
        ("Badge: Not there", ""),
        (
            "Card: No overflow, and nothing in a narrow place",
            "<h3 class=or-card__title>Fits</h3>",
        ),
    ]);
    let (code, said) = look_at(&gallery.address(), "bad-gallery");
    assert_eq!(code, Some(1), "{said}");
    for (name, why) in [
        ("Button: Pale", "rule color-contrast (1 elements)"),
        ("Card: With a long title", "h3.or-card__title is "),
        ("Badge: Not there", "see the example: "),
        (
            "Card: No overflow, and nothing in a narrow place",
            "inside [data-testid=overflow-wrapper]: there is none.",
        ),
    ] {
        for project in ["desktop-1440", "phone-375"] {
            let failed = format!("FAILED {project} components: {name}: everybody can use it\n");
            let (_, rest) = said.split_once(&failed).expect(&said);
            let rest = rest.split("FAILED").next().unwrap();
            assert!(rest.contains(why), "{name}: {rest}");
        }
    }
    assert!(said.contains("8 of 10 tests failed."), "{said}");
}

#[test]
fn a_gallery_without_examples_is_no_pass() {
    let (code, said) = look_at(&gallery(&[]).address(), "empty-gallery");
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("lists no component"), "{said}");
}

/// The screens a day is walked on, and their titles.
const SCREENS: [(&str, &str); 11] = [
    ("/schedule", "Schedule"),
    ("/schedule/flow-board", "Flow Board"),
    (
        "/patients/0192f1a0-0000-7000-8000-00000000p001",
        "Tess Patientsson",
    ),
    (
        "/encounters/0192f1a0-0000-7000-8000-00000000e001",
        "Visit note",
    ),
    ("/orders/new", "New order"),
    ("/results", "Results"),
    ("/billing/charges", "Fee sheet"),
    ("/billing/claims", "Claim workbench"),
    ("/billing/remittance", "Remittance"),
    ("/billing/payments", "Payments"),
    ("/admin/audit", "Audit trail"),
];

/// An app that lets nobody in who has not signed in on its page, whatever else they bring. In place of
/// some of its screens it shows other pages, and has no fault to find with that.
fn app(instead: &'static [(&str, &str)]) -> StandIn {
    StandIn::start(|request: &Request| {
        let door = "<button onclick=\"document.cookie='or_session=given at the door';\
            location='/schedule'\">Adaeze Okafor, MD (clinician)</button>";
        let cookies = request.header("cookie").unwrap_or_default();
        let asked = |(address, _): &&(&str, &str)| *address == request.address;
        let screen = SCREENS.iter().find(asked);
        match (request.address.as_str(), instead.iter().find(asked)) {
            ("/sign-in", _) => page(door),
            _ if cookies != "or_session=given at the door" => {
                Answer::json(401, &"sign in first".into())
            }
            (_, Some((_, markup))) => page(markup),
            _ => match screen {
                Some((_, title)) => page(&format!("<h1>{title}</h1>")),
                None => Answer::json(404, &"nothing here".into()),
            },
        }
    })
    .unwrap()
}

fn walk(app: &StandIn, name: &str, sign_in: Option<&str>) -> (Option<i32>, String) {
    let address = app.address();
    let mut settings = vec![("OPENRUNIC_E2E_BASE_URL", address.as_str())];
    settings.extend(sign_in.map(|how| ("OPENRUNIC_E2E_SIGN_IN", how)));
    run(name, "required-routes", &settings)
}

/// An app may seal its sessions in a way only it knows, and is tested all the same.
#[test]
fn whoever_signs_in_on_the_page_is_let_in_everywhere() {
    let app = app(&[]);
    let (code, said) = walk(&app, "door", Some("page"));
    assert_eq!(code, Some(0), "{said}");
    let asked = app.asked();
    for (screen, _) in SCREENS {
        assert!(asked.iter().any(|one| one.address == screen), "{screen}");
    }
    // The session that is sealed here means nothing to this app.
    let (code, said) = walk(&app, "no-door", None);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("\n\nit answers 401\n"), "{said}");
    assert!(said.contains("11 of 11 tests failed."), "{said}");
}

/// An app can give any page with the answer that everything is well, also one on which there is nothing
/// or something else.
#[test]
fn a_page_in_the_place_of_a_screen_is_not_that_screen() {
    let app = app(&[
        ("/results", ""),
        ("/orders/new", "<h1>Something went wrong</h1>"),
        (
            "/billing/claims",
            "<h1>Claim workbench</h1><script>history.replaceState(null,'','/billing')</script>",
        ),
        ("/admin/audit", "<h1 aria-hidden=true>Audit trail</h1>"),
    ]);
    let (code, said) = walk(&app, "other-pages", Some("page"));
    assert_eq!(code, Some(1), "{said}");
    for why in [
        "Results is at /results\n\nsee exactly \"Results\" in h1: there is none.",
        "New order is at /orders/new\n\nsee exactly \"New order\" in h1: it says: Something went wrong",
        "Claim workbench is at /billing/claims\n\nit leads to ",
        "Audit trail is at /admin/audit\n\nsee the first heading exactly \"Audit trail\": there is none.",
    ] {
        let failed = format!("FAILED desktop-1440 required-routes: {why}");
        assert!(said.contains(&failed), "{failed}: {said}");
    }
    assert!(said.contains("4 of 11 tests failed."), "{said}");
}

/// Nobody finds fault with a page that is still empty.
#[test]
fn a_screen_is_checked_once_it_is_there() {
    let app = app(&[(
        "/schedule",
        "<main></main><script>setTimeout(()=>document.querySelector('main').innerHTML=
            '<h1>Schedule</h1><img src=data:,>',1000)</script>",
    )]);
    let address = app.address();
    let settings = [
        ("OPENRUNIC_E2E_BASE_URL", address.as_str()),
        ("OPENRUNIC_E2E_SIGN_IN", "page"),
    ];
    let act = "desktop-1440 clinical-day: the front desk books";
    let (code, said) = run("late", act, &settings);
    assert_eq!(code, Some(1), "{said}");
    let broke = format!(
        "THE DAY BROKE AT: 1. Book an appointment\n\n  screen   {address}/schedule\n  \
         heading  Schedule\n\npress button \"Find available\": there is none."
    );
    assert!(said.contains(&broke), "{said}");
    assert!(said.contains("rule image-alt (1 elements)"), "{said}");
}

#[test]
fn a_way_to_sign_in_that_there_is_not_is_no_pass() {
    let (code, said) = walk(&app(&[]), "window", Some("window"));
    assert_eq!(code, Some(2), "{said}");
    let why = "could not run: OPENRUNIC_E2E_SIGN_IN is window, and page is all it can be";
    assert!(said.contains(why), "{said}");
}

/// A portal that runs already was told whom to ask before there was a test that answers. Whether its API can
/// be used at all is a question it asks for nobody in particular.
#[test]
fn a_portal_that_runs_already_is_answered_where_it_asks() {
    let api = {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        free.local_addr().unwrap().port()
    };
    let ask = move |path: &str, who: &str| {
        let answer = Command::new("curl")
            .args(["--disable", "--silent", "--fail", "--noproxy", "*"])
            .args(["--header", who, &format!("http://127.0.0.1:{api}{path}")])
            .output()
            .unwrap();
        String::from_utf8(answer.stdout).unwrap()
    };
    let portal = StandIn::start(move |request: &Request| match request.address.as_str() {
        "/sign-in" => page(
            "<label>Access token <input id=token></label><button onclick=\"\
             document.cookie='or_portal_session='+token.value;location='/'\">Sign in</button>",
        ),
        "/messages" if ask("/readyz", "accept: */*").is_empty() => {
            page("<h1>The API cannot be used</h1>")
        }
        "/messages" => {
            let session = request.header("cookie").unwrap_or_default();
            let who = session.replace("or_portal_session=", "authorization: Bearer ");
            let messages = ask("/bff/v0/portal/messages", &who);
            page(&format!("<h1>Messages</h1><p>{messages}</p>"))
        }
        _ => page("<h1>Home</h1>"),
    })
    .unwrap();
    let (address, api) = (portal.address(), api.to_string());
    let settings = [
        ("OPENRUNIC_PORTAL_E2E_BASE_URL", address.as_str()),
        ("OPENRUNIC_PORTAL_E2E_API_PORT", api.as_str()),
        ("OPENRUNIC_E2E_SIGN_IN", "page"),
    ];
    let (code, said) = run("its-own-portal", "a private page opens", &settings);
    assert_eq!(code, Some(0), "{said}");
}

/// Nothing can be said about pages that nobody has seen.
#[test]
fn a_run_on_something_that_is_not_there_is_no_finding() {
    let nobody = StandIn::start(|_| Answer::BreaksOff).unwrap().address();
    for (word, setting, why) in [
        (
            "required-routes",
            "OPENRUNIC_E2E_BASE_URL",
            "nothing answers at",
        ),
        (
            "portal",
            "OPENRUNIC_PORTAL_E2E_BASE_URL",
            "nothing answers at",
        ),
        (
            "components",
            "OPENRUNIC_E2E_GALLERY_URL",
            "could not be opened",
        ),
    ] {
        let (code, said) = run("nobody", word, &[(setting, &nobody)]);
        assert_eq!(code, Some(2), "{said}");
        assert!(
            said.contains("could not run: ") && said.contains(why),
            "{said}"
        );
    }
}

/// A page breaks no number by itself, and what stands within a line has no height. So without the rules it
/// is about, a test could find every number whole.
#[test]
fn a_portal_without_its_rules_for_numbers_is_noticed() {
    for (rules, test, why) in [
        ("", "a figure stays", "so this says nothing"),
        (
            "<style>main{overflow-wrap:anywhere}</style>",
            "an amount of money",
            "the clientHeight of .portal-money__figure is 0",
        ),
    ] {
        let markup = format!("{rules}<h1>Home</h1><main>Nothing yet</main>");
        let portal = StandIn::start(move |_| page(&markup)).unwrap();
        let address = portal.address();
        let settings = [("OPENRUNIC_PORTAL_E2E_BASE_URL", address.as_str())];
        let (code, said) = run("no-rules", test, &settings);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains(why), "{said}");
    }
}
