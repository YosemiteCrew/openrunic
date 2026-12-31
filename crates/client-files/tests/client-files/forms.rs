use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use openrunic_browser_tests::{Failure, Page, button, field, heading, link, selector, text};
use serde_json::json;

use crate::support::{
    Answer, Gate, Request, Server, has_focus, holds, is_loaded_anew, is_said, on, on_with, starts,
    wait,
};

/// The page of a form, with what it says about what was sent.
fn booking(message: &str, mistake: &str) -> Answer {
    booking_with("", message, mistake)
}

fn booking_with(note: &str, message: &str, mistake: &str) -> Answer {
    Answer::page(
        "Book",
        &format!(
            r#"<main id="main" tabindex="-1"><h1>Book</h1><div id="messages" aria-live="polite">{message}</div>
               <form id="booking" method="post" action="/book">
               <input type="hidden" name="day" value="2026-08-12">{mistake}
               <label for="reason">Reason</label><input id="reason" name="reason">
               <label for="note">Note</label><textarea id="note" name="note">{note}</textarea>
               <button id="send" name="step" value="book" data-busy="Booking…">Book</button>
               <button id="check" name="step" value="check" formaction="/check">Check</button>
               <button id="later" name="step" value="later" formaction="/later" disabled>Later</button>
               </form></main>"#
        ),
    )
}

fn type_into(page: &mut Page<'_>, label: &str, words: &str) -> Result<(), Failure> {
    page.press(&field(label))?;
    page.type_text(words)
}

#[test]
fn a_form_is_sent_with_everything_in_it_and_leads_to_the_page_after_it() {
    let answer = |request: &Request| match request.address.as_str() {
        "/book" => Answer::leads_to("/?booked=1"),
        "/?booked=1" => booking("<p>Booked.</p>", ""),
        _ => booking("", ""),
    };
    on(answer, |page, server| {
        type_into(page, "Reason", "Cough & fever")?;
        page.press(&button("Book"))?;
        page.sees(&text("Booked."))?;
        page.arrives_at("/?booked=1")?;
        holds(page, "isTheSame")?;
        holds(page, "document.getElementById('reason').value === ''")?;
        has_focus(page, "send")?;
        let sent = server.asked("/book");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].method, "POST");
        assert_eq!(
            sent[0].body,
            "day=2026-08-12&reason=Cough+%26+fever&note=&step=book"
        );
        assert_eq!(
            sent[0].header("Content-Type"),
            Some("application/x-www-form-urlencoded;charset=UTF-8")
        );
        Ok(())
    });
}

#[test]
fn the_message_a_change_led_to_is_only_there_until_the_next_page() {
    let answer = |request: &Request| match request.address.as_str() {
        "/book" => Answer::leads_to("/"),
        _ => booking(r#"<p id="done" data-dismiss-after="60">Booked.</p>"#, ""),
    };
    on(answer, |page, _| {
        page.evaluate("void (window.first = document.getElementById('done'))")?;
        page.press(&button("Book"))?;
        // It says the same, and it has to be said again.
        holds(
            page,
            "document.getElementById('done') && document.getElementById('done') !== first",
        )
    });
}

#[test]
fn a_form_with_a_mistake_comes_back_with_the_focus_on_it_and_keeps_its_address() {
    let answer = |request: &Request| match request.path() {
        "/book" => {
            let mistake = r##"<div id="mistakes" role="alert" tabindex="-1" autofocus>
                <a href="#reason">Give a reason</a></div>"##;
            booking_with(&request.value("note"), "", mistake).with_status(422)
        }
        _ => booking("", ""),
    };
    on(answer, |page, _| {
        page.tolerates("422")?;
        type_into(page, "Note", "By phone")?;
        page.press(&button("Book"))?;
        has_focus(page, "mistakes")?;
        holds(page, "location.pathname === '/' && isTheSame")?;
        holds(page, "document.getElementById('note').value === 'By phone'")?;
        page.press(&link("Give a reason"))?;
        has_focus(page, "reason")
    });
}

#[test]
fn a_form_is_sent_once_however_often_somebody_presses() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/book" => booking("<p>Booked.</p>", "").held_back(&gate),
            _ => booking("", ""),
        }
    };
    on(answer, |page, server| {
        page.press(&button("Book"))?;
        holds(
            page,
            "document.getElementById('booking').ariaBusy === 'true'",
        )?;
        holds(
            page,
            "document.getElementById('send').ariaDisabled === 'true'",
        )?;
        holds(
            page,
            "document.getElementById('send').textContent === 'Booking…'",
        )?;
        has_focus(page, "send")?;
        page.press_key("Enter")?;
        page.press(&button("Check"))?;
        gate.open();
        page.sees(&text("Booked."))?;
        holds(
            page,
            "!document.querySelector('[aria-busy], [aria-disabled]')",
        )?;
        holds(
            page,
            "document.getElementById('send').textContent === 'Book'",
        )?;
        assert_eq!(server.asked("/book").len(), 1);
        assert_eq!(server.asked("/check").len(), 0);
        Ok(())
    });
}

