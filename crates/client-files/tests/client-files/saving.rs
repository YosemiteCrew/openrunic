//! Forms that save themselves, and what keeps somebody from losing a text.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use openrunic_browser_tests::{Failure, Page, button, field, heading, selector, text};

use crate::support::{Answer, Gate, Request, Server, has_focus, holds, on, on_with, wait};

/// Makes the pause after the last key so long that everything in a test happens within it.
const LONG_PAUSE: &str = "const later = window.setTimeout;
    window.setTimeout = (then, pause) => later(then, pause === 200 ? 60000 : pause);";

/// The words for a text that may not be saved, on the page and as somebody sees them.
const UNSAVED: &str = "This may not be saved yet.";

/// A text that is saved while somebody writes, the ways to other pages, and an assistant beside it.
fn note(request: &Request, said: &str) -> Answer {
    written(&request.value("text"), said)
}

fn written(typed: &str, said: &str) -> Answer {
    Answer::page(
        "Note",
        &format!(
            r#"<div id="connection" role="alert" data-connection="/health">
               <template data-state="offline"><button type="button" data-check>Look again</button></template>
               <template data-state="unanswered">Nobody knows.</template></div>
               <main id="main" tabindex="-1"><h1>Note</h1>
               <form id="note" method="post" action="/note" data-live data-saves>
                 <label for="text">Text</label><textarea id="text" name="text">{typed}</textarea>
                 <p role="status">{said} <span id="unsaved" data-unsaved hidden>{UNSAVED}</span></p>
                 <a id="discard" href="/note" data-discard>Give it up</a>
                 <button id="save" name="step" value="save">Save</button>
               </form>
               <a id="next" href="/next">Next</a> <a id="last" href="/last">Last</a></main>
               <form method="post" action="/ask" data-stream><label for="question">Question</label>
                 <textarea id="question" name="question"></textarea><button>Ask</button></form>"#
        ),
    )
}

