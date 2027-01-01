use std::sync::atomic::{AtomicU16, Ordering};

use openrunic_browser_tests::{button, selector, text};

use crate::support::{Answer, Gate, Request, has_focus, holds, is_loaded_anew, on, wait};

const BANNER: &str = r#"<div id="connection" role="alert" data-connection="/health">
    <template data-state="offline"><p>Nothing answers.</p><button type="button" data-check>Look again</button></template>
    <template data-state="degraded"><p>The server cannot work.</p><button type="button" data-check>Look again</button></template>
    </div><main id="main" tabindex="-1"><h1>Home</h1></main>"#;

const STATE: &str = "document.getElementById('connection').dataset.status";

/// The server says how it is with this status. Zero is for one that says nothing.
static HEALTH: AtomicU16 = AtomicU16::new(200);

#[test]
fn the_page_says_how_the_server_is_and_a_button_asks_at_once() {
    let answer = |request: &Request| match request.path() {
        "/health" => match HEALTH.load(Ordering::Relaxed) {
            0 => Answer::silence(),
            302 => Answer::leads_to("/"),
            status => Answer::text("").with_status(status),
        },
        _ => Answer::page("Home", BANNER),
    };
    on(answer, |page, server| {
        page.tolerates("503")?;
        page.tolerates("502")?;
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.wait_until("it is asked", |_| Ok(!server.asked("/health").is_empty()))?;
        wait(200);
        holds(page, &format!("{STATE} === undefined"))?;
        let asked = &server.asked("/health")[0];
        assert_eq!(asked.header("X-Openrunic-Unasked"), Some("1"));
        for (status, state, words) in [
            (503, "degraded", "The server cannot work."),
            (0, "offline", "Nothing answers."),
            (503, "degraded", "The server cannot work."),
            (302, "offline", "Nothing answers."),
            (502, "offline", "Nothing answers."),
        ] {
            HEALTH.store(status, Ordering::Relaxed);
            let is_shown = page.count(&button("Look again"))? > 0;
            if is_shown {
                page.press(&button("Look again"))?;
            } else {
                page.evaluate("dispatchEvent(new Event('online'))")?;
            }
            holds(page, &format!("{STATE} === '{state}'"))?;
            // Whoever has pressed it can press it again.
            holds(
                page,
                &format!("document.activeElement.hasAttribute('data-check') === {is_shown}"),
            )?;
            page.sees(&text(words))?;
            holds(
                page,
                "document.querySelectorAll('#connection > p').length === 1",
            )?;
        }
        HEALTH.store(200, Ordering::Relaxed);
        page.press(&button("Look again"))?;
        page.does_not_see(&text("Nothing answers."))?;
        has_focus(page, "main")?;
        holds(page, &format!("{STATE} === undefined"))?;
        holds(
            page,
            "document.querySelectorAll('#connection > *').length === 2",
        )
    });
}

#[test]
fn a_server_that_says_nothing_for_long_counts_as_gone() {
    let answer = |request: &Request| match request.path() {
        "/health" => Answer::text("fine").after(8000),
        _ => Answer::page("Home", BANNER),
    };
    on(answer, |page, _| {
        page.does_not_see(&text("Nothing answers."))?;
        page.sees(&text("Nothing answers."))
    });
}

#[test]
fn the_banner_stays_as_it_is_when_the_page_changes_around_it() {
    let answer = |request: &Request| match request.path() {
        "/health" => Answer::text("").with_status(503),
        path => Answer::page(
            "Home",
            &format!(r#"{BANNER}<a href="/next">Next</a><p>{path}</p>"#),
        ),
    };
    on(answer, |page, _| {
        page.tolerates("503")?;
        page.sees(&text("The server cannot work."))?;
        page.evaluate("void (window.words = document.querySelector('#connection > p'))")?;
        page.press(&selector("a"))?;
        page.sees(&text("/next"))?;
        holds(page, "words === document.querySelector('#connection > p')")
    });
}

#[test]
fn a_change_that_got_no_answer_is_said_even_where_a_page_has_no_words_for_it() {
    let answer = |request: &Request| match request.path() {
        "/health" => Answer::text("fine"),
        "/save" => Answer::silence(),
        _ => Answer::page(
            "Home",
            &format!(r#"{BANNER}<form method="post" action="/save"><button>Save</button></form>"#),
        ),
    };
    on(answer, |page, _| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.press(&button("Save"))?;
        page.sees(&text("The server cannot work."))?;
        holds(page, &format!("{STATE} === 'unanswered'"))
    });
}

#[test]
fn a_page_without_a_banner_leaves_an_answer_that_never_came_to_the_browser() {
    let answer = |request: &Request| match request.path() {
        "/next" if request.header("Sec-Fetch-Dest") == Some("document") => {
            Answer::page("Next", "<h1>Next</h1>")
        }
        "/next" => Answer::silence(),
        _ => Answer::page("Home", r#"<a href="/next">Next</a>"#),
    };
    on(answer, |page, _| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.press(&selector("a"))?;
        page.arrives_at("/next")?;
        is_loaded_anew(page)
    });
}

#[test]
fn the_last_question_about_the_server_counts_and_not_the_slowest_answer() {
    let gate = Gate::default();
    let asked = AtomicU16::new(0);
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/health" => match asked.fetch_add(1, Ordering::Relaxed) {
                0 => Answer::text("fine").held_back(&gate),
                _ => Answer::text("").with_status(503),
            },
            _ => Answer::page("Home", BANNER),
        }
    };
    on(answer, |page, server| {
        page.tolerates("503")?;
        page.wait_until("the first question", |_| {
            Ok(server.asked("/health").len() == 1)
        })?;
        page.evaluate("dispatchEvent(new Event('online'))")?;
        page.sees(&text("The server cannot work."))?;
        gate.open();
        wait(300);
        page.sees(&text("The server cannot work."))
    });
}