#[test]
fn the_button_that_was_pressed_says_where_a_form_goes() {
    let answer = |request: &Request| match request.path() {
        "/check" => booking("<p>Free.</p>", ""),
        _ => booking("", ""),
    };
    on(answer, |page, server| {
        page.press(&button("Check"))?;
        page.sees(&text("Free."))?;
        assert!(server.asked("/check")[0].body.ends_with("step=check"));
        assert_eq!(server.asked("/book").len(), 0);
        Ok(())
    });
}

#[test]
fn an_older_browser_that_leaves_the_button_out_sends_it_as_well() {
    let older = "window.FormData = class extends FormData { constructor(form) { super(form) } }";
    on_with(
        older,
        |_| booking("", ""),
        |page, server| {
            page.press(&button("Check"))?;
            page.wait_until("it is sent", |_| Ok(!server.asked("/check").is_empty()))?;
            let sent = &server.asked("/check")[0].body;
            assert!(sent.ends_with("&step=check"), "{sent}");
            Ok(())
        },
    );
}

#[test]
fn enter_in_a_field_presses_the_first_button_of_its_form() {
    on(
        |_| booking("", ""),
        |page, server| {
            type_into(page, "Reason", "Cough")?;
            page.press_key("Enter")?;
            page.wait_until("it is sent", |_| Ok(!server.asked("/book").is_empty()))?;
            assert!(server.asked("/book")[0].body.ends_with("&step=book"));
            Ok(())
        },
    );
}

#[test]
fn lines_end_the_same_way_whatever_the_browser_does() {
    on(
        |_| booking("", ""),
        |page, server| {
            page.press(&field("Note"))?;
            page.type_text("one")?;
            page.press_key("Enter")?;
            page.type_text("two")?;
            page.press(&button("Book"))?;
            page.wait_until("it is sent", |_| Ok(!server.asked("/book").is_empty()))?;
            assert!(server.asked("/book")[0].body.contains("note=one%0Atwo&"));
            Ok(())
        },
    );
}

#[test]
fn what_somebody_looks_for_is_part_of_the_address() {
    let answer = |request: &Request| {
        Answer::page(
            "Search",
            &format!(
                r#"<h1>{}</h1><form action="/search?old=1"><label for="q">Name</label>
                   <input id="q" name="q"><button>Search</button></form>"#,
                request.address.replace('&', "&amp;")
            ),
        )
    };
    on(answer, |page, server| {
        type_into(page, "Name", "Ana Mar")?;
        page.press(&button("Search"))?;
        page.sees(&heading("/search?q=Ana+Mar"))?;
        page.arrives_at("/search?q=Ana+Mar")?;
        holds(page, "isTheSame")?;
        assert_eq!(server.asked("/search")[0].method, "GET");
        Ok(())
    });
}

#[test]
fn a_file_goes_with_its_form_and_stays_when_the_form_is_refused() {
    let import = |message: &str, seen: &str| {
        Answer::page(
            "Import",
            &format!(
                r#"<form id="import" method="post" action="/import" enctype="multipart/form-data">
                   <p role="status">{message}</p><input type="hidden" name="seen" value="{seen}">
                   <label for="file">File</label><input type="file" id="file" name="file">
                   <label for="code">Code</label><input type="password" id="code" name="code">
                   <button>Send</button></form>"#
            ),
        )
    };
    let tried = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/import" => match tried.fetch_add(1, Ordering::Relaxed) {
            // It says which mistakes somebody has seen by now, and is still the same form.
            0 => import("The code is wrong.", "code").with_status(422),
            _ => import("It is read.", ""),
        },
        _ => import("", ""),
    };
    let fields = "[document.getElementById('file').files.length, document.getElementById('code').value].join()";
    let folder = std::env::temp_dir().join(format!("openrunic-client-{}", std::process::id()));
    std::fs::write(&folder, "ISA*00*").unwrap();
    on(answer, |page, server| {
        page.tolerates("422")?;
        page.upload(&selector("#file"), &folder)?;
        page.press(&selector("#code"))?;
        page.type_text("ab")?;
        page.press(&button("Send"))?;
        page.sees(&text("The code is wrong."))?;
        holds(page, &format!("{fields} === '1,ab'"))?;
        page.press(&button("Send"))?;
        page.sees(&text("It is read."))?;
        holds(page, &format!("{fields} === '0,' && isTheSame"))?;
        let sent = &server.asked("/import")[0];
        let kind = sent.header("Content-Type").unwrap();
        assert!(kind.starts_with("multipart/form-data; boundary="), "{kind}");
        assert!(sent.body.contains("ISA*00*"), "{}", sent.body);
        Ok(())
    });
    std::fs::remove_file(folder).unwrap();
}

#[test]
fn a_form_that_is_not_for_the_program_is_left_to_the_browser() {
    let answer = |request: &Request| match request.path() {
        "/sign-in" => Answer::page("In", "<h1>Signed in</h1>"),
        _ => Answer::page(
            "Sign in",
            r#"<form method="post" action="/sign-in" data-plain><button>Sign in</button></form>"#,
        ),
    };
    on(answer, |page, _| {
        page.press(&button("Sign in"))?;
        page.sees(&heading("Signed in"))?;
        is_loaded_anew(page)
    });
}