/// The note, a page that leads to it, and one after it. What is sent gets `status`, which is zero for no answer.
fn notes(status: &Arc<AtomicU16>) -> impl Fn(&Request) -> Answer + Send + Sync + use<> {
    let status = Arc::clone(status);
    move |request| {
        let is_sent = request.method == "POST";
        match (request.path(), status.load(Ordering::Relaxed)) {
            ("/health", 0) => Answer::silence(),
            ("/health", _) => Answer::text("fine"),
            ("/", _) => Answer::page("Home", r#"<h1>Home</h1><a id="open" href="/note">Open</a>"#),
            ("/next", _) => Answer::page("Next", "<h1>Next</h1>"),
            ("/last", _) => Answer::page("Last", "<h1>Last</h1>"),
            (_, 0) if is_sent => Answer::silence(),
            (_, status) if is_sent => {
                let said = if status < 400 { "Saved" } else { "Refused" };
                let said = format!("{said}: {}.", request.value("text"));
                note(request, &said).with_status(status)
            }
            _ => note(request, ""),
        }
    }
}

/// What the server says to a text when nobody is signed in any more. This page is the only one that has it then.
fn after_the_session() -> Answer {
    keeps("closed")
}

fn keeps(text: &str) -> Answer {
    let kept = format!(
        r#"<h1>Your session has ended</h1><form id="kept" method="post" action="/note">
        <input type="hidden" name="kept" value="{text}" data-keeps><button>Send it again</button></form>"#
    );
    Answer::page("Your session has ended", &kept).with_status(401)
}

/// Opens the note and types into it.
fn write(page: &mut Page<'_>, words: &str) -> Result<(), Failure> {
    page.press(&selector("#open"))?;
    page.press(&field("Text"))?;
    page.type_text(words)
}

/// What was sent, in this order.
fn sent(server: &Server) -> Vec<String> {
    let asked = server.asked("/note").into_iter();
    let sent = asked.filter(|asked| asked.method == "POST");
    sent.map(|asked| asked.value("text")).collect()
}

/// Whether the browser would ask before it closes the page.
fn asks_before_leaving(page: &mut Page<'_>, does: bool) -> Result<(), Failure> {
    let event = "new Event('beforeunload', { cancelable: true })";
    holds(page, &format!("dispatchEvent({event}) !== {does}"))
}

#[test]
fn what_was_typed_is_saved_before_a_link_or_the_back_button_leads_away() {
    for (away, there) in [
        ("document.getElementById('next').click()", "Next"),
        ("history.back()", "Home"),
    ] {
        let status = Arc::new(AtomicU16::new(200));
        on_with(LONG_PAUSE, notes(&status), |page, server| {
            write(page, "Rash")?;
            assert!(sent(server).is_empty(), "nobody has stopped typing yet");
            page.evaluate(away)?;
            page.sees(&heading(there))?;
            assert_eq!(sent(server), ["Rash"]);
            Ok(())
        });
    }
}

#[test]
fn nobody_gets_away_while_the_server_is_gone_and_it_is_sent_again_when_it_is_back() {
    let status = Arc::new(AtomicU16::new(0));
    on(notes(&status), |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        write(page, "Rash")?;
        page.sees(&text(UNSAVED))?;
        // It is sent again, so nobody has to find out whether it was saved.
        page.does_not_see(&text("Nobody knows."))?;
        for away in ["document.getElementById('next').click()", "history.back()"] {
            let before = sent(server).len();
            page.evaluate(away)?;
            page.wait_until("it is tried again", |_| Ok(sent(server).len() > before))?;
            has_focus(page, "unsaved")?;
            holds(page, "location.pathname === '/note'")?;
            holds(page, "document.getElementById('text').value === 'Rash'")?;
        }
        status.store(200, Ordering::Relaxed);
        page.press(&button("Look again"))?;
        page.sees(&text("Saved: Rash."))?;
        page.does_not_see(&text(UNSAVED))?;
        holds(
            page,
            "!document.getElementById('connection').dataset.status",
        )?;
        // Nobody has pressed anything for it, so it must not count as somebody being there.
        let last = server.asked("/note").pop().unwrap();
        assert_eq!(last.header("X-Openrunic-Unasked"), Some("1"));
        asks_before_leaving(page, false)?;
        page.press(&selector("#next"))?;
        page.sees(&heading("Next"))
    });
}

#[test]
fn a_text_that_was_refused_stays_until_somebody_gives_it_up() {
    let status = Arc::new(AtomicU16::new(422));
    on(notes(&status), |page, server| {
        page.tolerates("422")?;
        write(page, "Rash")?;
        page.sees(&text("Refused: Rash."))?;
        asks_before_leaving(page, true)?;
        page.press(&selector("#next"))?;
        page.wait_until("it is tried again", |_| Ok(sent(server).len() == 2))?;
        has_focus(page, "unsaved")?;
        holds(page, "location.pathname === '/note'")?;
        page.press(&selector("#discard"))?;
        holds(page, "document.getElementById('text').value === ''")?;
        assert_eq!(sent(server).len(), 2);
        asks_before_leaving(page, false)
    });
}

#[test]
fn a_question_that_the_server_cannot_answer_takes_no_note_away_that_is_not_saved() {
    let not_now = "<h1>Not now</h1>";
    for (cannot, is_a_page) in [
        (Answer::page("Not now", not_now).with_status(503), true),
        // A page of somebody else, and no answer at all.
        (Answer::foreign_page(not_now).with_status(413), false),
        (Answer::silence(), false),
    ] {
        let answer = notes(&Arc::new(AtomicU16::new(422)));
        let answer = move |request: &Request| match request.path() {
            "/ask" => cannot.clone(),
            _ => answer(request),
        };
        on(answer, |page, server| {
            for problem in ["422", "503", "413", "ERR_EMPTY_RESPONSE"] {
                page.tolerates(problem)?;
            }
            write(page, "Rash")?;
            page.sees(&text("Refused: Rash."))?;
            page.fill(&field("Question"), "Why?")?;
            page.press(&button("Ask"))?;
            if is_a_page {
                // Whoever has asked hears why the page stays.
                page.sees(&text(UNSAVED))?;
                has_focus(page, "unsaved")?;
            }
            // The next one is not left to the browser either.
            page.press(&button("Ask"))?;
            page.wait_until("it is asked", |_| Ok(server.asked("/ask").len() == 2))?;
            wait(300);
            holds(page, "location.pathname === '/note'")?;
            holds(page, "document.getElementById('text').value === 'Rash'")?;
            holds(page, "document.getElementById('question').value === 'Why?'")
        });
    }
}

