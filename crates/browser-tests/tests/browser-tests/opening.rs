//! Opening pages, as somebody with a device, a language and a session.

use crate::support::{hasty, on, on_server, on_with, page, site, why, with_browser};
use openrunic_browser_tests::{
    Answer, Failure, Find, Page, Request, Situation, StandIn, button, exactly, link, matching,
    selector, text,
};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn a_page_is_opened_by_its_path_or_by_its_whole_address() {
    let one = site(&[
        ("/", "<h1>One</h1><h2 id=x>X</h2>"),
        ("/two", "<h1>Two</h1>"),
    ]);
    let other = site(&[("/", "<h1>Other</h1>")]);
    on_server(&one, Situation::default(), |page| {
        for (path, title) in [
            ("/two", "Two"),
            (&other.address(), "Other"),
            ("/", "One"),
            // This one is there already, and nothing is loaded.
            ("/#x", "One"),
        ] {
            page.open(path).unwrap();
            assert_eq!(page.text_of(&selector("h1")).unwrap(), title);
        }
        assert_eq!(page.address().unwrap(), format!("{}/#x", one.address()));
        assert_eq!(
            page.steps()[..2],
            ["open /two", "read innerText of h1"].map(str::to_owned)
        );
    });
}

#[test]
fn a_page_is_there_once_everything_it_loads_is() {
    let server = StandIn::start(|request| match request.address.as_str() {
        "/" => {
            page("<script src=/slow.js></script><p id=p></p><script>p.textContent=slow</script>")
        }
        _ => {
            thread::sleep(Duration::from_millis(300));
            Answer::Gives {
                status: 200,
                kind: "text/javascript".to_owned(),
                body: "slow='It came'".to_owned(),
            }
        }
    });
    on_server(&server.unwrap(), Situation::default(), |page| {
        page.open("/").unwrap();
        assert_eq!(page.count(&text("It came")).unwrap(), 1);
    });
}

/// A page with this markup that leads to one about drugs. That one has this before it names a stylesheet that takes its time.
fn before_a_slow_one(markup: &'static str, first: &'static str) -> StandIn {
    let slowly = |kind: &str, body: &str| {
        thread::sleep(Duration::from_millis(500));
        Answer::Gives {
            status: 200,
            kind: kind.to_owned(),
            body: body.to_owned(),
        }
    };
    let answer = move |request: &Request| match request.address.as_str() {
        "/" => page(markup),
        "/drugs" => page(&format!(
            "{first}<link rel=stylesheet href=/slow.css><p>Ibuprofen</p><p hidden>Old</p>"
        )),
        "/slow.js" => slowly("text/javascript", ""),
        _ => slowly("text/css", "p{width:2000px}[hidden]{display:block}"),
    };
    StandIn::start(answer).unwrap()
}

