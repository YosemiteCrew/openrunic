use std::sync::atomic::{AtomicUsize, Ordering};

use openrunic_browser_tests::{button, exactly, heading, selector, text};

use crate::support::{
    Answer, Gate, Request, has_focus, holds, is_loaded_anew, is_said, look_away, on, wait,
};

/// A board that knows how often it was asked for.
fn board(count: usize) -> Answer {
    Answer::page(
        &format!("Board {count}"),
        &format!(
            r#"<h1>Time {count}</h1><label for="note">Note</label><input id="note">
               <section id="board" data-every="1"><p id="times">Asked {count}</p></section>"#
        ),
    )
}

fn counted() -> impl Fn(&Request) -> Answer + Send + Sync + 'static {
    let asked = AtomicUsize::new(0);
    move |_| board(asked.fetch_add(1, Ordering::Relaxed) + 1)
}

#[test]
fn a_part_of_the_page_brings_itself_up_to_date_and_disturbs_nobody() {
    on(counted(), |page, server| {
        page.press(&selector("#note"))?;
        page.type_text("Cou")?;
        page.sees(&text(exactly("Asked 3")))?;
        page.sees(&heading("Time 1"))?;
        holds(page, "document.title === 'Board 1'")?;
        holds(page, "document.getElementById('note').value === 'Cou'")?;
        has_focus(page, "note")?;
        is_said(page, "")?;
        let asked = server.asked("/");
        assert_eq!(asked[0].header("X-Openrunic-Unasked"), None);
        assert_eq!(asked[1].header("X-Openrunic-Unasked"), Some("1"));
        Ok(())
    });
}

#[test]
fn nothing_is_asked_while_nobody_looks_and_at_once_when_somebody_does() {
    on(counted(), |page, server| {
        look_away(page, true)?;
        wait(200);
        let asked = server.asked("/").len();
        wait(2500);
        assert_eq!(server.asked("/").len(), asked);
        look_away(page, false)?;
        page.wait_until("it is asked", |_| Ok(server.asked("/").len() > asked))
    });
}

#[test]
fn a_board_keeps_what_it_has_when_the_server_cannot_answer() {
    let asked = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/health" => Answer::text("fine"),
        _ => match asked.fetch_add(1, Ordering::Relaxed) {
            0 => board(1),
            1 => {
                Answer::page("Trouble", r#"<section id="board">Trouble</section>"#).with_status(500)
            }
            2 => Answer::silence(),
            _ => board(4),
        },
    };
    on(answer, |page, server| {
        page.tolerates("500")?;
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.wait_until(
            "two answers of no use",
            |_| Ok(server.asked("/").len() == 3),
        )?;
        page.sees(&text(exactly("Asked 1")))?;
        page.sees(&text(exactly("Asked 4")))
    });
}

#[test]
fn a_page_that_has_no_board_any_more_is_shown_as_a_whole() {
    let asked = AtomicUsize::new(0);
    let answer = move |_: &Request| match asked.fetch_add(1, Ordering::Relaxed) {
        0 => board(1),
        _ => Answer::page("Closed", "<h1>Closed for today</h1>"),
    };
    on(answer, |page, _| {
        page.sees(&heading("Closed for today"))?;
        page.does_not_see(&selector("#board"))?;
        holds(page, "document.title === 'Closed' && isTheSame")
    });
}

#[test]
fn a_board_nobody_is_signed_in_for_any_more_leads_to_sign_in() {
    let asked = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/sign-in" => Answer::page("Sign in", "<h1>Sign in</h1>"),
        _ => match asked.fetch_add(1, Ordering::Relaxed) {
            0 => board(1),
            _ => Answer::leads_to("/sign-in"),
        },
    };
    on(answer, |page, _| {
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        page.arrives_at("/sign-in")
    });
}

#[test]
fn a_message_goes_by_itself_and_waits_for_whoever_reads_it() {
    let body = r#"<div id="messages" role="status">
        <p id="one" data-dismiss-after="1">Saved.</p>
        <p id="two" data-dismiss-after="1">Sent. <button id="undo">Undo</button></p></div>"#;
    on(
        move |_| Answer::page("Messages", body),
        |page, _| {
            page.focus(&selector("#undo"))?;
            page.does_not_see(&selector("#one"))?;
            wait(1500);
            page.sees(&selector("#two"))?;
            page.evaluate("document.activeElement.blur()")?;
            page.does_not_see(&selector("#two"))
        },
    );
}

/// Writes down everything a board has said.
const HISTORY: &str = "void (window.said = [], new MutationObserver(() =>
    said.push(document.getElementById('times').textContent)
).observe(document.body, { subtree: true, childList: true, characterData: true }))";

#[test]
fn a_board_does_not_go_back_to_what_was_asked_before_somebody_changed_something() {
    let gate = Gate::default();
    let asked = AtomicUsize::new(0);
    let answer = {
        let gate = gate.clone();
        move |request: &Request| {
            if request.path() == "/done" {
                return Answer::leads_to("/");
            }
            let count = asked.fetch_add(1, Ordering::Relaxed) + 1;
            let board = Answer::page(
                "Board",
                &format!(
                    r#"<form method="post" action="/done"><button>Done</button></form>
                       <section id="board" data-every="1"><p id="times">Asked {count}</p></section>"#
                ),
            );
            match count {
                2 => board.held_back(&gate),
                _ => board,
            }
        }
    };
    on(answer, |page, server| {
        page.evaluate(HISTORY)?;
        page.wait_until("the board asks", |_| Ok(server.asked("/").len() == 2))?;
        page.press(&button("Done"))?;
        page.sees(&text("Asked 3"))?;
        gate.open();
        page.sees(&text("Asked 4"))?;
        holds(page, "!said.includes('Asked 2')")
    });
}

#[test]
fn a_board_leaves_a_form_alone_that_somebody_writes_in() {
    let asked = AtomicUsize::new(0);
    let answer = move |_: &Request| {
        let count = asked.fetch_add(1, Ordering::Relaxed) + 1;
        Answer::page(
            "Board",
            &format!(
                r#"<section id="board" data-every="1"><h1>Message {count}</h1>
                   <form id="reply" method="post" action="/reply"><input type="hidden" name="to" value="{count}">
                   <label for="words">Reply</label><input id="words" name="words"></form></section>"#
            ),
        )
    };
    let reply = "[...new FormData(document.getElementById('reply')).values()].join()";
    on(answer, |page, server| {
        page.press(&selector("#words"))?;
        page.type_text("Yes")?;
        let to = page.evaluate(reply)?;
        let before = server.asked("/").len();
        page.wait_until("the board asks twice", |_| {
            Ok(server.asked("/").len() > before + 1)
        })?;
        wait(300);
        assert_eq!(page.evaluate(reply)?, to);
        // Nothing is written there any more, so it goes on.
        page.evaluate("document.getElementById('words').value = ''")?;
        page.wait_until("the board goes on", |page| Ok(page.evaluate(reply)? != ""))?;
        holds(page, &format!("Number.parseInt({reply}) > {}", before + 1))
    });
}
