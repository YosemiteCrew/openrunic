use openrunic_browser_tests::{button, exactly, heading, link, selector, text};

use crate::support::{Answer, Gate, Request, has_focus, holds, on, wait};

/// An assistant, with what was said so far.
fn assistant(request: &Request) -> Answer {
    Answer::page(
        "Assistant",
        &format!(
            r#"<h1>{}</h1> <a href="/other">Other</a>
               <div id="messages" data-keep role="log" aria-live="off"><p id="old">Hello.</p></div>
               <form id="ask" method="post" action="/ask" data-stream><label for="question">Question</label>
               <textarea id="question" name="question" data-enter></textarea>
               <button id="send">Ask</button><button type="button" id="stop" data-stop hidden>Stop</button></form>"#,
            request.path()
        ),
    )
}

/// The first piece shows the question and an answer that has begun.
const BEGUN: &str = r##"<template data-into="#messages" data-how="append"><p id="q1">When is it?</p>
    <article id="a1"><p id="words"></p></article></template>"##;

const SAID: &str = "document.getElementById('messages').innerText.replace(/\\s+/g, ' ').trim()";

#[test]
fn an_answer_is_shown_while_it_is_written() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::in_pieces(&[
            (0, BEGUN),
            // A piece can be cut in two anywhere, also inside of a letter that takes two bytes.
            (
                100,
                "<template data-into=\"#words\" data-how=\"append\">On Mon",
            ),
            (400, "day</template>"),
            (
                400,
                r##"<template data-into="#words" data-how="append"> at nine</template>"##,
            ),
            (
                600,
                r##"<template data-into="#a1" data-how="replace"><p id="words">On Monday at nine.</p>
                <p id="source">Schedule</p></template>"##,
            ),
        ]),
        _ => assistant(request),
    };
    on(answer, |page, server| {
        page.press(&selector("#question"))?;
        page.type_text("When is it?")?;
        page.press_key("Enter")?;
        page.sees(&button("Stop"))?;
        page.sees(&text(exactly("On Monday")))?;
        page.sees(&text(exactly("On Monday at nine")))?;
        page.sees(&text(exactly("On Monday at nine.")))?;
        page.sees(&text("Schedule"))?;
        page.does_not_see(&button("Stop"))?;
        holds(
            page,
            &format!("{SAID} === 'Hello. When is it? On Monday at nine. Schedule'"),
        )?;
        holds(page, "document.getElementById('question').value === ''")?;
        has_focus(page, "question")?;
        let asked = &server.asked("/ask")[0];
        assert_eq!(asked.body, "question=When+is+it%3F");
        assert_eq!(asked.header("X-Openrunic-Stream"), Some("1"));
        // The conversation is not on the page the server has, and stays.
        page.press(&link("Other"))?;
        page.sees(&heading("/other"))?;
        holds(
            page,
            &format!("{SAID} === 'Hello. When is it? On Monday at nine. Schedule'"),
        )
    });
}

/// What the page has to say before anybody has asked goes away with the first question, and the page is shorter then.
#[test]
fn a_question_is_in_the_window_also_when_it_was_asked_from_the_end_of_the_page() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::in_pieces(&[(
            0,
            r##"<template data-into="#intro" data-how="replace"></template><template data-into="#turns"
                data-how="append"><li id="q1">When is it?</li></template><template data-into="#q1"
                data-how="append"><p>On Monday.</p></template>"##,
        )]),
        _ => Answer::page(
            "Assistant",
            r##"<h1>Assistant</h1><div id="intro"><p class="tall">What can I ask?</p></div><ol id="turns"></ol>
                <form method="post" action="/ask#turns" data-stream><label for="question">Question</label>
                <textarea id="question" name="question"></textarea><p class="tall">What this can do</p>
                <button>Ask</button></form>"##,
        ),
    };
    on(answer, |page, _| {
        page.fill(&selector("#question"), "When is it?")?;
        page.evaluate("scrollTo(0, document.body.scrollHeight)")?;
        page.press(&button("Ask"))?;
        page.sees(&text("On Monday."))?;
        holds(
            page,
            "Math.round(document.getElementById('q1').getBoundingClientRect().top) === 0",
        )
    });
}

/// What is said when an answer ends before it is complete.
const IF_IT_ENDS: &str = r##"<template data-into="#a1" data-how="append" data-when="stopped"><p>Stopped.</p></template>
    <template data-into="#a1" data-how="append" data-when="lost"><p>Broken off.</p></template>"##;

/// The rest of an answer, which nobody waits for any more.
const TOO_LATE: &str = r##"<template data-into="#words" data-how="append">Too late</template>"##;

/// The answer has begun, and has nothing to show yet.
const HAS_BEGUN: &str = "document.getElementById('a1') !== null";

#[test]
fn an_answer_can_be_stopped() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/ask" => {
                Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (0, TOO_LATE)]).held_back(&gate)
            }
            _ => assistant(request),
        }
    };
    on(answer, |page, _| {
        page.press(&selector("#question"))?;
        page.type_text("When")?;
        page.press(&button("Ask"))?;
        holds(page, HAS_BEGUN)?;
        page.press(&button("Stop"))?;
        page.sees(&text("Stopped."))?;
        gate.open();
        wait(300);
        page.does_not_see(&text("Too late"))?;
        page.does_not_see(&text("Broken off."))?;
        page.does_not_see(&button("Stop"))?;
        has_focus(page, "question")
    });
}