#[test]
fn a_form_that_only_closes_its_dialog_is_left_to_the_browser() {
    let body = r#"<button command="show-modal" commandfor="help">Help</button>
        <dialog id="help" aria-label="Help"><form method="dialog"><button>I see</button></form></dialog>"#;
    on(
        move |_| Answer::page("Help", body),
        |page, server| {
            page.press(&button("Help"))?;
            page.press(&button("I see"))?;
            holds(page, "!document.getElementById('help').open && isTheSame")?;
            assert_eq!(server.asked("/").len(), 1);
            Ok(())
        },
    );
}

#[test]
fn a_form_that_names_no_address_is_sent_to_the_one_of_its_page() {
    let answer = |request: &Request| {
        Answer::page(
            "Day",
            &format!(
                r##"<h1>{} {}</h1><a href="#booking">Book below</a><form id="booking" method="post">
                    <button>Book</button></form>"##,
                request.method, request.address
            ),
        )
    };
    on(answer, |page, _| {
        page.open("/day?date=2026-08-12")?;
        starts(page)?;
        page.press(&link("Book below"))?;
        page.arrives_at("/day?date=2026-08-12#booking")?;
        page.press(&button("Book"))?;
        page.sees(&heading("POST /day?date=2026-08-12"))?;
        holds(page, "isTheSame")
    });
}

#[test]
fn an_answer_that_is_a_file_does_not_send_the_form_a_second_time() {
    let answer = |request: &Request| match request.path() {
        "/report" => Answer::text("day;visits")
            .with("Content-Disposition", "attachment; filename=\"visits.csv\""),
        _ => Answer::page(
            "Report",
            r#"<h1>Report</h1><form method="post" action="/report" data-plain>
               <button>Save as a file</button></form>"#,
        ),
    };
    on(answer, |page, server| {
        page.tolerates("ERR_ABORTED")?;
        page.press(&button("Save as a file"))?;
        page.wait_until("it is sent", |_| Ok(!server.asked("/report").is_empty()))?;
        wait(300);
        assert_eq!(server.asked("/report").len(), 1);
        holds(page, "isTheSame")
    });
}

/// What a banner says when nothing answers, and when a change got no answer.
const BANNER: &str = r#"<div id="connection" role="alert" data-connection="/health">
    <template data-state="offline"><p>Nothing answers.</p></template>
    <template data-state="degraded"><p>The server cannot work.</p></template>
    <template data-state="unanswered"><p>It is not certain whether this was saved.</p></template>
    <template data-state="unfinished"><p>Your last change was not finished.</p></template></div>"#;

/// A form on a page that can say how the server is.
fn booking_under_a_banner() -> Answer {
    Answer::page(
        "Book",
        &format!(
            r#"{BANNER}<form id="booking" method="post" action="/book"><label for="reason">Reason</label>
               <input id="reason" name="reason"><button id="send">Book</button></form>
               <a href="/other">Other</a>"#
        ),
    )
}

#[test]
fn a_change_without_an_answer_stays_as_it_was_typed_and_nothing_claims_to_know_more() {
    let answer = |request: &Request| match request.path() {
        "/book" => Answer::silence(),
        "/health" => Answer::text("fine"),
        "/other" => Answer::page("Other", &format!("{BANNER}<h1>Other</h1>")),
        _ => booking_under_a_banner(),
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        type_into(page, "Reason", "Cough")?;
        page.press(&button("Book"))?;
        page.sees(&text("It is not certain whether this was saved."))?;
        holds(page, "document.getElementById('reason').value === 'Cough'")?;
        holds(
            page,
            "!document.querySelector('[aria-busy], [aria-disabled]')",
        )?;
        assert_eq!(
            server.asked("/book").len(),
            1,
            "it is never sent again by itself"
        );
        page.press(&link("Other"))?;
        page.sees(&heading("Other"))?;
        page.does_not_see(&text("It is not certain whether this was saved."))
    });
}

#[test]
fn a_page_from_somebody_else_is_no_answer_to_a_form() {
    let answer = |request: &Request| match request.path() {
        "/book" => Answer::foreign_page("<title>Hotel</title><h1>Pay for this network</h1>"),
        "/health" => Answer::text("fine"),
        _ => booking_under_a_banner(),
    };
    on(answer, |page, server| {
        type_into(page, "Reason", "Cough")?;
        page.press(&button("Book"))?;
        page.sees(&text("It is not certain whether this was saved."))?;
        page.does_not_see(&heading("Pay for this network"))?;
        holds(
            page,
            "document.title === 'Book' && document.getElementById('reason').value === 'Cough'",
        )?;
        assert_eq!(server.asked("/book").len(), 1);
        Ok(())
    });
}

