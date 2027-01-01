use std::sync::atomic::{AtomicBool, Ordering};

use openrunic_browser_tests::{Failure, Page, button, field, heading, link, selector, text};

use crate::dictation::DEVICE;
use crate::reading_aloud::DEVICE as VOICE;
use crate::support::{
    Answer, Gate, Request, Server, has_focus, holds, is_loaded_anew, look_away, on, on_with, wait,
};

/// A clock on the wall that a test can put forward.
const CLOCK: &str = "const now = Date.now; window.later = 0; Date.now = () => now() + later;";

const SIGNED_IN: &str = r#"
    <form id="idle" method="post" action="/sign-out" data-idle="900" data-present="/session" data-who="user-1" hidden>
        <input type="hidden" name="reason" value="idle"><input type="hidden" name="who" value="user-1"></form>
    <div id="connection" role="alert" data-connection="/health">
        <template data-state="degraded"><p>The server cannot work.</p></template></div>
    <h1>Testina Patientsson</h1><a href="/public">About us</a>
    <label for="note">Note</label><input id="note">
    <p id="fill" class="tall"></p>"#;

fn chart() -> Answer {
    Answer::page("Testina Patientsson", SIGNED_IN)
}

fn signed_out() -> Answer {
    Answer::page("Sign in", "<h1>Sign in</h1>")
}

/// The way out that every page has.
const WAY_OUT: &str =
    r#"<form method="post" action="/sign-out" data-plain><button>Sign out</button></form>"#;

/// The microphone, for whoever would rather say it than write it.
const MICROPHONE: &str = r##"<div data-dictate="#note" hidden data-hint="It stays here.">
    <button type="button" data-part="start">Speak</button>
    <button type="button" data-part="stop" hidden>Stop</button></div>"##;

/// Lets so many seconds pass on the clock.
fn pass(page: &mut Page<'_>, seconds: u32) -> Result<(), Failure> {
    page.evaluate(&format!("later += {seconds} * 1000"))
        .map(drop)
}

#[test]
fn when_nobody_is_there_any_more_the_browser_signs_out() {
    let answer = |request: &Request| match request.path() {
        "/sign-out" => signed_out(),
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on_with(CLOCK, answer, |page, server| {
        pass(page, 800)?;
        look_away(page, false)?;
        page.sees(&heading("Testina Patientsson"))?;
        pass(page, 100)?;
        look_away(page, false)?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        let sent = server.asked("/sign-out");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body, "reason=idle&who=user-1");
        assert_eq!(sent[0].header("Sec-Fetch-Dest"), Some("document"));
        Ok(())
    });
}

/// A browser that takes for ever to sign out. The form is only noted here, because Chrome tells nobody
/// anything about a page while it waits for the one that comes in its place.
const SLOW_TO_LEAVE: &str =
    "HTMLFormElement.prototype.submit = function () { window.sent = this.id };";

#[test]
fn the_record_goes_at_once_and_nothing_that_was_on_its_way_brings_it_back() {
    const RECORD: &str = "<h1>Testina Patientsson</h1>";
    let late: [fn() -> Answer; 3] = [
        || Answer::page("Testina Patientsson", RECORD),
        // The server has new files. At any other time the browser loads such a page itself.
        || Answer::page_of_version(2, "Testina Patientsson", RECORD),
        // And it has a try of its own when nothing comes.
        Answer::silence,
    ];
    for late in late {
        let gate = Gate::default();
        let held = gate.clone();
        let answer = move |request: &Request| match request.path() {
            "/public" => late().held_back(&held),
            "/health" => Answer::text("fine"),
            _ => chart(),
        };
        on_with(
            &format!("{CLOCK}{SLOW_TO_LEAVE}"),
            answer,
            |page, server| {
                page.tolerates("ERR_EMPTY_RESPONSE")?;
                page.press(&link("About us"))?;
                page.wait_until("it is asked for", |_| {
                    Ok(!server.asked("/public").is_empty())
                })?;
                pass(page, 900)?;
                look_away(page, false)?;
                let is_dark = "isTheSame && sent === 'idle' && location.pathname === '/'
                && document.title + document.body.textContent.trim() === ''";
                assert_eq!(page.evaluate(is_dark)?, true);
                gate.open();
                wait(1000);
                assert_eq!(page.evaluate(is_dark)?, true);
                assert_eq!(server.asked("/public").len(), 1);
                Ok(())
            },
        );
    }
}

#[test]
fn nothing_listens_any_more_when_the_time_is_over() {
    let answer = |request: &Request| match request.path() {
        "/health" => Answer::text("fine"),
        "/session" => Answer::text("").with_status(204),
        _ => Answer::page("Chart", &format!("{SIGNED_IN}{MICROPHONE}")),
    };
    let script = format!("{CLOCK}{DEVICE}{SLOW_TO_LEAVE}");
    on_with(&script, answer, |page, _| {
        page.press(&button("Speak"))?;
        holds(page, "opened.length === 1 && opened[0].isOpen")?;
        pass(page, 900)?;
        look_away(page, false)?;
        holds(page, "sent === 'idle' && opened[0].isOpen === false")
    });
}