#[test]
fn an_answer_that_breaks_off_says_so() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (300, "")]).broken_off(),
        _ => assistant(request),
    };
    on(answer, |page, _| {
        page.tolerates("ERR_INCOMPLETE_CHUNKED_ENCODING")?;
        page.press(&selector("#question"))?;
        page.type_text("When")?;
        page.press(&button("Ask"))?;
        page.sees(&text("Broken off."))?;
        page.does_not_see(&text("Stopped."))?;
        page.does_not_see(&button("Stop"))
    });
}

#[test]
fn a_new_question_ends_the_answer_to_the_one_before() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.body.as_str() {
            "question=one" => {
                Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (0, TOO_LATE)]).held_back(&gate)
            }
            "question=two" => Answer::in_pieces(&[(
                0,
                r##"<template data-into="#messages" data-how="append"><p id="a2">Second</p></template>"##,
            )]),
            _ => assistant(request),
        }
    };
    on(answer, |page, _| {
        page.press(&selector("#question"))?;
        page.type_text("one")?;
        page.press_key("Enter")?;
        holds(page, HAS_BEGUN)?;
        page.type_text("two")?;
        page.press_key("Enter")?;
        page.sees(&text("Second"))?;
        page.sees(&text("Stopped."))?;
        gate.open();
        wait(300);
        page.does_not_see(&text("Too late"))
    });
}

#[test]
fn whoever_goes_to_another_page_ends_the_answer() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/ask" => {
                Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (0, TOO_LATE)]).held_back(&gate)
            }
            _ => assistant(request),
        }
    };
    on(answer, |page, _| {
        page.press(&selector("#question"))?;
        page.type_text("When")?;
        page.press_key("Enter")?;
        holds(page, HAS_BEGUN)?;
        page.press(&link("Other"))?;
        page.sees(&heading("/other"))?;
        page.sees(&text("Stopped."))?;
        page.does_not_see(&button("Stop"))?;
        gate.open();
        wait(300);
        page.does_not_see(&text("Too late"))
    });
}

/// An assistant beside a page: the conversation and its form are kept while the page changes.
fn beside(request: &Request) -> Answer {
    let panel = r#"<div id="panel" data-keep><div id="messages"></div>
        <form id="ask" method="post" action="/ask" data-stream><label for="question">Question</label>
        <textarea id="question" name="question" data-enter></textarea>
        <button id="send">Ask</button><button type="button" id="stop" data-stop hidden>Stop</button></form></div>"#;
    let panel = if request.path() == "/alone" {
        ""
    } else {
        panel
    };
    Answer::page(
        "Assistant",
        &format!(
            r#"<h1>{}</h1> <a href="/other">Other</a> <a href="/alone">Alone</a>{panel}"#,
            request.path()
        ),
    )
}

#[test]
fn an_answer_goes_on_beside_the_next_page_when_its_form_is_kept() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/ask" => {
                let rest =
                    r##"<template data-into="#words" data-how="append">On Monday</template>"##;
                Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (0, rest)]).held_back(&gate)
            }
            _ => beside(request),
        }
    };
    on(answer, |page, _| {
        page.press(&selector("#question"))?;
        page.type_text("When")?;
        page.press_key("Enter")?;
        holds(page, HAS_BEGUN)?;
        page.type_text("And then")?;
        page.press(&link("Other"))?;
        page.sees(&heading("/other"))?;
        page.sees(&button("Stop"))?;
        page.does_not_see(&text("Stopped."))?;
        gate.open();
        page.sees(&text(exactly("On Monday")))?;
        page.does_not_see(&button("Stop"))?;
        holds(
            page,
            "document.getElementById('question').value === 'And then'",
        )
    });
}

#[test]
fn an_answer_ends_with_the_page_that_has_no_place_for_it() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/ask" => {
                Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (0, TOO_LATE)]).held_back(&gate)
            }
            _ => beside(request),
        }
    };
    on(answer, |page, _| {
        page.press(&selector("#question"))?;
        page.type_text("When")?;
        page.press_key("Enter")?;
        holds(page, HAS_BEGUN)?;
        page.press(&link("Alone"))?;
        page.sees(&heading("/alone"))?;
        // There is an assistant again, and nothing arrives there that somebody could stop.
        page.press(&link("Other"))?;
        page.sees(&heading("/other"))?;
        page.does_not_see(&button("Stop"))?;
        gate.open();
        wait(300);
        page.does_not_see(&text("Too late"))
    });
}

#[test]
fn an_answer_that_is_a_page_is_shown_like_any_other() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::page("Busy", "<h1>Too many questions</h1>").with_status(429),
        _ => assistant(request),
    };
    on(answer, |page, _| {
        page.tolerates("429")?;
        page.press(&selector("#question"))?;
        page.type_text("When")?;
        page.press_key("Enter")?;
        page.sees(&heading("Too many questions"))
    });
}

#[test]
fn nothing_is_asked_with_an_empty_field_and_shift_makes_a_new_line() {
    on(assistant, |page, server| {
        page.press(&selector("#question"))?;
        page.press_key("Enter")?;
        page.type_text(" ")?;
        page.press_key("Enter")?;
        page.press_key("Shift+Enter")?;
        page.type_text("a")?;
        // Letters are being put together out of several, and Enter takes the ones that are offered.
        page.evaluate(
            "document.getElementById('question').dispatchEvent(new KeyboardEvent('keydown',
                { key: 'Enter', isComposing: true, bubbles: true, cancelable: true }))",
        )?;
        holds(
            page,
            "document.getElementById('question').value === ' \\na'",
        )?;
        assert_eq!(server.asked("/ask").len(), 0);
        Ok(())
    });
}