/// The note of the app is a part of its page, and only that part changes when it was sent.
#[test]
fn a_note_that_is_saved_after_all_keeps_no_page_away() {
    let status = Arc::new(AtomicU16::new(422));
    let answer = {
        let status = Arc::clone(&status);
        move |request: &Request| {
            if request.path() == "/ask" {
                return Answer::page("Sign in", "<h1>Sign in</h1>").with_status(401);
            }
            let (typed, is_sent) = (request.value("text"), request.method == "POST");
            let status = if is_sent {
                status.load(Ordering::Relaxed)
            } else {
                200
            };
            let said = if status < 400 { "Saved" } else { "Refused" };
            let said = format!("{said}: {typed}.");
            Answer::page(
                "Note",
                &format!(
                    r##"<form id="note" method="post" action="/note" data-live data-saves data-into="#note">
                        <label for="text">Text</label><textarea id="text" name="text">{typed}</textarea>
                        <p role="status">{said} <span id="unsaved" data-unsaved hidden>{UNSAVED}</span></p>
                        <button name="step" value="save">Save</button></form>
                        <form method="post" action="/ask" data-stream><label for="question">Question</label>
                        <textarea id="question" name="question"></textarea><button>Ask</button></form>"##
                ),
            )
            .with_status(status)
        }
    };
    on_with(LONG_PAUSE, answer, |page, server| {
        page.tolerates("422")?;
        page.tolerates("401")?;
        page.fill(&field("Text"), "Rash")?;
        page.press(&button("Save"))?;
        page.sees(&text("Refused: Rash."))?;
        page.fill(&field("Question"), "Why?")?;
        page.press(&button("Ask"))?;
        page.sees(&text(UNSAVED))?;
        assert_eq!(server.asked("/ask").len(), 1);
        status.store(200, Ordering::Relaxed);
        page.press(&button("Save"))?;
        page.sees(&text("Saved: Rash."))?;
        page.press(&button("Ask"))?;
        page.sees(&heading("Sign in"))
    });
}

#[test]
fn what_was_never_sent_can_be_given_up_as_well() {
    let status = Arc::new(AtomicU16::new(200));
    on_with(LONG_PAUSE, notes(&status), |page, server| {
        write(page, "Rash")?;
        page.press(&selector("#discard"))?;
        page.wait_until("the page is asked for", |_| {
            Ok(server.asked("/note").len() == 2)
        })?;
        holds(page, "document.getElementById('text').value === ''")?;
        page.press(&selector("#next"))?;
        page.sees(&heading("Next"))?;
        assert!(sent(server).is_empty(), "it is given up");
        Ok(())
    });
}

/// The same pages, and the answer to what is sent waits for the gate.
fn slowly(status: u16, gate: &Gate) -> impl Fn(&Request) -> Answer + Send + Sync + use<> {
    let answer = notes(&Arc::new(AtomicU16::new(status)));
    let gate = gate.clone();
    move |request| match request.method.as_str() {
        "POST" => answer(request).held_back(&gate),
        _ => answer(request),
    }
}