#[test]
fn a_form_can_bring_one_part_of_the_page() {
    let answer = |request: &Request| {
        let found = if request.path() == "/find" {
            r#"<li id="found">Testina Patientsson</li>"#
        } else {
            ""
        };
        Answer::page(
            "Find",
            &format!(
                r##"<h1>{}</h1><form action="/find" data-into="#results"><label for="q">Name</label>
                    <input id="q" name="q"><button>Find</button></form><ul id="results">{found}</ul>"##,
                request.path()
            ),
        )
    };
    on(answer, |page, _| {
        type_into(page, "Name", "Tes")?;
        page.press(&button("Find"))?;
        page.sees(&text("Testina Patientsson"))?;
        page.sees(&heading("/"))?;
        holds(
            page,
            "location.pathname === '/' && document.getElementById('q').value === 'Tes'",
        )
    });
}

#[test]
fn going_back_after_a_form_shows_the_page_before_it() {
    let answer = |request: &Request| match request.path() {
        "/book" => Answer::leads_to("/booked"),
        "/booked" => Answer::page("Booked", "<h1>Booked</h1>"),
        _ => booking("", ""),
    };
    on(answer, |page, server| {
        page.press(&button("Book"))?;
        page.sees(&heading("Booked"))?;
        is_said(page, "Booked")?;
        page.evaluate("history.back()")?;
        page.sees(&heading("Book"))?;
        page.arrives_at("/")?;
        assert_eq!(server.asked("/book").len(), 1);
        Ok(())
    });
}

#[test]
fn a_form_whose_page_was_reached_by_sending_it_is_not_sent_again_when_the_page_is_loaded_again() {
    let answer = |request: &Request| match request.path() {
        "/book" => booking("<p>Try again.</p>", "").with_status(422),
        _ => booking("", ""),
    };
    on(answer, |page, server| {
        page.tolerates("422")?;
        page.press(&button("Book"))?;
        page.sees(&text("Try again."))?;
        page.command("Page.reload", json!({}))?;
        is_loaded_anew(page)?;
        page.does_not_see(&text("Try again."))?;
        assert_eq!(server.asked("/book").len(), 1);
        Ok(())
    });
}

/// A form, a link to the same page in another state, and a list that is searched on the same page.
fn desk(request: &Request, message: &str, mistake: &str) -> Answer {
    let name = request.value("q");
    let more = request.address.contains("more=1");
    let title = if more { "More" } else { "Desk" };
    let refused = if mistake.is_empty() {
        String::new()
    } else {
        request.value("reason")
    };
    let said = if message.is_empty() {
        String::new()
    } else {
        format!("<p>{message}</p>")
    };
    Answer::page(
        title,
        &format!(
            r#"{BANNER}<h1>{title}</h1><a href="/?more=1">Show more</a> <a href="/other">Other</a>
               <div id="messages" role="status">{said}</div><form id="booking" method="post" action="/book">{mistake}
               <label for="reason">Reason</label><input id="reason" name="reason" value="{refused}">
               <button id="send" data-busy="Booking…">Book</button></form>
               <form id="search" action="/" data-live><label for="q">Name</label>
               <input id="q" name="q" value="{name}"></form><p id="found">Found for {name}</p>"#
        ),
    )
}

/// Writes a reason and sends the form, and waits until the server has it.
fn book(page: &mut Page<'_>, server: &Server) -> Result<(), Failure> {
    type_into(page, "Reason", "Cough")?;
    page.press_key("Enter")?;
    page.wait_until("it is sent", |_| Ok(!server.asked("/book").is_empty()))
}

#[test]
fn a_form_on_its_way_stays_so_while_the_page_changes_behind_it() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/book" => desk(request, "Booked.", "").held_back(&gate),
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        book(page, server)?;
        type_into(page, "Name", "Ana")?;
        page.sees(&text("Found for Ana"))?;
        holds(
            page,
            "document.getElementById('booking').ariaBusy === 'true'
                && document.getElementById('send').ariaDisabled === 'true'
                && document.getElementById('send').textContent === 'Booking…'",
        )?;
        page.press(&field("Reason"))?;
        page.press_key("Enter")?;
        gate.open();
        page.sees(&text("Booked."))?;
        holds(
            page,
            "!document.querySelector('[aria-busy], [aria-disabled]')",
        )?;
        holds(
            page,
            "document.getElementById('send').textContent === 'Book'",
        )?;
        assert_eq!(server.asked("/book").len(), 1);
        Ok(())
    });
}

#[test]
fn a_form_somebody_did_not_wait_for_is_sent_once_and_says_what_became_of_it() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.address.as_str() {
            "/book" => Answer::leads_to("/?booked=1").held_back(&gate),
            "/?booked=1" => desk(request, "Booked.", ""),
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        book(page, server)?;
        page.press(&link("Show more"))?;
        page.sees(&heading("More"))?;
        page.press(&field("Reason"))?;
        page.press_key("Enter")?;
        gate.open();
        page.sees(&text("Booked."))?;
        holds(page, "document.getElementById('reason').value === ''")?;
        assert_eq!(server.asked("/book").len(), 1);
        Ok(())
    });
}

