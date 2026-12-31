use std::sync::atomic::{AtomicUsize, Ordering};

use openrunic_browser_tests::{Failure, Page, button, field, heading, link, selector, text};
use serde_json::json;

use crate::support::{
    Answer, Gate, Request, Server, has_focus, holds, is_loaded_anew, on, on_with, wait,
};

/// Makes the pause after the last key long enough for a slow computer to type, or to answer, in it.
const LONG_PAUSE: &str = "const later = window.setTimeout;
    window.setTimeout = (then, pause) => later(then, pause === 200 ? 4000 : pause);";

fn type_into(page: &mut Page<'_>, label: &str, words: &str) -> Result<(), Failure> {
    page.press(&field(label))?;
    page.type_text(words)
}

/// Waits until the server was asked for this name.
fn asks_for(page: &mut Page<'_>, server: &Server, name: &str) -> Result<(), Failure> {
    page.wait_until("the question", |_| {
        Ok(server
            .asked("/")
            .iter()
            .any(|asked| asked.value("q") == name))
    })
}

/// A list that is searched while somebody types.
fn search(request: &Request) -> Answer {
    let (_, query) = request.address.split_once('?').unwrap_or_default();
    let is_chosen = if request.value("role") == "nurse" {
        "selected"
    } else {
        ""
    };
    Answer::page(
        "Search",
        &format!(
            r#"<form action="/" data-live><label for="q">Name</label><input id="q" name="q" value="{}">
               <label for="role">Role</label><select id="role" name="role"><option value="">Any</option>
               <option value="nurse" {is_chosen}>Nurse</option></select></form>
               <a href="/?page=2">Next</a><p id="results" role="status">Found for {}</p>"#,
            request.value("q"),
            query.replace('&', "&amp;")
        ),
    )
}

#[test]
fn a_list_follows_what_somebody_types() {
    on_with(LONG_PAUSE, search, |page, server| {
        type_into(page, "Name", "Ana")?;
        page.sees(&text("Found for q=Ana&role="))?;
        page.arrives_at("/?q=Ana&role=")?;
        has_focus(page, "q")?;
        holds(page, "document.getElementById('q').value === 'Ana'")?;
        // Three letters are one question, and the address is not one page more to go back through.
        assert_eq!(server.asked("/").len(), 2);
        holds(page, "history.length === 2")
    });
}

#[test]
fn letters_that_are_still_being_put_together_are_not_sent() {
    on(search, |page, server| {
        page.press(&field("Name"))?;
        let unfinished = json!({ "text": "a", "selectionStart": 1, "selectionEnd": 1 });
        page.command("Input.imeSetComposition", unfinished)?;
        holds(page, "document.getElementById('q').value === 'a'")?;
        wait(600);
        assert_eq!(server.asked("/").len(), 1);
        page.command("Input.insertText", json!({ "text": "å" }))?;
        page.arrives_at("/?q=%C3%A5&role=")?;
        assert_eq!(server.asked("/").len(), 2);
        Ok(())
    });
}

#[test]
fn a_choice_is_answered_at_once() {
    on(search, |page, _| {
        page.choose(&field("Role"), "Nurse")?;
        page.sees(&text("Found for q=&role=nurse"))?;
        holds(page, "document.getElementById('role').value === 'nurse'")
    });
}

/// Somebody who is quicker than the program picks this on a page that has just come.
fn picked_before(value: &str) -> String {
    format!(
        "document.addEventListener('readystatechange', () => {{
            document.querySelector('select').value = '{value}';
        }}, {{ once: true }})"
    )
}

#[test]
fn a_choice_that_was_made_before_the_program_was_there_is_answered() {
    on_with(&picked_before("nurse"), search, |page, server| {
        page.sees(&text("Found for q=&role=nurse"))?;
        page.arrives_at("/?q=&role=nurse")?;
        holds(page, "document.getElementById('role').value === 'nurse'")?;
        assert_eq!(server.asked("/").len(), 2);
        Ok(())
    });
}

#[test]
fn what_the_server_keeps_is_not_sent_because_a_field_says_something_else_at_the_start() {
    on_with(&picked_before("One"), room, |page, server| {
        holds(page, "document.querySelector('select').value === 'One'")?;
        page.choose(&field("Room"), "Two")?;
        page.wait_until("the change", |_| Ok(!rooms(server).is_empty()))?;
        assert_eq!(rooms(server), ["Two"]);
        Ok(())
    });
}