#[test]
fn the_last_link_counts_and_nothing_is_sent_twice_while_a_text_is_being_saved() {
    let gate = Gate::default();
    on(slowly(200, &gate), |page, server| {
        write(page, "Rash")?;
        page.wait_until("it is sent", |_| Ok(!sent(server).is_empty()))?;
        page.press(&selector("#next"))?;
        page.press(&selector("#last"))?;
        page.press(&selector("#last"))?;
        wait(300);
        gate.open();
        page.sees(&heading("Last"))?;
        wait(300);
        page.sees(&heading("Last"))?;
        assert!(server.asked("/next").is_empty());
        assert_eq!(server.asked("/last").len(), 1);
        assert_eq!(sent(server), ["Rash"]);
        Ok(())
    });
}

#[test]
fn nobody_gets_away_while_a_text_is_on_its_way_by_its_button() {
    let gate = Gate::default();
    on_with(LONG_PAUSE, slowly(422, &gate), |page, server| {
        page.tolerates("422")?;
        write(page, "Rash")?;
        page.press(&button("Save"))?;
        page.wait_until("it is sent", |_| Ok(!sent(server).is_empty()))?;
        page.press(&selector("#next"))?;
        wait(300);
        gate.open();
        page.sees(&text("Refused: Rash."))?;
        has_focus(page, "unsaved")?;
        holds(page, "location.pathname === '/note'")?;
        holds(page, "document.getElementById('text').value === 'Rash'")
    });
}

#[test]
fn what_is_written_while_the_next_page_is_on_its_way_is_saved_before_it_comes() {
    for (status, there) in [(200, "Next"), (422, "Note")] {
        let gate = Gate::default();
        let held = gate.clone();
        let answer = notes(&Arc::new(AtomicU16::new(status)));
        let answer = move |request: &Request| match request.path() {
            "/next" => answer(request).held_back(&held),
            _ => answer(request),
        };
        on_with(LONG_PAUSE, answer, |page, server| {
            page.tolerates("422")?;
            page.press(&selector("#open"))?;
            page.press(&selector("#next"))?;
            page.wait_until("it is asked for", |_| Ok(!server.asked("/next").is_empty()))?;
            page.press(&field("Text"))?;
            page.type_text("Rash")?;
            gate.open();
            page.wait_until("it is sent", |_| Ok(sent(server) == ["Rash"]))?;
            page.sees(&heading(there))?;
            holds(
                page,
                "(document.getElementById('text')?.value ?? 'Rash') === 'Rash'",
            )
        });
    }
}

#[test]
fn the_browser_takes_along_what_is_not_saved_when_it_leaves() {
    // The page has sent it as well while it asked, and nobody has answered that when the browser leaves.
    let gate = Gate::default();
    on_with(LONG_PAUSE, slowly(200, &gate), |page, server| {
        write(page, "Rash & fever")?;
        page.evaluate("void location.assign('/next')")?;
        page.sees(&heading("Next"))?;
        page.wait_until("it is delivered", |_| {
            let mut asked = server.asked("/note").into_iter();
            Ok(asked.any(|asked| asked.header("Sec-Fetch-Mode") == Some("no-cors")))
        })?;
        gate.open();
        assert!(sent(server).iter().all(|text| text == "Rash %26 fever"));
        let last = server.asked("/note").pop().unwrap();
        assert_eq!(last.header("Sec-Fetch-Site"), Some("same-origin"));
        Ok(())
    });
}

#[test]
fn the_browser_asks_before_it_leaves_until_the_server_has_said_that_it_has_the_text() {
    let gate = Gate::default();
    on_with(LONG_PAUSE, slowly(200, &gate), |page, server| {
        page.press(&selector("#open"))?;
        page.press(&field("Text"))?;
        asks_before_leaving(page, false)?;
        page.type_text("Rash")?;
        page.stays_when_asked(true);
        page.evaluate("void location.assign('/next')")?;
        // Nobody has to wait for the pause. It is on its way as soon as there is a question.
        page.wait_until("it is sent", |_| Ok(sent(server) == ["Rash"]))?;
        asks_before_leaving(page, true)?;
        gate.open();
        page.sees(&text("Saved: Rash."))?;
        asks_before_leaving(page, false)?;
        assert_eq!(sent(server), ["Rash"]);
        page.evaluate("void location.assign('/next')")?;
        page.sees(&heading("Next"))
    });
}

