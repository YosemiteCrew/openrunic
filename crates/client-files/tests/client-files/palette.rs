use openrunic_browser_tests::{Find, button, field, heading, role, selector, text};
use serde_json::json;

use crate::support::{Answer, Gate, Request, has_focus, holds, on, on_with, press_from_to, wait};

/// A page with the commands of the whole app on it, and patients that the server looks for.
fn app(request: &Request) -> Answer {
    app_with(request, r#"closedby="any""#)
}

fn app_with(request: &Request, closing: &str) -> Answer {
    let found = match request.address.contains("q=Tes") {
        true => {
            r#"<a id="p1" role="option" href="/patients/1" tabindex="-1">Patientsson, Testina</a>"#
        }
        false => "",
    };
    Answer::page(
        "Home",
        &format!(
            r##"<main id="main" tabindex="-1"><h1>{}</h1>
            <button type="button" id="open" command="show-modal" commandfor="palette" data-key="mod+k">Commands</button>
            <label for="reason">Reason</label><input id="reason"></main>
            <dialog id="palette" data-modal {closing} aria-label="Commands">
            <form action="/find" data-live data-into="#patients"><input id="find" name="q" role="combobox"
                aria-label="Find" aria-controls="options" aria-expanded="true" aria-autocomplete="list"
                autocomplete="off" data-filter="apart" autofocus></form>
            <div id="options" role="listbox" aria-label="Commands">
            <div role="group" aria-label="Go to" id="go">
                <a id="reports" role="option" href="/reports" tabindex="-1">Reports</a>
                <a id="to-reason" role="option" href="#reason" tabindex="-1">Reason for the visit</a>
                <button id="print" type="button" role="option" tabindex="-1" data-print hidden>Print</button>
                <a id="export" role="option" href="/visits.csv" download tabindex="-1">Export the visits</a></div>
            <div role="group" aria-label="Patients" id="patients" data-found data-for="{}">{found}</div>
            <p id="none" data-none hidden>Nothing for <b data-typed></b></p></div></dialog>"##,
            request.path(),
            request.value("q")
        ),
    )
}

fn option(words: &str) -> Find {
    role("option", words)
}

const IS_OPEN: &str = "document.getElementById('palette').matches(':modal')";

#[test]
fn a_key_opens_the_commands_and_the_same_key_closes_them() {
    on(app, |page, _| {
        page.press(&selector("#reason"))?;
        page.press_key("Control+k")?;
        holds(page, IS_OPEN)?;
        has_focus(page, "find")?;
        page.press_key("Control+k")?;
        holds(page, &format!("!{IS_OPEN}"))?;
        has_focus(page, "reason")
    });
}

#[test]
fn a_key_that_is_held_down_opens_the_commands_once() {
    on(app, |page, _| {
        page.press_key("Control+k")?;
        holds(page, IS_OPEN)?;
        let again = json!({ "type": "rawKeyDown", "key": "k", "code": "KeyK", "modifiers": 2,
            "windowsVirtualKeyCode": 75, "autoRepeat": true });
        page.command("Input.dispatchKeyEvent", again)?;
        wait(200);
        holds(page, IS_OPEN)
    });
}

#[test]
fn escape_and_a_press_beside_them_close_the_commands() {
    on(app, |page, _| {
        page.press(&button("Commands"))?;
        holds(page, IS_OPEN)?;
        page.press_key("Escape")?;
        holds(page, &format!("!{IS_OPEN}"))?;
        has_focus(page, "open")?;
        page.press(&button("Commands"))?;
        holds(page, IS_OPEN)?;
        press_from_to(page, (5, 700), (5, 700))?;
        holds(page, &format!("!{IS_OPEN}"))
    });
}

/// A browser that does not know `command` and `closedby` yet. This one does, so the page leaves the
/// second one out and only the program is told of it. What the program does by itself is counted.
const OLDER: &str = "{
    delete HTMLButtonElement.prototype.command;
    delete HTMLDialogElement.prototype.closedBy;
    const { getAttribute } = Element.prototype, { showModal, close } = HTMLDialogElement.prototype;
    Element.prototype.getAttribute = function (name) {
        return name === 'closedby' && this.id === 'palette' ? 'any' : getAttribute.call(this, name);
    };
    window.done = [];
    HTMLDialogElement.prototype.showModal = function () { done.push('open'); showModal.call(this) };
    HTMLDialogElement.prototype.close = function () { done.push('close'); close.call(this) };
}";

#[test]
fn an_older_browser_opens_and_closes_the_commands_as_well() {
    let app = |request: &Request| app_with(request, "");
    on_with(OLDER, app, |page, _| {
        page.press(&button("Commands"))?;
        holds(page, IS_OPEN)?;
        has_focus(page, "find")?;
        press_from_to(page, (5, 700), (5, 700))?;
        holds(page, &format!("!{IS_OPEN}"))?;
        has_focus(page, "open")?;
        holds(page, "done.join() === 'open,close'")
    });
}