#[test]
fn a_key_that_comes_too_late_signs_out_and_writes_nothing() {
    let answer = |request: &Request| match request.path() {
        "/sign-out" => signed_out(),
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on_with(CLOCK, answer, |page, server| {
        page.press(&selector("#note"))?;
        pass(page, 900)?;
        page.press_key("a")?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/session").len(), 0);
        Ok(())
    });
}

#[test]
fn the_server_hears_at_most_once_a_minute_that_somebody_is_there() {
    let answer = |request: &Request| match request.path() {
        "/session" => Answer::text("").with_status(204),
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on_with(CLOCK, answer, |page, server| {
        page.press(&selector("#note"))?;
        page.type_text("a")?;
        pass(page, 60)?;
        // A table somebody bumps into moves the mouse.
        page.command(
            "Input.dispatchMouseEvent",
            serde_json::json!({ "type": "mouseMoved", "x": 400, "y": 300 }),
        )?;
        wait(300);
        assert_eq!(server.asked("/session").len(), 0);
        page.type_text("bc")?;
        page.wait_until(
            "the first sign",
            |_| Ok(server.asked("/session").len() == 1),
        )?;
        pass(page, 60)?;
        page.scroll(&selector("#fill"), 0.0, 50.0)?;
        page.wait_until("the second sign", |_| {
            Ok(server.asked("/session").len() == 2)
        })?;
        // It counts from there: a quarter of an hour after the first key nobody has to sign in.
        pass(page, 840)?;
        look_away(page, false)?;
        page.sees(&heading("Testina Patientsson"))?;
        let sign = &server.asked("/session")[0];
        assert_eq!(
            (sign.method.as_str(), sign.body.as_str()),
            ("POST", "who=user-1")
        );
        assert_eq!(sign.header("X-Openrunic-Unasked"), None);
        holds(page, "document.getElementById('note').value === 'abc'")
    });
}

#[test]
fn a_board_that_renews_itself_is_no_sign_of_somebody() {
    let answer = |request: &Request| match request.path() {
        "/sign-out" => signed_out(),
        "/health" => Answer::text("fine"),
        _ => Answer::page(
            "Board",
            r#"<form id="idle" method="post" action="/sign-out" data-idle="4" hidden></form>
               <h1>Board</h1><section id="board" data-every="1">Four rooms</section>"#,
        ),
    };
    on(answer, |page, server| {
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        assert!(server.asked("/").len() > 2);
        Ok(())
    });
}

#[test]
fn a_page_without_the_form_waits_for_ever() {
    let answer = |request: &Request| match request.path() {
        "/public" => Answer::page("About us", r#"<h1>About us</h1><input id="search">"#),
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on_with(CLOCK, answer, |page, server| {
        page.press(&link("About us"))?;
        page.sees(&heading("About us"))?;
        pass(page, 5000)?;
        look_away(page, false)?;
        page.press(&selector("#search"))?;
        page.type_text("a")?;
        wait(200);
        page.sees(&heading("About us"))?;
        holds(page, "document.getElementById('search').value === 'a'")?;
        assert_eq!(server.asked("/session").len(), 0);
        assert_eq!(server.asked("/sign-out").len(), 0);
        Ok(())
    });
}

/// The server says that nobody is signed in, that it is somebody else, or where to sign in.
#[test]
fn a_session_that_was_ended_elsewhere_leads_to_the_page_the_server_has_for_that() {
    for says in [Some(401), Some(409), None] {
        let is_over = AtomicBool::new(false);
        let answer = move |request: &Request| match request.path() {
            "/session" => {
                is_over.store(true, Ordering::Relaxed);
                let elsewhere = || Answer::leads_to("/sign-in");
                says.map_or_else(elsewhere, |status| Answer::text("").with_status(status))
            }
            "/health" => Answer::text("fine"),
            "/sign-in" => signed_out(),
            _ if is_over.load(Ordering::Relaxed) => Answer::leads_to("/sign-in"),
            _ => chart(),
        };
        on_with(CLOCK, answer, |page, _| {
            for problem in ["401", "409"] {
                page.tolerates(problem)?;
            }
            page.press(&selector("#note"))?;
            pass(page, 60)?;
            page.type_text("a")?;
            is_loaded_anew(page)?;
            page.sees(&heading("Sign in"))
        });
    }
}

/// How somebody comes back to a page.
type WayBack = fn(&mut Page<'_>) -> Result<(), Failure>;

/// They choose its tab, or its window, which was beside another one all the time.
const WAYS_BACK: [WayBack; 2] = [
    |page| look_away(page, true).and_then(|()| look_away(page, false)),
    |page| page.evaluate("dispatchEvent(new Event('focus'))").map(drop),
];

#[test]
fn a_record_goes_when_somebody_comes_back_to_it_and_the_session_has_ended() {
    let broken: WayBack = |page| {
        // The rest of the program has given up.
        page.evaluate("dispatchEvent(new ErrorEvent('error'))")?;
        look_away(page, false)
    };
    for comes_back in WAYS_BACK.into_iter().chain([broken]) {
        let has_ended = AtomicBool::new(false);
        let answer = move |request: &Request| match request.path() {
            "/session" => Answer::text("").with_status(401),
            "/health" => Answer::text("fine"),
            "/sign-in" => signed_out(),
            _ if has_ended.swap(true, Ordering::Relaxed) => Answer::leads_to("/sign-in"),
            _ => chart(),
        };
        on_with(CLOCK, answer, |page, server| {
            page.tolerates("401")?;
            pass(page, 120)?;
            comes_back(page)?;
            is_loaded_anew(page)?;
            page.sees(&heading("Sign in"))?;
            let asked = server.asked("/session");
            assert_eq!(asked.len(), 1);
            assert_eq!(
                (asked[0].method.as_str(), asked[0].body.as_str()),
                ("POST", "who=user-1")
            );
            assert_eq!(asked[0].header("X-Openrunic-Unasked"), Some("1"));
            Ok(())
        });
    }
}

#[test]
fn a_record_goes_for_somebody_who_was_only_away_for_a_moment_to_sign_out() {
    for comes_back in WAYS_BACK {
        let has_ended = AtomicBool::new(false);
        let answer = move |request: &Request| match request.path() {
            // It is still there for the first question. In the moment after that they sign out in another tab.
            "/session" if has_ended.swap(true, Ordering::Relaxed) => {
                Answer::text("").with_status(401)
            }
            "/session" => Answer::text("").with_status(204),
            "/health" => Answer::text("fine"),
            "/sign-in" => signed_out(),
            _ if has_ended.load(Ordering::Relaxed) => Answer::leads_to("/sign-in"),
            _ => chart(),
        };
        on_with(CLOCK, answer, |page, server| {
            page.tolerates("401")?;
            pass(page, 120)?;
            comes_back(page)?;
            page.wait_until("the server is asked", |_| {
                Ok(!server.asked("/session").is_empty())
            })?;
            comes_back(page)?;
            is_loaded_anew(page)?;
            page.sees(&heading("Sign in"))?;
            assert_eq!(server.asked("/session").len(), 2);
            Ok(())
        });
    }
}

/// A clock that only goes on when a test says so.
const STOPPED: &str = "window.later = Date.now(); Date.now = () => later;";

#[test]
fn coming_back_to_a_page_costs_nobody_a_text_and_is_no_sign_of_somebody() {
    let answer = |request: &Request| match request.path() {
        "/session" => Answer::text("").with_status(204),
        "/sign-out" => signed_out(),
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on_with(STOPPED, answer, |page, server| {
        let comes_back = |page: &mut Page<'_>| WAYS_BACK.iter().try_for_each(|way| way(page));
        page.press(&selector("#note"))?;
        page.type_text("ab")?;
        comes_back(page)?;
        wait(300);
        // It has just given out this page.
        assert_eq!(server.asked("/session").len(), 0);
        pass(page, 100)?;
        comes_back(page)?;
        comes_back(page)?;
        page.wait_until("the server is asked", |_| {
            Ok(!server.asked("/session").is_empty())
        })?;
        wait(300);
        assert_eq!(server.asked("/session").len(), 1);
        pass(page, 5)?;
        comes_back(page)?;
        page.wait_until("it is asked again", |_| {
            Ok(server.asked("/session").len() == 2)
        })?;
        wait(300);
        holds(
            page,
            "isTheSame && document.getElementById('note').value === 'ab'",
        )?;
        pass(page, 795)?;
        look_away(page, false)?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/sign-out").len(), 1);
        Ok(())
    });
}

#[test]
fn a_server_that_says_nothing_to_somebody_who_comes_back_changes_nothing() {
    for said in [Answer::silence(), Answer::text("").with_status(503)] {
        let answer = move |request: &Request| match request.path() {
            "/session" | "/health" => said.clone(),
            _ => chart(),
        };
        on_with(CLOCK, answer, |page, server| {
            page.tolerates("ERR_EMPTY_RESPONSE")?;
            page.tolerates("503")?;
            page.press(&selector("#note"))?;
            page.type_text("ab")?;
            for comes_back in WAYS_BACK {
                pass(page, 5)?;
                let before = server.asked("/session").len();
                comes_back(page)?;
                page.wait_until("the server is asked", |_| {
                    Ok(server.asked("/session").len() > before)
                })?;
            }
            wait(300);
            holds(
                page,
                "isTheSame && document.getElementById('note').value === 'ab'",
            )?;
            assert_eq!(server.asked("/").len(), 1);
            Ok(())
        });
    }
}

#[test]
fn a_form_on_its_way_brings_its_text_back_when_the_session_has_ended_elsewhere() {
    for way in WAYS_BACK {
        let gate = Gate::default();
        let held = gate.clone();
        let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
            ("/session", _) => Answer::text("").with_status(401),
            (_, "GET") => order(""),
            _ => Answer::page("Kept", r#"<h1>It is kept</h1><input hidden data-keeps>"#)
                .with_status(401)
                .held_back(&held),
        };
        on_with(CLOCK, answer, |page, server| {
            page.tolerates("401")?;
            page.press(&field("Text"))?;
            page.type_text("Rash")?;
            page.press(&button("Send"))?;
            page.wait_until("it is sent", |_| Ok(!server.asked("/order").is_empty()))?;
            pass(page, 5)?;
            way(page)?;
            page.wait_until("the question", |_| Ok(!server.asked("/session").is_empty()))?;
            wait(300);
            gate.open();
            page.sees(&heading("It is kept"))?;
            assert_eq!(server.asked("/").len(), 1, "nothing is loaded again");
            Ok(())
        });
    }
}

/// An order that is on its way while the session ends elsewhere. What comes back for it is no page that keeps its text.
/// `says` is what the server answers from the second time on that it is asked about the session.
fn order_on_its_way(
    comes_back: fn() -> Answer,
    says: fn() -> Answer,
    then: fn(&mut Page<'_>, &Server) -> Result<(), Failure>,
) {
    for way in WAYS_BACK {
        let (gate, has_ended) = (Gate::default(), AtomicBool::new(false));
        let held = gate.clone();
        let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
            ("/session", _) if has_ended.swap(true, Ordering::Relaxed) => says(),
            ("/session", _) => Answer::text("").with_status(401),
            ("/health", _) => Answer::text("fine"),
            (_, "GET") if has_ended.load(Ordering::Relaxed) => signed_out(),
            (_, "GET") => order(""),
            _ => comes_back().held_back(&held),
        };
        on_with(CLOCK, answer, |page, server| {
            page.tolerates("")?;
            page.press(&field("Text"))?;
            page.type_text("Rash")?;
            page.press(&button("Send"))?;
            page.wait_until("it is sent", |_| Ok(!server.asked("/order").is_empty()))?;
            pass(page, 5)?;
            way(page)?;
            page.wait_until("the question", |_| Ok(!server.asked("/session").is_empty()))?;
            wait(300);
            page.sees(&heading("Testina Patientsson"))?;
            gate.open();
            then(page, server)
        });
    }
}

fn order(typed: &str) -> Answer {
    Answer::page(
        "Testina Patientsson",
        &format!(
            r#"{SIGNED_IN}<form id="order" method="post" action="/order">
               <input type="hidden" name="kept" value="true"><label for="text">Text</label>
               <input id="text" name="text" value="{typed}"><button>Send</button></form>"#
        ),
    )
}

#[test]
fn a_record_goes_when_the_form_that_was_on_its_way_brings_no_text_back() {
    let is_over = || Answer::text("").with_status(401);
    let refused = || order("Rash").with_status(422);
    for (comes_back, says) in [
        (Answer::silence as fn() -> Answer, is_over as fn() -> Answer),
        (Answer::silence, Answer::silence),
        (refused, is_over),
    ] {
        order_on_its_way(comes_back, says, |page, _| {
            page.sees(&heading("Sign in"))?;
            page.does_not_see(&heading("Testina Patientsson"))
        });
    }
}

#[test]
fn a_record_stays_for_whoever_has_signed_in_again_while_their_form_was_on_its_way() {
    order_on_its_way(
        Answer::silence,
        || Answer::text(""),
        |page, server| {
            page.wait_until("the question", |_| Ok(server.asked("/session").len() == 2))?;
            wait(300);
            page.sees(&heading("Testina Patientsson"))?;
            holds(page, "text.value === 'Rash'")?;
            assert_eq!(server.asked("/order").len(), 1, "nothing is sent again");
            Ok(())
        },
    );
}

#[test]
fn nobody_is_asked_to_leave_the_page_that_keeps_a_text() {
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/session", _) => Answer::text("").with_status(401).held_back(&held),
        (_, "POST") => {
            Answer::page("Kept", r#"<h1>It is kept</h1><input hidden data-keeps>"#).with_status(401)
        }
        _ => draft(request, ""),
    };
    let count = "window.asked = 0; addEventListener('beforeunload', () => asked++);";
    on_with(&format!("{CLOCK}{count}"), answer, |page, server| {
        page.tolerates("401")?;
        pass(page, 5)?;
        WAYS_BACK[1](page)?;
        page.wait_until("the question", |_| Ok(!server.asked("/session").is_empty()))?;
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&heading("It is kept"))?;
        gate.open();
        wait(300);
        holds(page, "asked === 0")?;
        page.sees(&heading("It is kept"))
    });
}

#[test]
fn whoever_has_stayed_for_a_text_is_asked_for_again_when_it_is_saved() {
    let asked = AtomicBool::new(false);
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/session", _) => {
            asked.store(true, Ordering::Relaxed);
            Answer::text("").with_status(401)
        }
        ("/health", _) => Answer::text("fine"),
        (_, "POST") if asked.load(Ordering::Relaxed) => draft(request, "Saved."),
        (_, "GET") if asked.load(Ordering::Relaxed) => signed_out(),
        _ => refused(request),
    };
    on_with(CLOCK, answer, |page, server| {
        page.tolerates("422")?;
        page.tolerates("401")?;
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&text("Refused."))?;
        page.stays_when_asked(true);
        pass(page, 5)?;
        WAYS_BACK[1](page)?;
        page.wait_until("the question", |_| Ok(!server.asked("/session").is_empty()))?;
        page.type_text("es")?;
        page.sees(&text("Saved."))?;
        page.stays_when_asked(false);
        pass(page, 5)?;
        WAYS_BACK[1](page)?;
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/session").len(), 2);
        Ok(())
    });
}

/// The page of somebody who writes a note that the server never keeps.
fn refused(request: &Request) -> Answer {
    match request.method.as_str() {
        "POST" => draft(request, "Refused.").with_status(422),
        _ => draft(request, ""),
    }
}

fn draft(request: &Request, said: &str) -> Answer {
    let typed = request.value("text");
    Answer::page(
        "Testina Patientsson",
        &format!(
            r#"{SIGNED_IN}{WAY_OUT}{MICROPHONE}<p role="status">{said}</p>
               <form id="draft" method="post" action="/draft" data-live data-saves>
               <label for="text">Text</label><textarea id="text" name="text">{typed}</textarea></form>"#
        ),
    )
}

#[test]
fn whoever_stays_for_a_text_is_not_asked_to_leave_each_time_they_come_back() {
    let answer = |request: &Request| match request.path() {
        "/session" => Answer::text("").with_status(401),
        "/health" => Answer::text("fine"),
        _ => refused(request),
    };
    let count = "window.asked = 0; addEventListener('beforeunload', () => asked++);";
    on_with(&format!("{CLOCK}{count}"), answer, |page, server| {
        page.tolerates("422")?;
        page.tolerates("401")?;
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&text("Refused."))?;
        page.stays_when_asked(true);
        for _ in 0..2 {
            pass(page, 5)?;
            WAYS_BACK.iter().try_for_each(|way| way(page))?;
            holds(page, "asked === 1")?;
            wait(300);
        }
        assert_eq!(server.asked("/session").len(), 1);
        // Whoever goes on working on it is asked again. A second letter could be lost to that question.
        pass(page, 60)?;
        page.type_text("e")?;
        holds(
            page,
            "asked === 2 && isTheSame && document.getElementById('text').value === 'Rashe'",
        )
    });
}

/// The page of the assistant, with so many answers to read aloud.
fn assistant(answers: usize) -> Answer {
    let answers: String = (1..=answers)
        .map(|number| {
            format!(r#"<article id="a{number}"><p data-answer>Answer {number}.</p></article>"#)
        })
        .collect();
    Answer::page(
        "Testina Patientsson",
        &format!(
            r##"{SIGNED_IN}{WAY_OUT}{MICROPHONE}<a href="/next">Next</a><div id="answers">{answers}</div>
               <div hidden data-read-aloud="#answers"><label><input type="checkbox" data-part="switch">
               Read answers aloud</label><p data-part="note" hidden></p><output data-part="status"></output>
               <button type="button" data-part="stop" hidden>Stop reading</button></div>"##
        ),
    )
}

/// Tells the server what is still there as soon as the record has gone. Chrome tells nobody anything about a page
/// while it waits for the one that comes in its place.
const WITNESS: &str =
    "addEventListener('DOMContentLoaded', () => new MutationObserver((_, witness) => {
    if (document.querySelector('h1')) return;
    witness.disconnect();
    const words = `${document.title}${document.body.innerText.trim()}`;
    navigator.sendBeacon('/left', `${words}, ${opened[0].isOpen}, ${silenced > 0}`);
}).observe(document, { childList: true, subtree: true }));";