#[test]
fn the_browser_asks_as_long_as_the_server_is_gone() {
    on(notes(&Arc::default()), |page, _| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        write(page, "Rash")?;
        page.sees(&text(UNSAVED))?;
        asks_before_leaving(page, true)
    });
}

/// Nobody is signed in any more when the text arrives, and the page that says so is the only one that has it.
#[test]
fn the_browser_asks_before_it_closes_the_page_that_keeps_a_text() {
    let answer = |request: &Request| match (request.path(), request.method.as_str()) {
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        (_, "GET") => Answer::page(
            "Order",
            r#"<form id="order" method="post" action="/note"><label for="text">Text</label>
               <textarea id="text" name="text"></textarea><button>Send</button></form>"#,
        ),
        _ if request.value("kept").is_empty() => after_the_session(),
        _ => Answer::page("Sent", "<h1>It is sent</h1>"),
    };
    on(answer, |page, _| {
        page.tolerates("401")?;
        write(page, "Rash")?;
        asks_before_leaving(page, false)?;
        page.press(&button("Send"))?;
        page.sees(&heading("Your session has ended"))?;
        asks_before_leaving(page, true)?;
        page.press(&button("Send it again"))?;
        page.sees(&heading("It is sent"))?;
        asks_before_leaving(page, false)
    });
}

#[test]
fn what_is_no_page_of_ours_does_not_come_in_the_place_of_a_text() {
    let sent_again = AtomicU16::new(0);
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/health", _) => Answer::text("fine"),
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        (_, "GET") => note(request, ""),
        _ if request.value("kept").is_empty() => after_the_session(),
        _ if sent_again.fetch_add(1, Ordering::Relaxed) < 2 => {
            Answer::text("Not from here").with_status(403)
        }
        _ => Answer::page("Sent", "<h1>It is sent</h1>"),
    };
    on(answer, |page, server| {
        page.tolerates("401")?;
        page.tolerates("403")?;
        write(page, "Rash")?;
        page.sees(&heading("Your session has ended"))?;
        for times in 2..=3 {
            page.press(&button("Send it again"))?;
            page.wait_until("it is sent", |_| Ok(sent(server).len() == times))?;
            wait(300);
            page.sees(&heading("Your session has ended"))?;
        }
        page.press(&button("Send it again"))?;
        page.sees(&heading("It is sent"))
    });
}

#[test]
fn a_kept_note_that_is_refused_is_not_left_behind() {
    let has_ended = AtomicBool::new(true);
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/health", _) => Answer::text("fine"),
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        (_, "GET") => note(request, ""),
        _ if has_ended.swap(false, Ordering::Relaxed) => after_the_session(),
        _ => written("Rash", "Refused.").with_status(422),
    };
    on(answer, |page, server| {
        page.tolerates("401")?;
        page.tolerates("422")?;
        write(page, "Rash")?;
        page.press(&button("Send it again"))?;
        page.sees(&field("Text"))?;
        asks_before_leaving(page, true)?;
        page.press(&selector("#next"))?;
        page.sees(&text(UNSAVED))?;
        assert!(server.asked("/next").is_empty());
        assert_eq!(sent(server).last().unwrap(), "Rash");
        holds(page, "document.getElementById('text').value === 'Rash'")
    });
}

#[test]
fn a_link_does_not_lead_away_from_the_page_that_keeps_a_text() {
    for away in ["document.getElementById('next').click()", "history.back()"] {
        let status = Arc::new(AtomicU16::new(200));
        let notes = notes(&status);
        let answer = move |request: &Request| match request.method.as_str() {
            "GET" => notes(request),
            _ => after_the_session(),
        };
        on_with(LONG_PAUSE, answer, |page, server| {
            page.tolerates("401")?;
            write(page, "Rash")?;
            let others = || server.asked("/next").len() + server.asked("/").len();
            let before = others();
            page.evaluate(away)?;
            page.sees(&heading("Your session has ended"))?;
            wait(500);
            page.sees(&heading("Your session has ended"))?;
            assert_eq!(sent(server), ["Rash"]);
            assert_eq!(others(), before, "no other page is asked for");
            Ok(())
        });
    }
}