#[test]
fn the_tab_key_stays_in_the_field_of_the_commands() {
    on(app, |page, _| {
        page.press_key("Control+k")?;
        for keys in ["Tab", "Shift+Tab", "Tab"] {
            has_focus(page, "find")?;
            page.press_key(keys)?;
        }
        has_focus(page, "find")?;
        holds(page, IS_OPEN)
    });
}

#[test]
fn choosing_a_command_closes_them_and_goes_there() {
    on(app, |page, _| {
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        page.type_text("rep")?;
        page.press_key("Enter")?;
        page.sees(&heading("/reports"))?;
        holds(page, &format!("!{IS_OPEN} && isTheSame"))
    });
}

#[test]
fn a_command_can_lead_to_a_field_on_the_same_page() {
    on(app, |page, server| {
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        page.type_text("reason")?;
        page.press_key("Enter")?;
        holds(page, &format!("!{IS_OPEN}"))?;
        has_focus(page, "reason")?;
        assert_eq!(server.asked("/").len(), 1);
        Ok(())
    });
}

#[test]
fn a_command_can_print_the_page() {
    on(app, |page, _| {
        page.evaluate(
            "window.print = () => window.printed = document.querySelector(':modal') === null",
        )?;
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        page.type_text("print")?;
        page.press_key("Enter")?;
        holds(page, "window.printed === true")
    });
}

#[test]
fn letters_that_stand_apart_find_a_page_and_neither_a_button_nor_a_file() {
    on(app, |page, server| {
        page.evaluate("window.print = () => window.printed = true")?;
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        // All three have these letters in this order, and only one of them is a page.
        page.type_text("prt")?;
        page.sees(&option("Reports"))?;
        page.does_not_see(&option("Print"))?;
        page.does_not_see(&option("Export the visits"))?;
        // Only the button and the file have these.
        page.fill(&selector("#find"), "pit")?;
        page.sees(&text("Nothing for pit"))?;
        page.press_key("Enter")?;
        page.fill(&selector("#find"), "visits")?;
        page.sees(&option("Export the visits"))?;
        page.fill(&selector("#find"), "rprt")?;
        page.press_key("Enter")?;
        page.sees(&heading("/reports"))?;
        assert!(server.asked("/visits.csv").is_empty());
        holds(page, "window.printed === undefined")
    });
}

#[test]
fn patients_the_server_has_found_are_not_looked_through_a_second_time() {
    on(app, |page, server| {
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        page.type_text("Tes")?;
        page.sees(&option("Patientsson, Testina"))?;
        page.does_not_see(&selector("#none"))?;
        // It is not in the words of the option, and the server knows better.
        page.type_text(" 4711")?;
        page.wait_until("the second question", |_| {
            Ok(server.asked("/find").len() == 2)
        })?;
        page.sees(&option("Patientsson, Testina"))?;
        has_focus(page, "find")?;
        page.press_key("Enter")?;
        page.sees(&heading("/patients/1"))
    });
}

#[test]
fn what_was_looked_for_is_gone_when_the_commands_are_opened_again() {
    on(app, |page, _| {
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        page.type_text("nothing like it")?;
        page.sees(&text("Nothing for nothing like it"))?;
        page.press_key("Escape")?;
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        holds(page, "document.getElementById('find').value === ''")?;
        page.sees(&option("Reports"))?;
        page.does_not_see(&selector("#none"))
    });
}

#[test]
fn a_key_that_is_a_letter_is_not_taken_from_somebody_who_types() {
    let answer = |request: &Request| {
        Answer::page(
            "Home",
            &format!(
                r#"<h1>{}</h1><a href="/new" data-key="n">New</a><label for="note">Note</label><input id="note">"#,
                request.path()
            ),
        )
    };
    on(answer, |page, _| {
        page.press(&field("Note"))?;
        page.type_text("n")?;
        holds(page, "document.getElementById('note').value === 'n'")?;
        page.sees(&heading("/"))?;
        page.evaluate("document.activeElement.blur()")?;
        page.press_key("n")?;
        page.sees(&heading("/new"))
    });
}

#[test]
fn enter_does_not_choose_what_was_found_for_fewer_letters() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.value("q").as_str() {
            "Tes4" => app(request).held_back(&gate),
            _ => app(request),
        }
    };
    on(answer, |page, server| {
        page.press_key("Control+k")?;
        has_focus(page, "find")?;
        page.type_text("Tes")?;
        page.sees(&option("Patientsson, Testina"))?;
        page.type_text("4")?;
        page.press_key("Enter")?;
        page.wait_until("the second question", |_| {
            Ok(server.asked("/find").len() == 2)
        })?;
        page.press_key("Enter")?;
        wait(200);
        holds(page, IS_OPEN)?;
        assert_eq!(server.asked("/patients/1").len(), 0);
        gate.open();
        holds(
            page,
            "document.getElementById('patients').dataset.for === 'Tes4'",
        )?;
        page.press_key("Enter")?;
        page.sees(&heading("/patients/1"))
    });
}