#[test]
fn only_the_answer_to_the_last_letters_counts() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.value("q").as_str() {
            "An" => search(request).held_back(&gate),
            _ => search(request),
        }
    };
    on(answer, |page, server| {
        type_into(page, "Name", "An")?;
        asks_for(page, server, "An")?;
        page.type_text("a")?;
        page.sees(&text("Found for q=Ana&role="))?;
        gate.open();
        wait(300);
        page.sees(&text("Found for q=Ana&role="))
    });
}

#[test]
fn what_somebody_types_while_the_answer_is_on_its_way_stays() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.value("q").as_str() {
            "An" => search(request).held_back(&gate),
            _ => search(request),
        }
    };
    on_with(LONG_PAUSE, answer, |page, server| {
        type_into(page, "Name", "An")?;
        asks_for(page, server, "An")?;
        page.type_text("a")?;
        gate.open();
        page.sees(&text("Found for q=An&role="))?;
        holds(page, "document.getElementById('q').value === 'Ana'")?;
        page.sees(&text("Found for q=Ana&role="))
    });
}

/// A form that is looked over while somebody fills it in. It carries how many mistakes were found, so it
/// is never the same twice.
fn register(request: &Request, mistakes: &str) -> Answer {
    Answer::page(
        "Register",
        &format!(
            r#"{BANNER}<h1>Register</h1><a href="/other">Other</a> <a href="/?more=1">More</a>
               <form id="register" method="post" action="/patients" data-live="/patients/check">
               <input type="hidden" name="found" value="{}">
               <label for="name">Name</label><input id="name" name="name" value="{}">
               <label for="born">Born</label><input id="born" name="born" value="{}">
               <input type="password" id="code" aria-label="Code">
               <button id="send" name="step" value="send">Register</button>
               <p id="mistakes" role="status">{mistakes}</p></form>"#,
            mistakes.len(),
            request.value("name"),
            request.value("born")
        ),
    )
}

#[test]
fn a_form_is_looked_over_somewhere_else_than_where_it_is_sent() {
    let answer = |request: &Request| match request.path() {
        "/patients/check" => {
            register(request, &request.body.replace('&', " and ")).with_status(422)
        }
        _ => register(request, ""),
    };
    on(answer, |page, server| {
        page.tolerates("422")?;
        // The server never sends this back.
        type_into(page, "Code", "xy")?;
        type_into(page, "Name", "Ana")?;
        page.sees(&text("name=Ana and born="))?;
        page.press_key("Tab")?;
        page.sees(&text("name=Ana and born= and left=name"))?;
        page.type_text("1980")?;
        page.sees(&text("name=Ana and born=1980 and left=name"))?;
        has_focus(page, "born")?;
        holds(page, "document.getElementById('code').value === 'xy'")?;
        holds(page, "location.pathname === '/'")?;
        assert_eq!(server.asked("/patients").len(), 0, "nobody is registered");
        Ok(())
    });
}

#[test]
fn an_answer_nobody_waits_for_never_takes_the_focus() {
    let mistake = r#"<a id="first" href="/" autofocus>The first mistake</a>"#;
    let answer = move |request: &Request| match request.path() {
        "/patients/check" => register(request, mistake),
        _ => register(request, ""),
    };
    on(answer, |page, _| {
        type_into(page, "Name", "Ana")?;
        page.sees(&text("The first mistake"))?;
        has_focus(page, "name")?;
        page.type_text(" Maria")?;
        holds(
            page,
            "document.getElementById('name').value === 'Ana Maria'",
        )
    });
}

#[test]
fn a_page_without_the_form_does_not_take_what_somebody_is_typing() {
    let answer = |request: &Request| match request.path() {
        "/patients/check" => {
            Answer::page("Trouble", "<h1>Something went wrong</h1>").with_status(500)
        }
        _ => register(request, ""),
    };
    on(answer, |page, server| {
        page.tolerates("500")?;
        type_into(page, "Name", "Ana")?;
        page.wait_until("it is asked", |_| {
            Ok(!server.asked("/patients/check").is_empty())
        })?;
        wait(300);
        page.sees(&heading("Register"))?;
        holds(page, "document.getElementById('name').value === 'Ana'")
    });
}

#[test]
fn whoever_was_signed_out_meanwhile_gets_to_sign_in() {
    let answer = |request: &Request| match request.path() {
        "/patients/check" => Answer::leads_to("/sign-in"),
        "/sign-in" => Answer::page("Sign in", "<h1>Sign in</h1>"),
        _ => register(request, ""),
    };
    on(answer, |page, _| {
        type_into(page, "Name", "Ana")?;
        is_loaded_anew(page)?;
        page.sees(&heading("Sign in"))?;
        page.arrives_at("/sign-in")
    });
}