#[test]
fn a_form_that_is_refused_is_shown_although_somebody_has_pressed_a_link_since() {
    let (gate, never) = (Gate::default(), Gate::default());
    let answer = {
        let (gate, never) = (gate.clone(), never.clone());
        move |request: &Request| match request.path() {
            "/book" => {
                let mistake = r#"<p id="mistakes" tabindex="-1" autofocus>Say more</p>"#;
                desk(request, "", mistake).with_status(422).held_back(&gate)
            }
            "/other" => Answer::page("Other", "<h1>Other</h1>").held_back(&never),
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        page.tolerates("422")?;
        book(page, server)?;
        page.type_text(" at night")?;
        page.press(&link("Other"))?;
        page.wait_until("the other page is asked for", |_| {
            Ok(!server.asked("/other").is_empty())
        })?;
        gate.open();
        has_focus(page, "mistakes")?;
        holds(
            page,
            "document.getElementById('reason').value === 'Cough at night'",
        )?;
        never.open();
        wait(300);
        page.sees(&heading("Desk"))
    });
}

#[test]
fn what_was_refused_stays_when_the_page_changes_around_it() {
    let answer = |request: &Request| match request.path() {
        "/book" => desk(request, "", "<p>There is no room.</p>").with_status(422),
        _ => desk(request, "", ""),
    };
    on(answer, |page, server| {
        page.tolerates("422")?;
        book(page, server)?;
        page.sees(&text("There is no room."))?;
        page.press(&link("Show more"))?;
        page.sees(&heading("More"))?;
        holds(page, "document.getElementById('reason').value === 'Cough'")
    });
}

#[test]
fn whoever_has_gone_on_hears_that_a_change_got_no_answer() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/book" => Answer::silence().held_back(&gate),
            "/health" => Answer::text("fine"),
            "/other" => Answer::page("Other", &format!("{BANNER}<h1>Other</h1>")),
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        book(page, server)?;
        page.press(&link("Other"))?;
        page.sees(&heading("Other"))?;
        gate.open();
        page.sees(&text("It is not certain whether this was saved."))?;
        page.sees(&heading("Other"))
    });
}

#[test]
fn what_was_saved_does_not_look_unsaved_on_the_page_that_comes_after_it() {
    let (booked, more) = (Gate::default(), Gate::default());
    let answer = {
        let (booked, more) = (booked.clone(), more.clone());
        move |request: &Request| match request.address.as_str() {
            "/book" => Answer::leads_to("/?booked=1").held_back(&booked),
            "/?booked=1" => desk(request, "Booked.", ""),
            "/?more=1" => desk(request, "Two are waiting.", "").held_back(&more),
            _ => desk(request, "", ""),
        }
    };
    let is_empty = "document.getElementById('reason').value === ''";
    on(answer, |page, server| {
        book(page, server)?;
        page.press(&link("Show more"))?;
        booked.open();
        holds(page, is_empty)?;
        more.open();
        page.sees(&heading("More"))?;
        holds(page, is_empty)?;
        // Nobody would hear of it otherwise, and it does not take the place of what this page says.
        page.sees(&text("Two are waiting."))?;
        page.sees(&text("Booked."))
    });
}

/// The question before something is done that somebody may not want, such as a medicine they are allergic to.
const QUESTION: &str = r#"<p id="question" tabindex="-1" autofocus>Record it all the same?</p>"#;

#[test]
fn a_question_about_what_was_sent_is_asked_although_somebody_has_pressed_a_link_since() {
    let (gate, never) = (Gate::default(), Gate::default());
    let answer = {
        let (gate, never) = (gate.clone(), never.clone());
        move |request: &Request| match request.path() {
            "/book" => desk(request, "", QUESTION).held_back(&gate),
            "/other" => Answer::page("Other", "<h1>Other</h1>").held_back(&never),
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        book(page, server)?;
        page.press(&link("Other"))?;
        page.wait_until("the other page is asked for", |_| {
            Ok(!server.asked("/other").is_empty())
        })?;
        gate.open();
        has_focus(page, "question")?;
        holds(page, "document.getElementById('reason').value === 'Cough'")?;
        never.open();
        wait(300);
        page.sees(&heading("Desk"))
    });
}

#[test]
fn whoever_has_gone_on_reads_that_a_change_of_theirs_was_not_finished() {
    for status in [200, 422] {
        let gate = Gate::default();
        let answer = {
            let gate = gate.clone();
            move |request: &Request| match request.path() {
                "/book" => desk(request, "", QUESTION)
                    .with_status(status)
                    .held_back(&gate),
                "/other" => {
                    let next = r#"<h1>Other</h1><a href="/next">Next</a>"#;
                    Answer::page("Other", &format!("{BANNER}{next}"))
                }
                "/next" => Answer::page("Next", &format!("{BANNER}<h1>Next</h1>")),
                "/health" => Answer::text("fine"),
                _ => desk(request, "", ""),
            }
        };
        on(answer, |page, server| {
            page.tolerates("422")?;
            book(page, server)?;
            page.press(&link("Other"))?;
            page.sees(&heading("Other"))?;
            gate.open();
            page.sees(&text("Your last change was not finished."))?;
            page.does_not_see(&text("It is not certain whether this was saved."))?;
            page.press(&link("Next"))?;
            page.sees(&heading("Next"))?;
            page.does_not_see(&text("Your last change was not finished."))
        });
    }
}