#[test]
fn a_page_that_was_asked_for_before_does_not_come_in_the_place_of_a_text() {
    for asked_for in [selector("#next"), button("Ask")] {
        let gate = Gate::default();
        let held = gate.clone();
        let notes = notes(&Arc::new(AtomicU16::new(200)));
        let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
            ("/next" | "/ask", _) => Answer::page("Late", "<h1>Late</h1>").held_back(&held),
            (_, "GET") => notes(request),
            _ => after_the_session(),
        };
        on(answer, |page, _| {
            page.tolerates("401")?;
            page.press(&selector("#open"))?;
            page.press(&asked_for)?;
            page.press(&field("Text"))?;
            page.type_text("Rash")?;
            page.sees(&heading("Your session has ended"))?;
            gate.open();
            wait(500);
            page.sees(&heading("Your session has ended"))
        });
    }
}

/// A browser that takes nothing along.
const TAKES_NOTHING: &str = "Navigator.prototype.sendBeacon = () => false;";

/// A note that the server keeps, on a page with a way to sign out.
fn kept() -> impl Fn(&Request) -> Answer + Send + Sync {
    let kept = Mutex::new(String::new());
    move |request| match (request.path(), request.method.as_str()) {
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        ("/sign-out", _) => Answer::page("Signed out", "<h1>Signed out</h1>"),
        (_, method) => {
            let mut kept = kept.lock().unwrap();
            if method == "POST" {
                *kept = request.value("text");
            }
            Answer::page(
                "Note",
                &format!(
                    r#"<h1>{} letters are saved</h1><form id="note" method="post" action="/note" data-live data-saves>
                       <label for="text">Text</label><textarea id="text" name="text">{kept}</textarea></form>
                       <form id="idle" method="post" action="/sign-out" data-idle="900" hidden></form>
                       <form method="post" action="/sign-out" data-plain><button>Sign out</button></form>"#,
                    kept.len()
                ),
            )
        }
    }
}

#[test]
fn nobody_signs_out_with_a_text_that_the_browser_does_not_take_along() {
    // Together with the name of the field it is more than a browser takes.
    let long = "a".repeat(64 * 1024);
    for (takes, words) in [(TAKES_NOTHING, "Rash"), ("", &long)] {
        on_with(&format!("{LONG_PAUSE}{takes}"), kept(), |page, server| {
            page.press(&selector("#open"))?;
            page.fill(&field("Text"), words)?;
            page.stays_when_asked(true);
            page.press(&button("Sign out"))?;
            page.sees(&heading(format!("{} letters are saved", words.len())))?;
            assert_eq!(sent(server), [words]);
            assert!(server.asked("/sign-out").is_empty(), "they have stayed");
            page.press(&button("Sign out"))?;
            page.sees(&heading("Signed out"))
        });
    }
}

#[test]
fn the_screen_does_not_wait_for_a_setting_that_the_browser_does_not_take_along() {
    let settings = |request: &Request| match request.path() {
        // The browser stays where it is, so that a test can look at the page.
        "/sign-out" => Answer::text("").with_status(204),
        _ => Answer::page(
            "Settings",
            r#"<h1>Settings</h1><form id="settings" method="post" action="/settings" data-live>
               <label for="name">Name</label><input id="name" name="name"></form>
               <form id="idle" method="post" action="/sign-out" data-idle="900" hidden></form>
               <form method="post" action="/sign-out" data-plain><button>Sign out</button></form>"#,
        ),
    };
    on_with(
        &format!("{LONG_PAUSE}{TAKES_NOTHING}"),
        settings,
        |page, server| {
            page.press(&field("Name"))?;
            page.type_text("Ward 3")?;
            page.press(&button("Sign out"))?;
            page.wait_until("they sign out", |_| {
                Ok(!server.asked("/sign-out").is_empty())
            })?;
            holds(page, "!document.querySelector('h1')")
        },
    );
}