#[test]
fn sending_a_form_ends_the_question_about_it() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/patients/check" => register(request, "Looked over").held_back(&gate),
            "/patients" => Answer::leads_to("/patients/1"),
            "/patients/1" => Answer::page("Ana", "<h1>Ana</h1>"),
            _ => register(request, ""),
        }
    };
    on(answer, |page, server| {
        type_into(page, "Name", "Ana")?;
        page.wait_until("it is asked", |_| {
            Ok(server.asked("/patients/check").len() == 1)
        })?;
        page.press_key("Enter")?;
        page.sees(&heading("Ana"))?;
        gate.open();
        wait(300);
        page.sees(&heading("Ana"))
    });
}

/// The page leads whoever sent it to what is wrong. They have not left the field, so nothing takes the place of
/// what they are to read.
#[test]
fn what_was_refused_is_not_looked_over_again_because_the_page_moves_the_focus() {
    let answer = |request: &Request| match request.path() {
        "/patients/check" => register(request, "Looked over"),
        "/patients" => {
            let refused = r##"<a id="refused" href="#born" autofocus>Say when they were born</a>"##;
            register(request, refused).with_status(422)
        }
        _ => register(request, ""),
    };
    on_with(LONG_PAUSE, answer, |page, server| {
        page.tolerates("422")?;
        type_into(page, "Name", "Ana")?;
        page.press_key("Enter")?;
        has_focus(page, "refused")?;
        wait(300);
        assert_eq!(server.asked("/patients/check").len(), 0);
        page.sees(&link("Say when they were born"))?;
        // Whoever goes on themselves leaves a field, as always.
        type_into(page, "Born", "1991")?;
        page.press(&field("Name"))?;
        page.sees(&text("Looked over"))
    });
}

/// What a page says when the server is there and cannot work.
const BANNER: &str = r#"<div id="connection" role="alert" data-connection="/health">
    <template data-state="degraded"><p>The server cannot work.</p></template>
    <template data-state="unanswered"><p>It is not certain whether this was saved.</p></template></div>"#;

/// Waits until the server was asked so often whether the form is right.
fn is_looked_over(page: &mut Page<'_>, server: &Server, times: usize) -> Result<(), Failure> {
    page.wait_until("it is looked over", |_| {
        Ok(server.asked("/patients/check").len() == times)
    })
}

#[test]
fn whoever_gets_no_answer_while_they_type_hears_of_it_and_is_asked_again() {
    let tried = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/patients/check" => match tried.fetch_add(1, Ordering::Relaxed) {
            0 => Answer::silence(),
            _ => register(request, "Looked over"),
        },
        "/health" => Answer::text("fine"),
        _ => register(request, ""),
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        type_into(page, "Name", "Ana")?;
        page.sees(&text("The server cannot work."))?;
        page.evaluate("dispatchEvent(new Event('online'))")?;
        page.sees(&text("Looked over"))?;
        page.does_not_see(&text("The server cannot work."))?;
        let asked = server.asked("/patients/check");
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].header("X-Openrunic-Unasked"), None);
        assert_eq!(asked[1].header("X-Openrunic-Unasked"), Some("1"));
        assert!(asked[1].body.contains("name=Ana&"), "{}", asked[1].body);
        Ok(())
    });
}

#[test]
fn what_was_looked_over_stays_when_the_page_changes_around_it() {
    let answer = |request: &Request| match request.path() {
        // As long as the words of the page itself, so that the form is the same one.
        "/patients/check" => register(request, &format!("Found {}", request.value("name"))),
        _ => register(request, "Not asked"),
    };
    on(answer, |page, _| {
        type_into(page, "Name", "Ana")?;
        page.sees(&text("Found Ana"))?;
        page.press(&link("More"))?;
        page.arrives_at("/?more=1")?;
        holds(page, "document.getElementById('name').value === 'Ana'")?;
        // This page knows nothing of it, so it is looked over once more.
        page.sees(&text("Found Ana"))
    });
}

#[test]
fn a_search_whose_words_stand_in_no_address_is_over_with_the_next_link() {
    let answer = |request: &Request| {
        let name = request.value("name");
        Answer::page(
            "People",
            &format!(
                r#"<form id="search" method="post" action="/" data-live="/"><label for="name">Name</label>
                   <input id="name" name="name" type="search" value="{name}"></form>
                   <a href="/">Everybody</a><p id="results" role="status">Found for {name}.</p>"#
            ),
        )
    };
    on(answer, |page, _| {
        type_into(page, "Name", "Ana")?;
        page.sees(&text("Found for Ana."))?;
        page.press(&link("Everybody"))?;
        page.sees(&text("Found for ."))?;
        wait(300);
        page.sees(&text("Found for ."))?;
        holds(page, "document.getElementById('name').value === ''")
    });
}

