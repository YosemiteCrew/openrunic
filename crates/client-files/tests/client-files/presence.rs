use std::sync::atomic::{AtomicBool, Ordering};

use openrunic_browser_tests::{Failure, Page, button, heading, link, selector, text};

use crate::dictation::DEVICE;
use crate::support::{
    Answer, Gate, Request, has_focus, holds, is_loaded_anew, look_away, on, on_with, wait,
};

/// A clock on the wall that a test can put forward.
const CLOCK: &str = "const now = Date.now; window.later = 0; Date.now = () => now() + later;";

const SIGNED_IN: &str = r#"
    <form id="idle" method="post" action="/sign-out" data-idle="900" data-present="/session" data-who="user-1" hidden>
        <input type="hidden" name="reason" value="idle"></form>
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
        assert_eq!(sent[0].body, "reason=idle");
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
        _ => Answer::page(
            "Chart",
            &format!(
                r##"{SIGNED_IN}<div data-dictate="#note" hidden data-hint="It stays here.">
                    <button type="button" data-part="start">Speak</button>
                    <button type="button" data-part="stop" hidden>Stop</button></div>"##
            ),
        ),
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
        assert_eq!((sign.method.as_str(), sign.body.as_str()), ("POST", ""));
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

#[test]
fn a_session_that_was_ended_elsewhere_leads_to_the_page_the_server_has_for_that() {
    let is_over = AtomicBool::new(false);
    let answer = move |request: &Request| match request.path() {
        "/session" => {
            is_over.store(true, Ordering::Relaxed);
            Answer::text("").with_status(401)
        }
        "/health" => Answer::text("fine"),
        "/sign-in" => signed_out(),
        _ if is_over.load(Ordering::Relaxed) => Answer::leads_to("/sign-in"),
        _ => chart(),
    };
    on_with(CLOCK, answer, |page, _| {
        page.tolerates("401")?;
        page.press(&selector("#note"))?;
        pass(page, 60)?;
        page.type_text("a")?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))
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
        _ => Answer::page(
            "Chart",
            &SIGNED_IN.replace("data-idle=", "data-ends=\"3\" data-idle="),
        ),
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