#[test]
fn whoever_has_gone_on_reads_that_a_change_of_theirs_is_done_and_sees_what_it_changed() {
    let gate = Gate::default();
    let answer = {
        let (gate, is_booked) = (gate.clone(), AtomicBool::new(false));
        move |request: &Request| match request.address.as_str() {
            "/book" => {
                is_booked.store(true, Ordering::Relaxed);
                Answer::leads_to("/?booked=1").held_back(&gate)
            }
            "/?booked=1" => desk(request, "Booked.", ""),
            "/other" => {
                // It was drawn before the server had heard of the booking.
                let is_first = request.header("X-Openrunic-Unasked").is_none();
                let count = u32::from(!is_first && is_booked.load(Ordering::Relaxed));
                Answer::page(
                    "Other",
                    &format!(
                        r#"<main id="main"><h1>Other</h1><p>Bookings: {count}</p></main><div id="messages" role="status"></div>"#
                    ),
                )
            }
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        book(page, server)?;
        page.press(&link("Other"))?;
        page.sees(&text("Bookings: 0"))?;
        gate.open();
        page.sees(&text("Booked."))?;
        page.sees(&text("Bookings: 1"))?;
        holds(page, "location.pathname === '/other' && isTheSame")?;
        assert_eq!(server.asked("/book").len(), 1);
        Ok(())
    });
}

#[test]
fn that_nobody_knows_whether_a_change_was_saved_is_said_at_once() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/book" => Answer::silence(),
            // It takes long to find out how the server is.
            "/health" => Answer::text("fine").held_back(&gate),
            _ => desk(request, "", ""),
        }
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        book(page, server)?;
        page.sees(&text("It is not certain whether this was saved."))?;
        gate.open();
        Ok(())
    });
}

#[test]
fn a_mistake_is_in_view_however_long_the_page_is() {
    let answer = |request: &Request| {
        let mistake = match request.path() {
            "/book" => r#"<p id="mistakes" tabindex="-1" autofocus>Say more</p>"#,
            _ => "",
        };
        let form = format!(
            r#"<p class="tall"></p><form method="post" action="/book">{mistake}<button>Book</button></form>"#
        );
        Answer::page("Book", &form)
    };
    on(answer, |page, _| {
        page.press(&button("Book"))?;
        has_focus(page, "mistakes")?;
        holds(
            page,
            "document.getElementById('mistakes').getBoundingClientRect().top < innerHeight",
        )
    });
}

#[test]
fn a_change_is_still_sent_by_the_program_when_the_server_has_new_files() {
    let answer = |request: &Request| {
        let version = if request.address == "/" { 1 } else { 2 };
        let mistake = if request.path() == "/book" {
            "Say more"
        } else {
            ""
        };
        Answer::page_of_version(
            version,
            "Desk",
            &format!(
                r#"<h1>{}</h1><a href="/other">Other</a> <form id="search" action="/" data-live>
                   <input id="q" name="q" aria-label="Name"></form> <form id="booking" method="post" action="/book">
                   {mistake} <input id="code" type="password" aria-label="Code"><button>Book</button></form>"#,
                request.address
            ),
        )
        .with_status(if mistake.is_empty() { 200 } else { 422 })
    };
    on(answer, |page, _| {
        page.tolerates("422")?;
        type_into(page, "Code", "xy")?;
        type_into(page, "Name", "Ana")?;
        page.sees(&heading("/?q=Ana"))?;
        page.press(&button("Book"))?;
        page.sees(&text("Say more"))?;
        holds(
            page,
            "isTheSame && document.getElementById('code').value === 'xy'",
        )?;
        page.press(&link("Other"))?;
        is_loaded_anew(page)?;
        page.sees(&heading("/other"))
    });
}

#[test]
fn a_search_is_left_to_the_browser_when_the_server_has_new_files() {
    let answer = |request: &Request| {
        let version = if request.address == "/" { 1 } else { 2 };
        Answer::page_of_version(
            version,
            "Desk",
            &format!(
                r#"<h1>{}</h1><form action="/" data-live><input name="q" aria-label="Name"></form>
                   <form action="/find"><input name="day" aria-label="Day"><button>Find</button></form>"#,
                request.address
            ),
        )
    };
    on(answer, |page, server| {
        type_into(page, "Name", "Ana")?;
        page.sees(&heading("/?q=Ana"))?;
        type_into(page, "Day", "12")?;
        page.press(&button("Find"))?;
        is_loaded_anew(page)?;
        page.sees(&heading("/find?day=12"))?;
        assert_eq!(server.asked("/find").len(), 1);
        Ok(())
    });
}