/// A name that is kept while somebody types it, and a link to another page.
fn settings(request: &Request) -> Answer {
    let name = request.value("name");
    let form = format!(
        r#"<h1>Settings</h1><form id="settings" method="post" action="/settings" data-live>
           <label for="name">Name</label><input id="name" name="name" value="{name}"></form>
           <a href="/other">Other</a>"#
    );
    match request.path() {
        "/other" => Answer::page("Other", "<h1>Other</h1>"),
        _ => Answer::page("Settings", &form),
    }
}

/// The names that were sent, in this order.
fn names(server: &Server) -> Vec<String> {
    let asked = server.asked("/settings").into_iter();
    asked.map(|asked| asked.value("name")).collect()
}

#[test]
fn what_was_typed_last_is_sent_before_somebody_goes_on() {
    on_with(LONG_PAUSE, settings, |page, server| {
        type_into(page, "Name", "Ana")?;
        page.press(&link("Other"))?;
        page.sees(&heading("Other"))?;
        assert_eq!(names(server), ["Ana"]);
        Ok(())
    });
}

#[test]
fn the_browser_takes_the_last_change_along_when_it_leaves() {
    on_with(LONG_PAUSE, settings, |page, server| {
        type_into(page, "Name", "Ana")?;
        page.evaluate("void location.assign('/other')")?;
        page.wait_until("it is delivered", |_| Ok(names(server) == ["Ana"]))
    });
}

#[test]
fn a_question_is_over_as_soon_as_somebody_goes_on() {
    // It would go out while the next page is on its way, or be answered then.
    for (script, longer) in [(LONG_PAUSE, 4200), ("", 300)] {
        let (found, next) = (Gate::default(), Gate::default());
        let held = (found.clone(), next.clone());
        let answer = move |request: &Request| {
            if request.value("page") == "2" {
                Answer::page("Next", "<h1>Next</h1>").held_back(&held.1)
            } else if request.value("q").is_empty() {
                search(request)
            } else {
                search(request).held_back(&held.0)
            }
        };
        on_with(script, answer, |page, server| {
            type_into(page, "Name", "Ana")?;
            if script.is_empty() {
                asks_for(page, server, "Ana")?;
            }
            page.press(&link("Next"))?;
            found.open();
            wait(longer);
            holds(
                page,
                "document.getElementById('results').textContent === 'Found for '",
            )?;
            next.open();
            page.sees(&heading("Next"))
        });
    }
}

#[test]
fn a_button_is_no_field_that_somebody_has_left() {
    on(
        |request| register(request, ""),
        |page, server| {
            page.focus(&button("Register"))?;
            page.focus(&link("Other"))?;
            wait(300);
            is_looked_over(page, server, 0)?;
            page.focus(&field("Name"))?;
            page.focus(&link("Other"))?;
            is_looked_over(page, server, 1)
        },
    );
}

#[test]
fn a_form_on_its_way_is_looked_over_again_when_its_answer_is_there() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/patients" => register(request, "Refused")
                .with_status(422)
                .held_back(&gate),
            "/patients/check" => register(request, "Looked over"),
            _ => register(request, ""),
        }
    };
    on(answer, |page, server| {
        page.tolerates("422")?;
        page.press(&button("Register"))?;
        page.wait_until("it is sent", |_| Ok(!server.asked("/patients").is_empty()))?;
        type_into(page, "Name", "Ana")?;
        wait(600);
        is_looked_over(page, server, 0)?;
        gate.open();
        page.sees(&text("Looked over"))?;
        holds(page, "document.getElementById('name').value === 'Ana'")?;
        assert_eq!(server.asked("/patients/check")[0].value("name"), "Ana");
        Ok(())
    });
}

#[test]
fn what_is_typed_after_a_link_was_pressed_counts_and_not_the_link() {
    // The page of the link comes after the question has gone out, and before.
    for script in ["", LONG_PAUSE] {
        let gate = Gate::default();
        let held = gate.clone();
        let answer = move |request: &Request| match request.value("page").as_str() {
            "" => search(request),
            _ => search(request).held_back(&held),
        };
        on_with(script, answer, |page, server| {
            page.press(&link("Next"))?;
            page.wait_until(
                "the page is asked for",
                |_| Ok(server.asked("/").len() == 2),
            )?;
            type_into(page, "Name", "Ana")?;
            if script.is_empty() {
                asks_for(page, server, "Ana")?;
            }
            gate.open();
            page.arrives_at("/?q=Ana&role=")?;
            wait(300);
            page.sees(&text("Found for q=Ana&role="))?;
            holds(page, "document.getElementById('q').value === 'Ana'")
        });
    }
}