#[test]
fn a_page_that_the_browser_brings_back_has_the_text_that_it_did_not_take_along() {
    on_with(
        &format!("{LONG_PAUSE}{TAKES_NOTHING}"),
        kept(),
        |page, server| {
            write(page, "Rash")?;
            page.evaluate(
                "dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }))",
            )?;
            holds(page, "document.body.innerText.trim() === ''")?;
            page.wait_until("the page sends it", |_| Ok(sent(server) == ["Rash"]))?;
            page.evaluate(
                "dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }))",
            )?;
            page.sees(&heading("4 letters are saved"))?;
            holds(page, "document.getElementById('text').value === 'Rash'")?;
            assert_eq!(sent(server), ["Rash"]);
            Ok(())
        },
    );
}

/// The pause after the last key is over when a test says so, by its number.
const PAUSES: &str = "{
    const { setTimeout, clearTimeout } = window;
    window.pauses = [];
    window.setTimeout = (then, pause) =>
        pause === 200 ? -pauses.push(then) : setTimeout.call(window, then, pause);
    window.clearTimeout = number =>
        number < 0 ? pauses[-number - 1] = null : clearTimeout.call(window, number);
    window.isOver = number => { const then = pauses[number]; if (then) then() };
}";

#[test]
fn what_was_typed_just_before_somebody_signs_out_is_delivered_and_only_once() {
    let gate = Gate::default();
    let answer = slowly(200, &gate);
    let answer = move |request: &Request| match (request.path(), request.value("text").as_str()) {
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        // The browser stays where it is, so that a test can look at the page.
        ("/sign-out", _) => Answer::text("").with_status(204),
        ("/note", typed) if request.method == "GET" => Answer::page(
            "Note",
            &format!(
                r#"<form id="note" method="post" action="/note" data-live data-saves>
                   <label for="text">Text</label><textarea id="text" name="text">{typed}</textarea></form>
                   <form id="idle" method="post" action="/sign-out" data-idle="900" hidden></form>
                   <form method="post" action="/sign-out" data-plain><button>Sign out</button></form>"#
            ),
        ),
        _ => answer(request),
    };
    on_with(PAUSES, answer, |page, server| {
        write(page, "a")?;
        page.evaluate("isOver(0)")?;
        page.wait_until("it is sent", |_| Ok(sent(server) == ["a"]))?;
        // This waits for the answer to that.
        page.type_text("b")?;
        page.evaluate("isOver(1)")?;
        page.type_text("c")?;
        page.press(&button("Sign out"))?;
        page.wait_until("the last letter is delivered", |_| {
            Ok(sent(server) == ["a", "abc"])
        })?;
        page.evaluate("isOver(2)")?;
        gate.open();
        wait(500);
        assert_eq!(sent(server), ["a", "abc"]);
        assert_eq!(server.asked("/sign-out").len(), 1);
        Ok(())
    });
}

#[test]
fn a_page_in_the_place_of_the_form_has_the_last_letters_as_well() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match (request.path(), request.method.as_str()) {
            ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
            (_, "POST") => {
                let kept = format!("<h1>Signed out with {}</h1>", request.value("text"));
                let answer = Answer::page("Signed out", &kept).with_status(401);
                match request.value("text").as_str() {
                    "Ra" => answer.held_back(&gate),
                    _ => answer,
                }
            }
            _ => note(request, ""),
        }
    };
    on(answer, |page, server| {
        page.tolerates("401")?;
        write(page, "Ra")?;
        page.wait_until("it is sent", |_| Ok(!sent(server).is_empty()))?;
        page.type_text("sh")?;
        gate.open();
        page.sees(&heading("Signed out with Rash"))
    });
}