#[test]
fn a_server_in_trouble_takes_no_form_away_from_the_program() {
    let tried = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/health" => Answer::text("fine"),
        // What stands in front of a server answers for it when it is gone.
        "/save" if tried.fetch_add(1, Ordering::Relaxed) == 0 => {
            Answer::text("Bad gateway").with_status(502)
        }
        "/save" => Answer::page("Note", "<h1>Saved</h1>"),
        _ => Answer::page(
            "Note",
            &format!(
                r#"{BANNER}<form method="post" action="/save"><label for="note">Note</label>
                   <input id="note" name="note"><button>Save</button></form>"#
            ),
        ),
    };
    on(answer, |page, server| {
        page.tolerates("502")?;
        type_into(page, "Note", "By phone")?;
        page.press(&button("Save"))?;
        page.sees(&text("It is not certain whether this was saved."))?;
        page.press(&button("Save"))?;
        page.sees(&heading("Saved"))?;
        holds(page, "isTheSame")?;
        assert_eq!(server.asked("/save")[1].body, "note=By+phone");
        Ok(())
    });
}

#[test]
fn a_form_inside_the_part_it_brings_is_empty_after_it_was_sent() {
    let answer = |request: &Request| {
        Answer::page(
            "Remarks",
            &format!(
                r##"<h1>Remarks</h1><section id="remarks"><p>Said: {}</p>
                    <form id="new" method="post" action="/remarks" data-into="#remarks"><label for="remark">Remark</label>
                    <input id="remark" name="remark"></form></section>"##,
                request.value("remark")
            ),
        )
    };
    on(answer, |page, _| {
        type_into(page, "Remark", "Coughs")?;
        page.press_key("Enter")?;
        page.sees(&text("Said: Coughs"))?;
        holds(page, "document.getElementById('remark').value === ''")
    });
}

#[test]
fn what_somebody_has_picked_counts_and_not_what_the_server_would_pick_by_now() {
    let answer = |request: &Request| {
        let given = if request.address == "/" { "a" } else { "c" };
        let choices = ["a", "b", "c"].map(|name| {
            let is_given = if name == given { "checked" } else { "" };
            format!(
                r#"<input type="radio" name="room" id="{name}" value="{name}" aria-label="Room {name}" {is_given}>"#
            )
        });
        Answer::page(
            "Rooms",
            &format!(
                r#"<h1>{}</h1><a href="/?more=1">Show more</a><form id="rooms" method="post" action="/rooms">{}</form>"#,
                request.address,
                choices.concat()
            ),
        )
    };
    on(answer, |page, _| {
        page.press(&field("Room b"))?;
        page.press(&link("Show more"))?;
        page.sees(&heading("/?more=1"))?;
        holds(page, "document.querySelector(':checked').id === 'b'")
    });
}

#[test]
fn a_link_is_followed_although_a_form_is_on_its_way_to_the_same_address() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match (request.path(), request.method.as_str()) {
            ("/book", "POST") => desk(request, "Booked.", "").held_back(&gate),
            ("/book", _) => Answer::page("Bookings", "<h1>Bookings</h1>"),
            _ => Answer::page(
                "Desk",
                r#"<form method="post" action="/book"><button>Book</button></form><a href="/book">Bookings</a>"#,
            ),
        }
    };
    on(answer, |page, _| {
        page.press(&button("Book"))?;
        page.press(&link("Bookings"))?;
        page.sees(&heading("Bookings"))?;
        gate.open();
        Ok(())
    });
}

/// The page after it is called the same, so nothing else is said in the place of the words.
#[test]
fn nobody_finds_words_about_waiting_when_the_answer_is_there() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/book" => {
                let refused = booking("", "<p>There is no room.</p>").with_status(422);
                refused.held_back(&gate)
            }
            _ => booking("", ""),
        }
    };
    on(answer, |page, _| {
        page.tolerates("422")?;
        page.press(&button("Book"))?;
        is_said(page, "Loading.")?;
        gate.open();
        page.sees(&text("There is no room."))?;
        is_said(page, "")
    });
}

/// A search whose words stand in no address, and which carries how often it was asked.
fn finder(request: &Request) -> Answer {
    let times = request.value("times").len() + 1;
    Answer::page(
        "Find",
        &format!(
            r#"<h1>Find</h1><form id="finder" method="post" action="/">
               <input type="hidden" name="times" value="{}"><label for="name">Name</label>
               <input id="name" name="name" value="{}"><button>Find</button></form><p>Asked {times}</p>"#,
            "x".repeat(times),
            request.value("name"),
        ),
    )
}

/// The server did not lead anywhere, so its answer is about this form and not about the next record.
#[test]
fn a_form_that_comes_back_with_its_answer_is_the_same_one_whatever_it_carries_by_then() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.method.as_str() {
            "POST" => finder(request).held_back(&gate),
            _ => finder(request),
        }
    };
    on(answer, |page, server| {
        type_into(page, "Name", "An")?;
        page.press_key("Enter")?;
        page.wait_until("it is asked", |_| Ok(server.asked("/").len() == 2))?;
        page.type_text("a")?;
        gate.open();
        page.sees(&text("Asked 2"))?;
        has_focus(page, "name")?;
        // The next letter goes on where the last one stopped.
        page.type_text("b")?;
        holds(page, "document.getElementById('name').value === 'Anab'")
    });
}