#[test]
fn what_was_typed_about_one_patient_does_not_come_under_the_one_that_is_picked() {
    let answer = |request: &Request| {
        let who = match request.value("who").as_str() {
            "" => "1".to_owned(),
            who => who.to_owned(),
        };
        let chosen = if who == "2" { "selected" } else { "" };
        Answer::page(
            "Tasks",
            &format!(
                r#"<h1>Patient {who}</h1><form id="whose" action="/" data-live><label for="who">Patient</label>
                   <select id="who" name="who"><option value="1">One</option><option value="2" {chosen}>Two</option>
                   </select></form><form id="task" method="post" action="/tasks">
                   <input type="hidden" name="patient" value="{who}">
                   <label for="what">Task</label><input id="what" name="what"></form>"#
            ),
        )
    };
    on(answer, |page, _| {
        type_into(page, "Task", "Call back")?;
        page.choose(&field("Patient"), "Two")?;
        page.sees(&heading("Patient 2"))?;
        holds(page, "document.getElementById('what').value === ''")
    });
}

#[test]
fn a_page_that_says_that_nobody_is_signed_in_is_shown() {
    let answer = |request: &Request| match request.path() {
        "/patients/check" => {
            Answer::page("Sign in", "<h1>Your session is over</h1>").with_status(401)
        }
        _ => register(request, ""),
    };
    on(answer, |page, _| {
        page.tolerates("401")?;
        type_into(page, "Name", "Ana")?;
        page.sees(&heading("Your session is over"))?;
        page.does_not_see(&selector("#register"))
    });
}

/// A choice that is saved as soon as it is made.
fn room(request: &Request) -> Answer {
    let is_chosen = |name: &str| match request.value("room") == name {
        true => "selected",
        false => "",
    };
    Answer::page(
        "Visit",
        &format!(
            r#"{BANNER}<h1>Visit</h1><a href="/other">Other</a><form id="room" method="post" action="/room" data-live>
               <label for="where">Room</label><select id="where" name="room"><option>Nowhere</option>
               <option {}>One</option><option {}>Two</option><option {}>Three</option></select></form>
               <p id="saved">In {}</p>"#,
            is_chosen("One"),
            is_chosen("Two"),
            is_chosen("Three"),
            request.value("room")
        ),
    )
}

/// The rooms the server was told, in the order in which it heard of them.
fn rooms(server: &Server) -> Vec<String> {
    let asked = server.asked("/room");
    asked.iter().map(|asked| asked.value("room")).collect()
}

#[test]
fn changes_reach_the_server_one_after_the_other_and_the_last_one_counts() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.value("room").as_str() {
            "One" => room(request).held_back(&gate),
            _ => room(request),
        }
    };
    on(answer, |page, server| {
        for name in ["One", "Two", "Three"] {
            page.choose(&field("Room"), name)?;
        }
        wait(300);
        assert_eq!(rooms(server), ["One"]);
        gate.open();
        page.sees(&text("In Three"))?;
        holds(page, "document.getElementById('where').value === 'Three'")?;
        assert_eq!(rooms(server), ["One", "Three"]);
        Ok(())
    });
}

#[test]
fn a_choice_that_got_no_answer_stays_and_nothing_claims_that_it_was_saved() {
    let answer = |request: &Request| match (request.path(), request.value("room").as_str()) {
        ("/health", _) => Answer::text("fine"),
        (_, "Two") => Answer::silence(),
        _ => room(request),
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.choose(&field("Room"), "Two")?;
        page.sees(&text("It is not certain whether this was saved."))?;
        holds(page, "document.getElementById('where').value === 'Two'")?;
        assert_eq!(rooms(server), ["Two"]);
        Ok(())
    });
}

#[test]
fn the_last_change_is_sent_and_a_failure_said_although_somebody_has_gone_on() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match (request.path(), request.value("room").as_str()) {
            ("/other", _) => Answer::page("Other", &format!("{BANNER}<h1>Other</h1>")),
            ("/health", _) => Answer::text("fine"),
            (_, "One") => room(request).held_back(&gate),
            (_, "Two") => Answer::silence(),
            _ => room(request),
        }
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.choose(&field("Room"), "One")?;
        page.choose(&field("Room"), "Two")?;
        page.press(&link("Other"))?;
        page.sees(&heading("Other"))?;
        assert_eq!(rooms(server), ["One"]);
        gate.open();
        page.sees(&text("It is not certain whether this was saved."))?;
        assert_eq!(rooms(server), ["One", "Two"]);
        Ok(())
    });
}