#[test]
fn the_record_the_microphone_and_the_voice_do_not_wait_for_the_server_to_sign_somebody_out() {
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match request.path() {
        "/sign-out" => signed_out().held_back(&held),
        "/left" => Answer::text("").with_status(204),
        "/health" => Answer::text("fine"),
        "/next" => assistant(2),
        _ => assistant(1),
    };
    let script = format!("{DEVICE}{VOICE}{WITNESS}");
    on_with(&script, answer, |page, server| {
        page.press(&field("Read answers aloud"))?;
        page.press(&link("Next"))?;
        holds(page, "said.length === 1")?;
        page.press(&button("Speak"))?;
        holds(page, "opened.length === 1 && opened[0].isOpen")?;
        page.evaluate("silenced = 0")?;
        page.press(&button("Sign out"))?;
        page.wait_until("the record is gone", |_| {
            Ok(!server.asked("/left").is_empty())
        })?;
        assert_eq!(server.asked("/left")[0].body, "Sign out, false, true");
        page.wait_until("the browser signs out", |_| {
            Ok(!server.asked("/sign-out").is_empty())
        })?;
        gate.open();
        page.sees(&heading("Sign in"))?;
        let sent = server.asked("/sign-out");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].header("Sec-Fetch-Dest"), Some("document"));
        Ok(())
    });
}