#[test]
fn a_page_that_keeps_a_text_has_what_was_written_while_the_text_was_on_its_way() {
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        (_, "GET") => note(request, ""),
        _ if request.value("text") == "Rash" => keeps("Rash").held_back(&held),
        _ => keeps(&request.value("text")),
    };
    on_with(LONG_PAUSE, answer, |page, server| {
        page.tolerates("401")?;
        write(page, "Rash")?;
        page.evaluate("document.getElementById('save').click()")?;
        page.wait_until("it is sent", |_| Ok(!sent(server).is_empty()))?;
        page.type_text("es")?;
        gate.open();
        page.sees(&heading("Your session has ended"))?;
        holds(
            page,
            "document.querySelector('[data-keeps]').value === 'Rashes'",
        )
    });
}

#[test]
fn a_form_that_is_looked_over_keeps_the_last_letters_as_well() {
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/person">Open</a>"#),
        (_, "GET") => Answer::page(
            "Person",
            r#"<form id="person" method="post" action="/person" data-live="/check">
               <input type="hidden" name="kept" value="true">
               <label for="text">Text</label><input id="text" name="text"></form>"#,
        ),
        _ if request.value("text") == "Ra" => keeps("Ra").held_back(&held),
        _ => keeps(&request.value("text")),
    };
    on(answer, |page, server| {
        page.tolerates("401")?;
        write(page, "Ra")?;
        page.wait_until("it is looked over", |_| {
            Ok(!server.asked("/check").is_empty())
        })?;
        page.type_text("sh")?;
        gate.open();
        page.sees(&heading("Your session has ended"))?;
        holds(
            page,
            "document.querySelector('[data-keeps]').value === 'Rash'",
        )
    });
}

#[test]
fn nobody_is_asked_and_nothing_is_kept_when_the_time_is_over() {
    let answer = |request: &Request| match (request.path(), request.method.as_str()) {
        ("/", _) => Answer::page("Home", r#"<a id="open" href="/note">Open</a>"#),
        ("/sign-out", _) => Answer::leads_to("/"),
        (_, method) => {
            let typed = request.value("text");
            let page = format!(
                r#"<form id="note" method="post" action="/note" data-live data-saves>
                   <label for="text">Text</label><textarea id="text" name="text">{typed}</textarea></form>
                   <form id="idle" method="post" action="/sign-out" data-idle="3" hidden></form>"#
            );
            let status = if method == "POST" { 422 } else { 200 };
            Answer::page("Note", &page).with_status(status)
        }
    };
    on(answer, |page, server| {
        page.tolerates("422")?;
        write(page, "Rash")?;
        page.wait_until("the room is empty", |_| {
            Ok(!server.asked("/sign-out").is_empty())
        })?;
        page.sees(&selector("#open"))?;
        wait(300);
        assert_eq!(sent(server), ["Rash"]);
        Ok(())
    });
}

/// Somebody presses `Save` and goes on. The page that comes back is the note itself, and that is no question.
#[test]
fn a_note_that_was_saved_is_not_called_unfinished_on_the_next_page() {
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match (request.path(), request.method.as_str()) {
        ("/note", "POST") => note(request, "Saved.").held_back(&held),
        ("/note", _) => note(request, ""),
        ("/health", _) => Answer::text("fine"),
        _ => Answer::page(
            "Next",
            r#"<div id="connection" role="alert" data-connection="/health">
               <template data-state="unfinished">Not finished.</template></div><main id="main"><h1>Next</h1>
               <a id="open" href="/note">Open</a></main>"#,
        ),
    };
    on(answer, |page, server| {
        page.press(&selector("#open"))?;
        page.press(&button("Save"))?;
        page.wait_until("it is sent", |_| Ok(sent(server).len() == 1))?;
        page.press(&selector("#next"))?;
        page.sees(&heading("Next"))?;
        gate.open();
        page.wait_until("the page comes anew", |_| {
            Ok(server.asked("/next").len() == 2)
        })?;
        page.does_not_see(&text("Not finished."))
    });
}
