use openrunic_browser_tests::{button, exactly, field, heading, link, selector, text};

use crate::support::{Answer, Gate, Request, has_focus, holds, on, starts, wait};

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

#[test]
fn the_next_question_can_be_begun_before_the_answer_to_this_one() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/ask" => Answer::in_pieces(&[(0, BEGUN)]).held_back(&gate),
            _ => assistant(request),
        }
    };
    on(answer, |page, server| {
        page.press(&selector("#question"))?;
        page.type_text("When is it?")?;
        page.press_key("Enter")?;
        page.wait_until("the question", |_| Ok(!server.asked("/ask").is_empty()))?;
        page.type_text(" And where?")?;
        gate.open();
        page.sees(&selector("#q1"))?;
        holds(
            page,
            "document.getElementById('question').value === 'When is it? And where?'",
        )
    });
}

/// The button cannot be pressed without a question, so it loses the focus when the field is empty again.
#[test]
fn whoever_presses_the_button_writes_the_next_question_in_the_same_field() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::in_pieces(&[(0, BEGUN)]),
        _ => Answer::page(
            "Assistant",
            r##"<h1>Assistant</h1><div id="messages"></div>
                <form id="ask" method="post" action="/ask" data-stream><label for="question">Question</label>
                <textarea id="question" name="question"></textarea>
                <div><button type="button" data-stop hidden>Stop</button>
                <button data-needs="#question">Ask</button></div></form>"##,
        ),
    };
    on(answer, |page, _| {
        page.press(&selector("#question"))?;
        page.type_text("When is it?")?;
        page.press(&button("Ask"))?;
        page.sees(&selector("#q1"))?;
        page.sees_disabled(&button("Ask"))?;
        has_focus(page, "question")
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

/// An assistant beside a page: the conversation and its form are kept while the page changes. One page has no place for
/// it, and one has the place and cannot say what belongs there.
fn beside(request: &Request) -> Answer {
    let panel = r#"<div id="panel" data-keep><div id="messages"></div>
        <form id="ask" method="post" action="/ask" data-stream><label for="question">Question</label>
        <textarea id="question" name="question" data-enter></textarea>
        <button id="send">Ask</button><button type="button" id="stop" data-stop hidden>Stop</button></form></div>"#;
    let panel = match request.path() {
        "/alone" => "",
        "/unknown" => r#"<div id="panel" data-keep></div>"#,
        _ => panel,
    };
    Answer::page(
        "Assistant",
        &format!(
            r#"<h1>{}</h1> <a href="/other">Other</a> <a href="/alone">Alone</a>
               <a href="/unknown">Unknown</a>{panel}"#,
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
fn an_answer_goes_on_beside_a_page_that_cannot_say_what_belongs_there() {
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
        page.press(&link("Unknown"))?;
        page.sees(&heading("/unknown"))?;
        page.sees(&button("Stop"))?;
        gate.open();
        page.sees(&text(exactly("On Monday")))?;
        page.press(&link("Other"))?;
        page.sees(&heading("/other"))?;
        page.sees(&text(exactly("On Monday")))?;
        // Whoever begins on such a page has nothing beside it, and gets it with the next one.
        page.open("/unknown")?;
        starts(page)?;
        page.does_not_see(&button("Ask"))?;
        page.press(&link("Other"))?;
        page.sees(&button("Ask"))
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

/// An assistant below a form that somebody fills in, as on a phone. What they add to the list there is nowhere but on the
/// screen, and neither is a payment, which is looked over while they type.
fn beside_a_form(request: &Request) -> Answer {
    let added = match request.path() {
        "/add" => "<p>Vitamin D</p>",
        _ => "",
    };
    let amount = request.value("amount");
    let left = if amount.is_empty() {
        String::new()
    } else {
        format!("Left to pay after {amount}")
    };
    Answer::page(
        "Orders",
        &format!(
            r#"<div id="connection" role="alert" data-connection="/health">
               <template data-state="degraded">No answer came.</template>
               <template data-state="held-back">It was another page.</template></div>
               <h1>Orders</h1><a href="/orders">Begin again</a>
               <label for="aloud">Read aloud</label> <input id="aloud" type="checkbox">
               <form method="post" action="/add"><label for="reason">Reason</label>
               <input id="reason" name="reason">{added}<button>Add</button></form>
               <form id="payment" method="post" action="/payments" data-live="/payments">
               <label for="amount">Amount</label><input id="amount" name="amount" value="{amount}">
               <p role="status">{left}</p></form><div class="tall"></div>
               <form method="post" action="/ask" data-stream><label for="question">Question</label>
               <textarea id="question" name="question"></textarea><button>Ask</button></form>"#
        ),
    )
}

/// Whoever has asked at the end of a long page sees what is said at its beginning.
const SAYS_IT_IN_THE_WINDOW: &str =
    "document.getElementById('connection').getBoundingClientRect().top >= 0";

#[test]
fn a_page_in_answer_to_a_question_takes_nothing_away_that_is_only_on_the_screen() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::page("Busy", "<h1>Too many questions</h1>").with_status(429),
        "/health" => Answer::text("fine"),
        _ => beside_a_form(request),
    };
    on(answer, |page, server| {
        page.tolerates("429")?;
        page.fill(&field("Reason"), "Itching")?;
        page.fill(&field("Question"), "When")?;
        page.press(&button("Ask"))?;
        // The server is there, so nobody is told that it is not.
        page.sees(&text("It was another page."))?;
        holds(page, SAYS_IT_IN_THE_WINDOW)?;
        page.does_not_see(&text("No answer came."))?;
        holds(
            page,
            "document.getElementById('reason').value === 'Itching'",
        )?;
        holds(page, "document.getElementById('question').value === 'When'")?;
        page.press(&button("Add"))?;
        page.sees(&text("Vitamin D"))?;
        holds(page, "document.getElementById('reason').value === ''")?;
        page.press(&button("Ask"))?;
        page.wait_until("it is asked", |_| Ok(server.asked("/ask").len() == 2))?;
        wait(300);
        page.sees(&text("Vitamin D"))?;
        // Nothing is lost with a page that can be asked for again, and nobody sends a switch that stands in no form.
        page.press(&link("Begin again"))?;
        page.does_not_see(&text("Vitamin D"))?;
        page.press(&field("Read aloud"))?;
        page.press(&button("Ask"))?;
        page.sees(&heading("Too many questions"))
    });
}

/// A form that is looked over at its own address gets the page for what was typed, as a payment does. The field says the
/// same as the page then, and no address brings it again.
#[test]
fn a_page_in_answer_to_a_question_takes_no_payment_away_that_was_looked_over() {
    let answer = |request: &Request| match request.path() {
        "/ask" => Answer::page("Sign in", "<h1>Sign in</h1>").with_status(401),
        "/health" => Answer::text("fine"),
        _ => beside_a_form(request),
    };
    on(answer, |page, server| {
        page.tolerates("401")?;
        page.fill(&field("Amount"), "40")?;
        page.sees(&text("Left to pay after 40"))?;
        page.fill(&field("Question"), "When")?;
        page.press(&button("Ask"))?;
        page.sees(&text("It was another page."))?;
        holds(page, "document.getElementById('amount').value === '40'")?;
        page.press(&link("Begin again"))?;
        page.does_not_see(&text("Left to pay after 40"))?;
        // It is looked over as well when somebody was in the field and has typed nothing.
        let looked_over = server.asked("/payments").len();
        page.press(&field("Amount"))?;
        page.press(&field("Question"))?;
        page.wait_until("it is looked over", |_| {
            Ok(server.asked("/payments").len() > looked_over)
        })?;
        wait(300);
        page.press(&button("Ask"))?;
        page.sees(&heading("Sign in"))
    });
}

#[test]
fn what_is_no_page_of_ours_takes_nothing_away_either_that_was_typed_after_it_came() {
    for answer_to_it in [
        Answer::text("Too long").with_status(413),
        Answer::foreign_page("<h1>Pay for this network</h1>"),
        Answer::silence(),
    ] {
        let answer = move |request: &Request| match request.path() {
            "/ask" => answer_to_it.clone(),
            "/health" => Answer::text("fine"),
            _ => beside_a_form(request),
        };
        on(answer, |page, server| {
            page.tolerates("413")?;
            page.tolerates("ERR_EMPTY_RESPONSE")?;
            page.fill(&field("Question"), "When")?;
            page.press(&button("Ask"))?;
            page.sees(&text("No answer came."))?;
            holds(page, SAYS_IT_IN_THE_WINDOW)?;
            page.fill(&field("Reason"), "Itching")?;
            page.press(&button("Ask"))?;
            page.wait_until("it is asked", |_| Ok(server.asked("/ask").len() == 2))?;
            wait(300);
            holds(
                page,
                "document.getElementById('reason')?.value === 'Itching'",
            )?;
            holds(page, "document.getElementById('question').value === 'When'")
        });
    }
}

/// An assistant that opens and closes with the pieces of an answer. Closed it is still there, with what was said and with
/// what somebody has begun to write.
fn panel(request: &Request) -> Answer {
    let ask = r#"<div id="messages" data-keep></div>
        <form id="ask" method="post" action="/ask" data-stream><label for="question">Question</label>
        <textarea id="question" name="question" data-enter></textarea>
        <button>Ask</button><button type="button" data-stop hidden>Stop</button></form>"#;
    let place = match request.path() {
        "/open" => format!(
            r#"<aside id="aside" data-panel tabindex="-1" aria-label="Assistant">{ask}
               <form method="post" action="/close" data-stream><button data-close>Close</button></form></aside>"#
        ),
        "/close" => format!(r#"<aside id="aside" hidden>{ask}</aside>"#),
        _ => {
            return Answer::page(
                "Chart",
                r#"<h1>Chart</h1><form method="post" action="/open" data-stream><button>Assistant</button></form>
                   <div id="beside" data-keep><div id="place"></div></div>"#,
            );
        }
    };
    let piece = format!(r##"<template data-into="#place" data-how="replace">{place}</template>"##);
    Answer::in_pieces(&[(0, &piece)])
}

#[test]
fn an_answer_goes_on_while_its_panel_is_closed_and_is_whole_when_it_is_open_again() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/ask" => {
                let rest =
                    r##"<template data-into="#words" data-how="append"> at nine</template>"##;
                let more =
                    r##"<template data-into="#words" data-how="append">On Monday</template>"##;
                Answer::in_pieces(&[(0, BEGUN), (0, IF_IT_ENDS), (500, more), (0, rest)])
                    .held_back(&gate)
            }
            _ => panel(request),
        }
    };
    on(answer, |page, _| {
        page.press(&button("Assistant"))?;
        page.fill(&field("Question"), "When")?;
        page.press_key("Enter")?;
        holds(page, HAS_BEGUN)?;
        page.type_text("And then")?;
        page.press(&button("Close"))?;
        page.does_not_see(&selector("#aside"))?;
        holds(
            page,
            "document.getElementById('words')?.textContent === 'On Monday'",
        )?;
        page.press(&button("Assistant"))?;
        page.sees(&text(exactly("On Monday")))?;
        // It can still be stopped, and what was begun to be asked next is still there.
        page.sees(&button("Stop"))?;
        holds(
            page,
            "document.getElementById('question').value === 'And then'",
        )?;
        gate.open();
        page.sees(&text(exactly("On Monday at nine")))?;
        page.does_not_see(&button("Stop"))?;
        page.does_not_see(&text("Stopped."))?;
        page.does_not_see(&text("Broken off."))
    });
}

#[test]
fn a_panel_that_was_closed_does_not_open_when_the_rest_of_an_answer_comes_later() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/open" => {
                let place = r##"<template data-into="#place" data-how="replace"><aside id="aside" data-panel
                    tabindex="-1" aria-label="Assistant"><form method="post" action="/close" data-stream>
                    <button data-close>Close</button></form></aside></template>"##;
                Answer::in_pieces(&[(0, place), (0, place)]).held_back(&gate)
            }
            _ => panel(request),
        }
    };
    on(answer, |page, _| {
        page.press(&button("Assistant"))?;
        page.press(&button("Close"))?;
        page.does_not_see(&selector("#aside"))?;
        gate.open();
        wait(300);
        page.does_not_see(&selector("#aside"))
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