#[test]
fn a_page_somebody_has_signed_out_of_has_nothing_left_but_the_way_out() {
    const FILE: &str =
        r#"<form method="post" action="/file" data-plain><button>Save as a file</button></form>"#;
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match request.path() {
        // The browser stays where it is, so that a test can look at the page.
        "/sign-out" | "/file" => Answer::text("").with_status(204),
        "/public" => Answer::page("About us", "<h1>About us</h1>").held_back(&held),
        "/health" => Answer::text("fine"),
        _ => Answer::page(
            "Testina Patientsson",
            &format!("{SIGNED_IN}{WAY_OUT}{FILE}"),
        ),
    };
    on_with(CLOCK, answer, |page, server| {
        let asks = |page: &mut Page<'_>, path: &str, times: usize| {
            page.wait_until(&format!("the browser asks for {path}"), |_| {
                Ok(server.asked(path).len() == times)
            })
        };
        // Any other form that is left to the browser takes nothing away.
        page.press(&button("Save as a file"))?;
        asks(page, "/file", 1)?;
        page.sees(&heading("Testina Patientsson"))?;
        page.press(&link("About us"))?;
        asks(page, "/public", 1)?;
        page.press(&button("Sign out"))?;
        asks(page, "/sign-out", 1)?;
        let is_empty =
            "isTheSame && document.title === '' && document.body.innerText.trim() === 'Sign out'";
        holds(page, is_empty)?;
        // Nothing has come of it, so somebody tries again.
        page.press_key("Enter")?;
        asks(page, "/sign-out", 2)?;
        gate.open();
        pass(page, 900)?;
        look_away(page, false)?;
        wait(500);
        assert_eq!(page.evaluate(is_empty)?, true);
        assert_eq!(server.asked("/sign-out").len(), 2);
        // The browser has kept the page and brings it back.
        page.evaluate("dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }))")?;
        page.evaluate("dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }))")?;
        is_loaded_anew(page)?;
        page.sees(&heading("Testina Patientsson"))?;
        assert_eq!(server.asked("/").len(), 2);
        Ok(())
    });
}