/// A sheet about one record, which carries the state of the record it was drawn from.
fn sheet(version: usize, reason: &str) -> Answer {
    Answer::page(
        "Sheet",
        &format!(
            r#"<h1>Version {version}</h1><form id="sheet" method="post" action="/sheets/7">
               <input type="hidden" name="seen" value="{version}" data-version>
               <label for="reason">Reason</label><input id="reason" name="reason" value="{reason}">
               <button>Save</button></form>"#
        ),
    )
}

/// The address and the ids are the same for every record. Only the hidden field says which one it is about.
#[test]
fn what_somebody_types_about_one_record_does_not_come_under_the_one_after_it() {
    let (gate, is_saved) = (Gate::default(), AtomicBool::new(false));
    let answer = {
        let gate = gate.clone();
        move |request: &Request| {
            if request.path() == "/notes" {
                is_saved.store(true, Ordering::SeqCst);
                return Answer::leads_to("/").held_back(&gate);
            }
            let record = if is_saved.load(Ordering::SeqCst) {
                8
            } else {
                7
            };
            Answer::page(
                "Note",
                &format!(
                    r#"<h1>Record {record}</h1><form id="note" method="post" action="/notes">
                       <input type="hidden" name="record" value="{record}">
                       <label for="words">Words</label><input id="words" name="words">
                       <button>Save</button></form>"#
                ),
            )
        }
    };
    on(answer, |page, server| {
        type_into(page, "Words", "Cough")?;
        page.press_key("Enter")?;
        page.wait_until("it is sent", |_| Ok(!server.asked("/notes").is_empty()))?;
        page.type_text(" at night")?;
        gate.open();
        page.sees(&heading("Record 8"))?;
        page.press(&button("Save"))?;
        page.wait_until("it is sent", |_| Ok(server.asked("/notes").len() == 2))?;
        let sent = server.asked("/notes");
        assert_eq!(sent[0].body, "record=7&words=Cough");
        assert_eq!(sent[1].body, "record=8&words=");
        Ok(())
    });
}

/// Orders on a list. What the fields of a row are sent as goes by its place, and their ids by the order they are about.
fn orders(numbers: &[u32]) -> Answer {
    let rows = numbers.iter().enumerate().map(|(place, number)| {
        format!(
            r#"<li id="order-{number}"><input type="hidden" name="lines.{place}.number" value="{number}">
               <label for="orders-{number}-urgency">Urgency of {number}</label>
               <select id="orders-{number}-urgency" name="lines.{place}.urgency"><option>Routine</option>
               <option>Stat</option></select><button name="remove" value="{number}">Remove {number}</button></li>"#
        )
    });
    Answer::page(
        "Orders",
        &format!(
            r#"<h1>{} orders</h1><form id="orders" method="post" action="/"><ol>{}</ol></form>"#,
            numbers.len(),
            rows.collect::<String>()
        ),
    )
}

#[test]
fn what_somebody_chooses_in_one_row_stays_there_when_the_rows_move_up() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.method.as_str() {
            "POST" => orders(&[2, 3]).held_back(&gate),
            _ => orders(&[1, 2, 3]),
        }
    };
    on(answer, |page, server| {
        page.press(&button("Remove 1"))?;
        page.wait_until("it is sent", |_| Ok(server.asked("/").len() == 2))?;
        page.choose(&field("Urgency of 2"), "Stat")?;
        gate.open();
        page.sees(&heading("2 orders"))?;
        page.press(&button("Remove 3"))?;
        page.wait_until("it is sent", |_| Ok(server.asked("/").len() == 3))?;
        assert_eq!(
            server.asked("/")[2].body,
            "lines.0.number=2&lines.0.urgency=Stat&lines.1.number=3&lines.1.urgency=Routine&remove=3"
        );
        Ok(())
    });
}

#[test]
fn what_somebody_types_while_a_record_is_saved_stays_although_its_version_is_another_then() {
    let (gate, saved) = (Gate::default(), AtomicUsize::new(0));
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/sheets/7" => {
                saved.fetch_add(1, Ordering::SeqCst);
                Answer::leads_to("/").held_back(&gate)
            }
            _ => match saved.load(Ordering::SeqCst) {
                0 => sheet(0, ""),
                version => sheet(version, "Cough"),
            },
        }
    };
    on(answer, |page, server| {
        type_into(page, "Reason", "Cough")?;
        page.press_key("Enter")?;
        page.wait_until("it is sent", |_| Ok(!server.asked("/sheets/7").is_empty()))?;
        page.type_text(" at")?;
        gate.open();
        page.sees(&heading("Version 1"))?;
        page.type_text(" night")?;
        page.press_key("Enter")?;
        page.sees(&heading("Version 2"))?;
        let sent = server.asked("/sheets/7");
        assert_eq!(sent[0].body, "seen=0&reason=Cough");
        assert_eq!(sent[1].body, "seen=1&reason=Cough+at+night");
        Ok(())
    });
}
