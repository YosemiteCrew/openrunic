use openrunic_browser_tests::{Failure, Page, button, exactly, field, selector, text};
use serde_json::json;

use crate::support::{Answer, has_focus, holds, is_said, on, wait};

fn move_mouse(page: &mut Page<'_>, x: u32, y: u32) -> Result<(), Failure> {
    let event = json!({ "type": "mouseMoved", "x": x, "y": y });
    page.command("Input.dispatchMouseEvent", event).map(drop)
}

#[test]
fn a_counter_follows_what_somebody_types() {
    let body = r##"<label for="note">Note</label><textarea id="note" maxlength="5">ab</textarea>
        <p id="counter" data-counter="#note">2 / 5</p>"##;
    on(
        move |_| Answer::page("Note", body),
        |page, _| {
            page.press(&field("Note"))?;
            page.type_text("cd")?;
            page.sees(&text(exactly("4 / 5")))?;
            holds(page, "!document.querySelector('[data-full]')")?;
            page.type_text("ef")?;
            page.sees(&text(exactly("5 / 5")))?;
            holds(page, "!!document.querySelector('#counter[data-full]')")?;
            page.press_key("Backspace")?;
            page.sees(&text(exactly("4 / 5")))?;
            holds(page, "!document.querySelector('[data-full]')")
        },
    );
}

#[test]
fn a_button_waits_for_the_text_it_sends() {
    let body = r##"<label for="reason">Reason</label><input id="reason">
        <button id="send" type="button" data-needs="#reason">Send</button>"##;
    on(
        move |_| Answer::page("Reason", body),
        |page, _| {
            page.sees_disabled(&button("Send"))?;
            page.press(&field("Reason"))?;
            page.type_text(" ")?;
            page.sees_disabled(&button("Send"))?;
            page.type_text("a")?;
            page.sees_enabled(&button("Send"))
        },
    );
}

#[test]
fn enter_sends_nothing_while_the_button_for_it_waits_for_a_text() {
    let body = r##"<form method="post" action="/note"><label for="note">Note</label>
        <textarea id="note" name="note" data-enter></textarea><button data-needs="#note">Send</button></form>"##;
    on(
        move |_| Answer::page("Note", body),
        |page, server| {
            page.press(&field("Note"))?;
            page.press_key("Enter")?;
            wait(200);
            assert!(server.asked("/note").is_empty());
            page.type_text("a")?;
            page.press_key("Enter")?;
            page.wait_until("the note", |_| Ok(!server.asked("/note").is_empty()))
        },
    );
}

#[test]
fn a_field_grows_with_what_is_in_it_where_the_stylesheet_cannot_do_that() {
    let body =
        r#"<label for="ask">Question</label><textarea id="ask" data-grow rows="1"></textarea>"#;
    on(
        move |_| Answer::page("Ask", body),
        |page, _| {
            holds(page, "document.getElementById('ask').style.height === ''")?;
            page.evaluate("CSS.supports = () => false")?;
            page.press(&field("Question"))?;
            page.type_text("a")?;
            holds(
                page,
                "(window.low = document.getElementById('ask').offsetHeight) > 0",
            )?;
            page.press_key("Enter")?;
            page.press_key("Enter")?;
            holds(
                page,
                "document.getElementById('ask').offsetHeight > low + 20",
            )?;
            holds(
                page,
                "document.getElementById('ask').scrollHeight <= document.getElementById('ask').clientHeight",
            )
        },
    );
}

#[test]
fn an_explanation_can_be_hidden_without_moving_the_pointer() {
    let body = r#"<p id="room">Room 12<span id="why" role="tooltip">Being cleaned</span></p>
        <p id="away">Elsewhere</p>"#;
    on(
        move |_| Answer::page("Rooms", body),
        |page, _| {
            let place = page.area_of(&selector("#room"))?;
            let (x, y) = (place.left as u32 + 5, place.top as u32 + 5);
            move_mouse(page, x, y)?;
            page.sees(&selector("#why"))?;
            page.press_key("Escape")?;
            page.does_not_see(&selector("#why"))?;
            move_mouse(page, x + 1, y)?;
            wait(100);
            page.does_not_see(&selector("#why"))?;
            move_mouse(page, x, y + 200)?;
            holds(page, "!document.querySelector('[data-closed]')")?;
            move_mouse(page, x, y)?;
            page.sees(&selector("#why"))
        },
    );
}