#[test]
fn an_answer_that_comes_late_does_not_call_off_signing_out() {
    let (session, way_out) = (Gate::default(), Gate::default());
    let held = (session.clone(), way_out.clone());
    let answer = move |request: &Request| match request.path() {
        "/session" => Answer::text("").with_status(401).held_back(&held.0),
        "/sign-out" => signed_out().held_back(&held.1),
        "/health" => Answer::text("fine"),
        _ => Answer::page("Testina Patientsson", &format!("{SIGNED_IN}{WAY_OUT}")),
    };
    on_with(CLOCK, answer, |page, server| {
        page.tolerates("401")?;
        // The press is a sign of somebody as well, and the server is told.
        pass(page, 120)?;
        page.press(&button("Sign out"))?;
        page.wait_until("the server has heard of both", |_| {
            Ok(!server.asked("/session").is_empty() && !server.asked("/sign-out").is_empty())
        })?;
        session.open();
        wait(500);
        way_out.open();
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/").len(), 1);
        assert_eq!(server.asked("/sign-out").len(), 1);
        Ok(())
    });
}

#[test]
fn whoever_has_a_text_that_is_not_saved_is_asked_before_they_are_signed_out() {
    let answer = |request: &Request| match request.path() {
        "/sign-out" => signed_out(),
        "/health" => Answer::text("fine"),
        _ => refused(request),
    };
    on_with(DEVICE, answer, |page, server| {
        page.tolerates("422")?;
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&text("Refused."))?;
        page.press(&button("Speak"))?;
        holds(page, "opened.length === 1 && opened[0].isOpen")?;
        page.stays_when_asked(true);
        page.press(&button("Sign out"))?;
        holds(page, "opened[0].isOpen === false")?;
        wait(300);
        page.sees(&heading("Testina Patientsson"))?;
        holds(
            page,
            "isTheSame && document.title === 'Testina Patientsson'
                && document.getElementById('text').value === 'Rash'",
        )?;
        assert_eq!(server.asked("/sign-out").len(), 0);
        page.stays_when_asked(false);
        page.press(&button("Sign out"))?;
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/sign-out").len(), 1);
        Ok(())
    });
}