#[test]
fn nothing_of_a_page_is_there_before_its_stylesheet_has_come() {
    let looks: [fn(&mut Page<'_>) -> bool; 3] = [
        |page| page.area_of(&selector("p").first()).unwrap().width == 2000.0,
        |page| page.words().unwrap().ends_with("Ibuprofen Old"),
        |page| page.count(&selector("p[hidden]")).unwrap() == 1,
    ];
    // While a page waits for a program it has not come to its stylesheet yet.
    for first in ["", "<p>Soon</p><script src=/slow.js></script>"] {
        for looks_right in looks {
            let server = before_a_slow_one("<a href=/drugs>Drugs</a>", first);
            on_server(&server, Situation::default(), |page| {
                page.open("/").unwrap();
                // Whoever presses something does not wait until what it leads to has loaded.
                page.press(&link("Drugs")).unwrap();
                page.arrives_at("/drugs").unwrap();
                assert!(looks_right(page), "{:?}", page.steps());
            });
        }
    }
}

#[test]
fn a_page_that_leaves_while_it_is_looked_at_does_not_speak_for_the_next_one() {
    // It leaves when it is asked whether it is drawn, and answers once the next page is on its way.
    let markup = "<script>document.querySelectorAll=()=>{location='/drugs';\
        for(const end=Date.now()+300;Date.now()<end;);return []}</script>";
    on_server(
        &before_a_slow_one(markup, ""),
        Situation::default(),
        |page| {
            page.open("/").unwrap();
            let drug = page.area_of(&selector("p").first()).unwrap();
            assert_eq!(drug.width, 2000.0);
        },
    );
}

#[test]
fn a_page_that_cannot_be_opened_is_a_failure() {
    let nobody = StandIn::start(|_| Answer::BreaksOff).unwrap().address();
    let at_nobody = Situation {
        address: nobody.clone(),
        ..Situation::default()
    };
    with_browser(|browser| {
        let mut page = browser.open(&at_nobody).unwrap();
        assert_eq!(
            why(page.open("/schedule")),
            format!("{nobody}/schedule could not be opened: net::ERR_CONNECTION_REFUSED")
        );
    });
}

#[test]
fn a_page_that_never_finishes_loading_is_a_failure() {
    let server = StandIn::start(|request| match request.address.as_str() {
        "/" => page("<img src=/never.png>"),
        _ => {
            thread::sleep(Duration::from_secs(5));
            Answer::BreaksOff
        }
    })
    .unwrap();
    let with_a_second = Situation {
        limit: Duration::from_secs(1),
        ..Situation::default()
    };
    on_server(&server, with_a_second, |page| {
        let address = server.address();
        assert_eq!(
            why(page.open("/")),
            format!(
                "{address}/ had not finished loading when the time was over (all of it may take 1s)"
            )
        );
        assert_eq!(
            why(page.sees(&button("Book"))),
            "see button \"Book\": there is none. There is no button at all (all of it may take 1s)"
        );
    });
}

#[test]
fn it_is_waited_for_an_address() {
    let there = site(&[("/", "<a href=/two>On</a>"), ("/two", "<h1>Two</h1>")]);
    on_server(&there, hasty(), |page| {
        page.open("/").unwrap();
        let address = there.address();
        assert_eq!(
            why(page.arrives_at(matching("/two$"))),
            format!("arrive at //two$/: it is at {address}/")
        );
        page.press(&link("On")).unwrap();
        page.wait_until("have gone on", |page| Ok(page.address()?.ends_with("/two")))
            .unwrap();
        page.arrives_at(exactly(format!("{address}/two"))).unwrap();
    });
}

#[test]
fn a_page_knows_who_looks_at_it_and_on_what() {
    let server = StandIn::start(|request| {
        let told = ["accept-language", "cookie", "user-agent"]
            .map(|name| request.header(name).unwrap_or("nothing").to_owned());
        page(&format!("<p>{}</p>", told.join(" | ")))
    })
    .unwrap();
    let somebody = Situation {
        size: (375, 812),
        reduced_motion: true,
        language: "es-ES,es".to_owned(),
        cookies: vec![("session".to_owned(), "a.{\"b\":\"c\"}".to_owned())],
        ..Situation::default()
    };
    on_server(&server, somebody, |page| {
        page.open("/").unwrap();
        let told = page.text_of(&selector("p")).unwrap();
        assert!(
            told.starts_with("es-ES,es;q=0.9 | session=a.{\"b\":\"c\"} | Mozilla/5.0"),
            "{told}"
        );
        assert!(!told.contains("Headless"), "{told}");
        let known = page.evaluate(
            "[innerWidth,innerHeight,devicePixelRatio,navigator.language,\
             matchMedia('(prefers-reduced-motion)').matches,document.cookie,\
             new Intl.NumberFormat().format(1.5),matchMedia('(hover)').matches]",
        );
        // The session is for the server alone, and no script sees it.
        let wanted = json!([375, 812, 1, "es-ES", true, "", "1,5", true]);
        assert_eq!(known.unwrap(), wanted);
    });
    // The next page knows nothing of the one before.
    on_server(&server, Situation::default(), |page| {
        page.open("/").unwrap();
        page.says(&selector("p"), "en-US | nothing | ").unwrap();
        let known = page.evaluate(
            "[innerWidth,matchMedia('(prefers-reduced-motion)').matches,document.cookie]",
        );
        assert_eq!(known.unwrap(), json!([1280, false, ""]));
    });
}

#[test]
fn a_page_can_be_asked_what_nothing_else_tells() {
    on("<script>one=1</script>", |page| {
        assert_eq!(page.evaluate("one+1").unwrap(), 2);
        let later = "new Promise(done=>setTimeout(()=>done('later'),50))";
        assert_eq!(page.evaluate(later).unwrap(), "later");
        let why = why(page.evaluate("two"));
        assert!(
            why.starts_with("a script failed: ReferenceError: two is not defined"),
            "{why}"
        );
        // The browser is given the command as it is, and says what it does not understand.
        let failure = page.command("Page.noSuchThing", json!({})).unwrap_err();
        let Failure::CouldNotRun(why) = failure else {
            panic!("it is not the page's fault");
        };
        assert!(
            why.starts_with("the browser refused Page.noSuchThing: "),
            "{why}"
        );
    });
}

#[test]
fn a_picture_shows_the_window() {
    let small = Situation {
        size: (300, 200),
        ..Situation::default()
    };
    on_with("<body style='background:#a8431f'>", small, |page| {
        let picture = page.picture().unwrap();
        assert_eq!(picture[..8], *b"\x89PNG\r\n\x1a\n");
        // The width and the height are written at the start of the file.
        assert_eq!(picture[16..24], [0, 0, 1, 44, 0, 0, 0, 200]);
    });
}

#[test]
fn a_page_that_crashes_fails_at_once() {
    on("<p>x</p>", |page| {
        let failure = page.command("Page.crash", json!({})).unwrap_err();
        assert_eq!(failure, Failure::Found("the page crashed".to_owned()));
        // So does whatever is asked of it afterwards.
        let asked = Instant::now();
        assert_eq!(page.address(), Err(failure));
        assert!(asked.elapsed() < Duration::from_secs(10));
    });
}

#[test]
fn nothing_can_be_done_with_a_page_that_has_crashed() {
    type Act = fn(&mut Page<'_>, &Find) -> Result<(), Failure>;
    let acts: [Act; 30] = [
        |page, it| page.press(it),
        |page, it| page.focus(it),
        |page, _| page.press_key("Enter"),
        |page, _| page.type_text("a"),
        |page, it| page.fill(it, "a"),
        |page, it| page.choose(it, "a"),
        |page, it| page.choose_at(it, 0).map(drop),
        |page, it| page.upload(it, Path::new("a")),
        |page, it| page.scroll(it, 0.0, 1.0),
        |page, it| page.replace(it, "a"),
        |page, it| page.set_width(it, 1),
        |page, it| page.sees(it),
        |page, it| page.does_not_see(it),
        |page, it| page.count(it).map(drop),
        |page, it| page.says(it, "a".to_owned()),
        |page, it| page.sees_enabled(it),
        |page, it| page.sees_disabled(it),
        |page, it| page.name_of(it).map(drop),
        |page, it| page.text_of(it).map(drop),
        |page, it| page.property_of(it, "id").map(drop),
        |page, it| page.attribute_of(it, "id").map(drop),
        |page, it| page.style_of(it, "width").map(drop),
        |page, it| page.area_of(it).map(drop),
        |page, it| page.boxes_of(it).map(drop),
        |page, _| page.words().map(drop),
        |page, _| page.open("/"),
        |page, _| page.arrives_at("/"),
        |page, _| page.evaluate("1").map(drop),
        |page, _| page.belongs_to("http://127.0.0.1", Vec::new()),
        |page, _| page.picture().map(drop),
    ];
    on("<button>Save</button>", |page| {
        page.command("Page.crash", json!({})).unwrap_err();
        page.prepare("/a", Answer::BreaksOff).unwrap_err();
        for it in [button("Save"), selector("button")] {
            for (at, act) in acts.iter().enumerate() {
                let asked = Instant::now();
                let went = act(page, &it);
                assert!(
                    matches!(&went, Err(why) if why.to_string().contains("the page crashed")),
                    "{at}: {went:?}"
                );
                assert!(asked.elapsed() < Duration::from_secs(5), "{at}");
            }
        }
    });
}

#[test]
fn somebody_else_sits_down_with_a_session_of_their_own() {
    let says_who = |request: &Request| {
        let who = request.header("cookie").unwrap_or("nobody").to_owned();
        page(&format!("<p>{who}</p>"))
    };
    let (one, other) = (
        StandIn::start(says_who).unwrap(),
        StandIn::start(says_who).unwrap(),
    );
    let session = |who: &str| vec![("session".to_owned(), who.to_owned())];
    on_server(&one, Situation::default(), |page| {
        page.open("/").unwrap();
        assert_eq!(page.text_of(&selector("p")).unwrap(), "nobody");
        page.belongs_to(&one.address(), session("Testina")).unwrap();
        page.open("/").unwrap();
        assert_eq!(page.text_of(&selector("p")).unwrap(), "session=Testina");
        // Nothing of whoever sat there before is left, also when they had more in their pockets.
        page.evaluate("document.cookie='left=behind'").unwrap();
        page.belongs_to(&other.address(), session("Exampla"))
            .unwrap();
        page.open("/").unwrap();
        assert_eq!(page.text_of(&selector("p")).unwrap(), "session=Exampla");
        assert!(page.address().unwrap().starts_with(&other.address()));
    });
}

#[test]
fn what_a_page_needs_is_there_until_it_is_closed() {
    let (site, needed) = (site(&[("/", "<h1>One</h1>")]), Arc::new("a server"));
    on_server(&site, Situation::default(), |page| {
        page.needs(Arc::clone(&needed));
        page.open("/").unwrap();
        assert_eq!(Arc::strong_count(&needed), 2);
    });
    assert_eq!(Arc::strong_count(&needed), 1);
}