#[test]
fn a_page_is_printed_and_the_button_for_it_only_shows_with_the_program() {
    on(
        |_| {
            Answer::page(
                "Letter",
                r#"<button type="button" data-print hidden>Print</button>"#,
            )
        },
        |page, _| {
            page.evaluate("window.print = () => window.printed = true")?;
            page.press(&button("Print"))?;
            holds(page, "window.printed === true")
        },
    );
}

/// An address to copy, and a clipboard that remembers it.
const COPY: &str = r##"<p id="link"> https://example.org/invite/1 </p>
    <button type="button" id="copy" data-copy="#link" data-copied="Copied." hidden>Copy the link</button>"##;

#[test]
fn a_text_is_copied_and_the_button_says_so_for_a_moment() {
    on(
        |_| Answer::page("Invite", COPY),
        |page, _| {
            page.evaluate(
                "Object.defineProperty(navigator, 'clipboard', { value: {
                    writeText: async words => { window.copied = words } } })",
            )?;
            page.press(&button("Copy the link"))?;
            page.sees(&button(exactly("Copied.")))?;
            holds(page, "window.copied === 'https://example.org/invite/1'")?;
            is_said(page, "Copied.")?;
            page.sees(&button(exactly("Copy the link")))?;
            has_focus(page, "copy")
        },
    );
}

#[test]
fn what_is_copied_twice_is_said_twice() {
    on(
        |_| Answer::page("Invite", COPY),
        |page, _| {
            page.evaluate(
                "Object.defineProperty(navigator, 'clipboard', { value: { writeText: async () => {} } })",
            )?;
            page.press(&selector("#copy"))?;
            is_said(page, "Copied.")?;
            page.press(&selector("#copy"))?;
            // A screen reader hears of a change, and the same words once more would be none.
            holds(
                page,
                "document.querySelector('[data-client]').textContent === 'Copied.\\u00a0'",
            )
        },
    );
}

#[test]
fn a_text_that_cannot_be_copied_is_marked_for_the_keys_that_copy() {
    // The browser refuses it, or has no way to do it over a connection that is not safe.
    for clipboard in [
        "{ writeText: async () => { throw new Error('no') } }",
        "undefined",
    ] {
        on(
            |_| Answer::page("Invite", COPY),
            |page, _| {
                page.evaluate(&format!(
                    "Object.defineProperty(navigator, 'clipboard', {{ value: {clipboard} }})"
                ))?;
                page.press(&button("Copy the link"))?;
                holds(
                    page,
                    "getSelection().toString().trim() === 'https://example.org/invite/1'",
                )?;
                is_said(page, "")
            },
        );
    }
}

#[test]
fn a_message_is_taken_away_and_the_focus_stays_on_the_page() {
    let body = r##"<main id="main" tabindex="-1"><h1>Home</h1>
        <div id="notice" role="alert">Two results are late.
            <button type="button" id="close" data-dismiss hidden>Close</button></div>
        <div id="messages" role="status"><p id="toast">Saved.
            <button type="button" id="toast-close" data-dismiss="#toast" hidden>Close it</button></p></div></main>"##;
    on(
        move |_| Answer::page("Home", body),
        |page, _| {
            page.press(&button("Close it"))?;
            page.does_not_see(&selector("#toast"))?;
            holds(page, "!!document.getElementById('messages')")?;
            page.press(&button(exactly("Close")))?;
            page.does_not_see(&selector("#notice"))?;
            holds(page, "document.activeElement !== document.body")
        },
    );
}

#[test]
fn something_that_cannot_be_used_now_does_nothing() {
    let body = r#"<h1>Home</h1><a id="next" href="/next" aria-disabled="true">Next</a>"#;
    on(
        move |_| Answer::page("Home", body),
        |page, server| {
            page.evaluate("document.getElementById('next').click()")?;
            wait(200);
            assert_eq!(server.asked("/next").len(), 0);
            holds(page, "isTheSame && location.pathname === '/'")
        },
    );
}