/// Nothing on the page goes on while the browser waits for an answer, and by then nobody may be there any more.
#[test]
fn a_question_that_stood_open_for_too_long_leaves_no_record_on_the_screen() {
    let answer = |request: &Request| match request.path() {
        "/sign-out" => signed_out(),
        "/session" => Answer::text("").with_status(204),
        "/health" => Answer::text("fine"),
        _ => refused(request),
    };
    on_with(CLOCK, answer, |page, server| {
        page.tolerates("422")?;
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&text("Refused."))?;
        page.evaluate("addEventListener('beforeunload', () => { later += 900 * 1000 })")?;
        page.stays_when_asked(true);
        page.press(&button("Sign out"))?;
        page.sees(&heading("Sign in"))?;
        let asked = server.asked("/sign-out");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].value("reason"), "idle");
        Ok(())
    });
}

#[test]
fn whoever_stayed_for_a_text_leaves_no_record_behind_when_they_sign_out_elsewhere() {
    let has_ended = AtomicBool::new(false);
    let answer = move |request: &Request| match request.path() {
        "/session" => {
            has_ended.store(true, Ordering::Relaxed);
            Answer::text("").with_status(401)
        }
        "/health" => Answer::text("fine"),
        "/sign-in" => signed_out(),
        _ if has_ended.load(Ordering::Relaxed) => Answer::leads_to("/sign-in"),
        _ => refused(request),
    };
    on_with(CLOCK, answer, |page, server| {
        for problem in ["422", "401"] {
            page.tolerates(problem)?;
        }
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&text("Refused."))?;
        page.stays_when_asked(true);
        page.press(&button("Sign out"))?;
        wait(300);
        // They look at their text once more, and go to another tab.
        page.press(&field("Text"))?;
        page.stays_when_asked(false);
        pass(page, 5)?;
        look_away(page, false)?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/sign-out").len(), 0);
        Ok(())
    });
}

#[test]
fn whoever_gives_a_text_up_to_sign_out_is_asked_once_and_signed_out() {
    let gate = Gate::default();
    let held = gate.clone();
    let has_ended = AtomicBool::new(false);
    let answer = move |request: &Request| match request.path() {
        "/sign-out" => {
            has_ended.store(true, Ordering::Relaxed);
            signed_out().held_back(&held)
        }
        "/session" if has_ended.load(Ordering::Relaxed) => Answer::text("").with_status(401),
        "/is-over" if has_ended.load(Ordering::Relaxed) => Answer::text("yes"),
        "/session" | "/is-over" | "/asked" => Answer::text("").with_status(204),
        "/health" => Answer::text("fine"),
        _ => refused(request),
    };
    // The window gets the focus again when somebody has answered the browser. The session is over by then.
    let comes_back = "const comeBack = async () => {
        while ((await fetch('/is-over')).status === 204) { await new Promise(then => setTimeout(then, 50)); }
        later += 5000;
        dispatchEvent(new Event('focus'));
    };
    addEventListener('beforeunload', () => { navigator.sendBeacon('/asked'); comeBack(); });";
    on_with(&format!("{CLOCK}{comes_back}"), answer, |page, server| {
        for problem in ["422", "401"] {
            page.tolerates(problem)?;
        }
        page.press(&field("Text"))?;
        page.type_text("Rash")?;
        page.sees(&text("Refused."))?;
        page.press(&button("Sign out"))?;
        page.wait_until("the server is asked about the session", |_| {
            Ok(!server.asked("/session").is_empty())
        })?;
        wait(1500);
        assert_eq!(server.asked("/asked").len(), 1);
        assert_eq!(server.asked("/").len(), 1);
        gate.open();
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/sign-out").len(), 1);
        Ok(())
    });
}

#[test]
fn a_server_that_cannot_say_anything_costs_nobody_what_they_have_typed() {
    for status in [503, 429] {
        let answer = move |request: &Request| match request.path() {
            "/session" => Answer::text("").with_status(status),
            "/health" => Answer::text("").with_status(503),
            _ => chart(),
        };
        on_with(CLOCK, answer, |page, server| {
            page.tolerates("503")?;
            page.tolerates("429")?;
            page.press(&selector("#note"))?;
            pass(page, 60)?;
            page.type_text("ab")?;
            page.wait_until("the server is told", |_| {
                Ok(!server.asked("/session").is_empty())
            })?;
            wait(300);
            page.sees(&text("The server cannot work."))?;
            has_focus(page, "note")?;
            holds(
                page,
                "isTheSame && document.getElementById('note').value === 'ab'",
            )
        });
    }
}

#[test]
fn a_session_ends_at_its_own_time_however_much_somebody_does() {
    let is_over = AtomicBool::new(false);
    let answer = move |request: &Request| match request.path() {
        "/health" => Answer::text("fine"),
        "/sign-in" => signed_out(),
        _ if is_over.swap(true, Ordering::Relaxed) => Answer::leads_to("/sign-in"),
        _ => ended_after(3),
    };
    on_with(CLOCK, answer, |page, server| {
        page.press(&selector("#note"))?;
        page.type_text("a")?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        assert_eq!(server.asked("/sign-out").len(), 0);
        Ok(())
    });
}

#[test]
fn a_page_the_browser_has_kept_is_asked_for_again() {
    let answer = |request: &Request| match request.path() {
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on(answer, |page, server| {
        page.evaluate("dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }))")?;
        page.evaluate("dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }))")?;
        is_loaded_anew(page)?;
        assert_eq!(server.asked("/").len(), 2);
        Ok(())
    });
}

/// Another tab of the same browser, which says what the program says there, and hears what it says here.
const OTHER_TAB: &str = "window.other = new BroadcastChannel('openrunic-presence');
    window.heard = []; other.onmessage = (word) => heard.push(word.data);
    window.witness = new BroadcastChannel('openrunic-presence');
    window.passed = []; witness.onmessage = (word) => passed.push(word.data);";

/// Somebody works in the other tab.
fn works_elsewhere(page: &mut Page<'_>, who: &str) -> Result<(), Failure> {
    page.evaluate(&format!("passed = []; other.postMessage('{who}')"))?;
    holds(page, &format!("passed.includes('{who}')"))
}

#[test]
fn a_tab_that_nobody_looks_at_does_not_sign_out_whoever_works_in_another() {
    for (who, stays) in [("user-1", true), ("user-2", false)] {
        let answer = |request: &Request| match request.path() {
            "/sign-out" => signed_out(),
            "/health" => Answer::text("fine"),
            _ => chart(),
        };
        on_with(CLOCK, answer, |page, server| {
            page.evaluate(OTHER_TAB)?;
            pass(page, 800)?;
            works_elsewhere(page, who)?;
            pass(page, 200)?;
            look_away(page, false)?;
            if stays {
                wait(300);
                assert_eq!(server.asked("/sign-out").len(), 0);
                page.sees(&heading("Testina Patientsson"))?;
                pass(page, 700)?;
                look_away(page, false)?;
            }
            is_loaded_anew(page)?;
            page.sees(&heading("Sign in"))?;
            assert_eq!(server.asked("/sign-out").len(), 1);
            Ok(())
        });
    }
}

/// The time of the page is over after a second, and nobody comes back to it.
fn left_alone() -> Answer {
    let page = SIGNED_IN.replace("data-idle=\"900\"", "data-idle=\"1\"");
    Answer::page("Testina Patientsson", &page)
}

/// The session is over after so many seconds, whatever somebody does.
fn ended_after(seconds: u8) -> Answer {
    let ends = format!("data-ends=\"{seconds}\" data-idle=");
    Answer::page(
        "Testina Patientsson",
        &SIGNED_IN.replace("data-idle=", &ends),
    )
}

/// Whoever has signed in since may have gone as well. A page that is loaded in this tab would tell the server that they
/// are there. It makes no difference whether nobody has touched the page or the session is over by its own clock.
#[test]
fn a_page_that_somebody_else_has_left_open_is_dark_until_somebody_comes_to_it() {
    let presses_a_key: WayBack = |page| page.press_key("a");
    let is_over_itself: fn() -> Answer = || ended_after(1);
    for (left, comes_back) in [
        (left_alone as fn() -> Answer, WAYS_BACK[0]),
        (left_alone, WAYS_BACK[1]),
        (left_alone, presses_a_key),
        (is_over_itself, WAYS_BACK[0]),
    ] {
        let answer = move |request: &Request| match request.path() {
            "/session" => Answer::text("").with_status(409),
            "/sign-out" => Answer::page("Day", "<h1>The first page of somebody else</h1>"),
            "/health" => Answer::text("fine"),
            _ => left(),
        };
        on(answer, |page, server| {
            page.tolerates("409")?;
            page.wait_until("the server is asked", |_| {
                Ok(!server.asked("/session").is_empty())
            })?;
            wait(1500);
            let is_dark = "isTheSame && document.title + document.body.textContent.trim() === ''";
            assert_eq!(page.evaluate(is_dark)?, true);
            let asked = server.asked("/session");
            assert_eq!((asked.len(), asked[0].body.as_str()), (1, "who=user-1"));
            assert_eq!(asked[0].header("X-Openrunic-Unasked"), Some("1"));
            assert_eq!(server.asked("/sign-out").len(), 0);
            comes_back(page)?;
            is_loaded_anew(page)?;
            page.sees(&heading("The first page of somebody else"))?;
            let sent = server.asked("/sign-out");
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].body, "reason=idle&who=user-1");
            Ok(())
        });
    }
}

/// Whatever the server says to that, and if it says nothing at all, the session is ended as ever.
#[test]
fn a_page_that_is_left_alone_ends_the_session_of_whoever_it_is_for() {
    // Zero is no answer.
    for says in [204, 401, 500, 0] {
        let answer = move |request: &Request| match request.path() {
            "/session" => Answer::text("").with_status(says),
            "/sign-out" => signed_out(),
            "/health" => Answer::text("fine"),
            _ => left_alone(),
        };
        on(answer, |page, server| {
            for problem in ["401", "500", "ERR_EMPTY_RESPONSE"] {
                page.tolerates(problem)?;
            }
            is_loaded_anew(page)?;
            page.sees(&heading("Sign in"))?;
            assert_eq!(server.asked("/sign-out").len(), 1, "{says}");
            assert_eq!(server.asked("/").len(), 1, "{says}");
            Ok(())
        });
    }
}

#[test]
fn the_other_tabs_hear_that_somebody_works_in_this_one() {
    let answer = |request: &Request| match request.path() {
        "/session" => Answer::text("").with_status(204),
        "/health" => Answer::text("fine"),
        _ => chart(),
    };
    on_with(CLOCK, answer, |page, _| {
        page.evaluate(OTHER_TAB)?;
        // A key is a sign of somebody, and so is a page they ask for.
        pass(page, 61)?;
        page.press(&selector("#note"))?;
        holds(page, "heard.join() === 'user-1'")?;
        page.press(&link("About us"))?;
        holds(page, "heard.join() === 'user-1,user-1'")
    });
}
