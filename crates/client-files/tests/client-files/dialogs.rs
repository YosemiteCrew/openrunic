use openrunic_browser_tests::{button, exactly, field, heading, link, selector};

use crate::support::{
    Answer, Gate, Request, has_focus, holds, on, on_with, press_from_to, starts, wait,
};

/// A list, with a dialog over it when the address asks for one.
fn app(request: &Request) -> Answer {
    let over = match request.path() {
        "/register" => {
            r#"<div class="scrim"><dialog id="dialog" data-modal open tabindex="-1" aria-label="Register">
               <label for="name">Name</label><input id="name" autofocus>
               <a id="close" href="/" data-close>Cancel</a></dialog></div>"#
        }
        "/filter" => {
            r#"<div class="scrim"><dialog id="drawer" data-modal open closedby="any" tabindex="-1" aria-label="Filter">
               <a id="close" href="/" data-close>Close</a></dialog></div>"#
        }
        "/wait" => {
            r#"<div class="scrim"><dialog id="dialog" data-modal open tabindex="-1" aria-label="Wait">
               <button id="only">Nothing else to do</button></dialog></div>"#
        }
        "/read" => {
            r#"<div class="scrim"><dialog id="dialog" data-modal open tabindex="-1" aria-label="Read">
               Being signed.</dialog></div>"#
        }
        _ => "",
    };
    Answer::page(
        "Patients",
        &format!(
            r#"<main id="main" tabindex="-1"><h1>Patients</h1><a id="register" href="/register">Register</a>
               <a id="filter" href="/filter">Filter</a> <a id="wait" href="/wait">Wait</a>
               <a id="read" href="/read">Read</a></main>{over}"#
        ),
    )
}

const IS_FREE: &str = "!document.querySelector('[inert]')";

#[test]
fn a_dialog_takes_the_focus_and_gives_it_back() {
    on(app, |page, _| {
        page.press(&link("Register"))?;
        has_focus(page, "name")?;
        holds(page, "document.getElementById('main').inert")?;
        holds(
            page,
            "!document.getElementById('dialog').closest('[inert]')",
        )?;
        page.press_key("Escape")?;
        page.arrives_at("/")?;
        page.does_not_see(&selector("#dialog"))?;
        has_focus(page, "register")?;
        holds(page, IS_FREE)
    });
}

/// A note, with a question that is fetched as a part of the page.
fn note(request: &Request) -> Answer {
    let question = match request.path() {
        "/question" => {
            r##"<dialog id="dialog" data-modal open tabindex="-1" aria-label="Sign">
               <button id="yes" autofocus>Sign it</button>
               <a id="close" href="/" data-into="#question" data-close>Cancel</a></dialog>"##
        }
        _ => "",
    };
    Answer::page(
        "Note",
        &format!(
            r##"<main id="main" tabindex="-1"><h1>Note</h1>
               <a id="sign" href="/question" data-into="#question">Sign note</a></main>
               <div id="question">{question}</div>"##
        ),
    )
}

#[test]
fn a_dialog_that_comes_with_a_part_of_the_page_gives_the_focus_back_too() {
    on(note, |page, _| {
        page.press(&link("Sign note"))?;
        has_focus(page, "yes")?;
        page.press_key("Escape")?;
        page.does_not_see(&selector("#dialog"))?;
        has_focus(page, "sign")?;
        holds(page, IS_FREE)
    });
}

#[test]
fn a_dialog_that_was_there_from_the_start_works_the_same() {
    on(app, |page, _| {
        page.open("/register")?;
        starts(page)?;
        has_focus(page, "name")?;
        holds(page, "document.getElementById('main').inert")?;
        page.press(&link("Cancel"))?;
        page.does_not_see(&selector("#dialog"))?;
        holds(page, IS_FREE)?;
        holds(page, "document.activeElement !== document.body")
    });
}

#[test]
fn tab_goes_round_inside_a_dialog() {
    on(app, |page, _| {
        page.press(&link("Register"))?;
        has_focus(page, "name")?;
        for (keys, id) in [
            ("Tab", "close"),
            ("Tab", "name"),
            ("Shift+Tab", "close"),
            ("Shift+Tab", "name"),
        ] {
            page.press_key(keys)?;
            has_focus(page, id)?;
        }
        Ok(())
    });
}

#[test]
fn a_dialog_without_a_place_to_begin_has_the_focus_itself() {
    on(app, |page, _| {
        page.press(&link("Filter"))?;
        has_focus(page, "drawer")?;
        page.press_key("Shift+Tab")?;
        has_focus(page, "close")
    });
}

#[test]
fn a_press_beside_it_closes_a_drawer_and_not_a_dialog() {
    on(app, |page, _| {
        let (inside, beside) = ((300, 120), (900, 500));
        page.press(&link("Filter"))?;
        page.sees(&selector("#drawer"))?;
        // Somebody marks a text and lets go beside the drawer.
        press_from_to(page, inside, beside)?;
        page.sees(&selector("#drawer"))?;
        press_from_to(page, beside, beside)?;
        page.does_not_see(&selector("#drawer"))?;
        page.arrives_at("/")?;
        has_focus(page, "filter")?;
        holds(page, IS_FREE)?;
        page.press(&link("Register"))?;
        page.sees(&selector("#dialog"))?;
        press_from_to(page, beside, beside)?;
        page.press_key("Tab")?;
        page.sees(&selector("#dialog"))?;
        holds(
            page,
            "document.getElementById('dialog').contains(document.activeElement)",
        )
    });
}

#[test]
fn nobody_is_left_without_a_place_when_what_opened_a_drawer_is_gone() {
    let answer = |request: &Request| match request.path() {
        "/filter" => Answer::page(
            "Filter",
            r#"<main id="main" tabindex="-1"><h1>Filter</h1></main><div class="scrim">
               <dialog id="drawer" data-modal open closedby="any" tabindex="-1" aria-label="Filter">
               <a href="/" data-close>Close</a></dialog></div>"#,
        ),
        _ => Answer::page(
            "Patients",
            r#"<main id="main" tabindex="-1"><h1>Patients</h1><p><a href="/filter">Filter</a></p></main>"#,
        ),
    };
    on(answer, |page, _| {
        page.press(&link("Filter"))?;
        has_focus(page, "drawer")?;
        press_from_to(page, (900, 500), (900, 500))?;
        page.sees(&heading("Patients"))?;
        holds(page, "document.activeElement !== document.body")
    });
}

#[test]
fn a_dialog_that_has_to_be_answered_does_not_go_away() {
    on(app, |page, _| {
        page.press(&link("Wait"))?;
        has_focus(page, "dialog")?;
        page.press_key("Escape")?;
        page.press_key("Tab")?;
        has_focus(page, "only")?;
        page.sees(&selector("#dialog"))
    });
    // Nothing in this one can have the focus, so it stays with the dialog.
    on(app, |page, _| {
        page.press(&link("Read"))?;
        for keys in ["Tab", "Shift+Tab", "Escape"] {
            has_focus(page, "dialog")?;
            page.press_key(keys)?;
        }
        has_focus(page, "dialog")
    });
}

#[test]
fn a_question_inside_a_form_is_left_without_losing_what_was_typed() {
    let form = |rest: &str, value: &str| {
        Answer::page(
            "Note",
            &format!(
                r#"<h1>Note</h1><form id="note" method="post" action="/note"><label for="text">Text</label>
                   <textarea id="text" name="text">{value}</textarea>
                   <button id="sign" name="step" value="ask">Sign</button>{rest}</form>"#
            ),
        )
    };
    let answer = move |request: &Request| match request.body.ends_with("step=ask") {
        true => form(
            r#"<div class="scrim"><dialog id="sure" data-modal open tabindex="-1" role="alertdialog" aria-label="Sign?">
               <button id="yes" name="step" value="sign">Sign it</button>
               <button id="no" name="step" value="change" formnovalidate data-close>Go back</button></dialog></div>"#,
            "Coughs",
        ),
        false => form(
            "",
            if request.body.is_empty() {
                ""
            } else {
                "Coughs"
            },
        ),
    };
    on(answer, |page, server| {
        page.press(&selector("#text"))?;
        page.type_text("Coughs")?;
        page.press(&button(exactly("Sign")))?;
        page.sees(&selector("#sure"))?;
        page.press_key("Escape")?;
        page.does_not_see(&selector("#sure"))?;
        holds(page, "document.getElementById('text').value === 'Coughs'")?;
        has_focus(page, "sign")?;
        let sent = server.asked("/note");
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].body, "text=Coughs&step=change");
        Ok(())
    });
}

/// Navigation that the browser itself opens over a small screen.
fn small_screen(request: &Request) -> Answer {
    Answer::page(
        "Home",
        &format!(
            r#"<button id="menu" popovertarget="navigation">Menu</button>
               <nav id="navigation" popover data-modal tabindex="-1" aria-label="Main">
               <a id="one" href="/one">One</a> <a id="two" href="/two">Two</a></nav>
               <main id="main" tabindex="-1"><h1>{}</h1></main>"#,
            request.path()
        ),
    )
}

#[test]
fn a_drawer_the_browser_opens_is_a_dialog_while_it_is_open() {
    on(small_screen, |page, _| {
        let drawer = "document.getElementById('navigation')";
        page.press(&button("Menu"))?;
        holds(
            page,
            &format!("{drawer}.role === 'dialog' && {drawer}.ariaModal === 'true'"),
        )?;
        holds(page, "document.getElementById('main').inert")?;
        has_focus(page, "one")?;
        for (keys, id) in [("Tab", "two"), ("Tab", "one"), ("Shift+Tab", "two")] {
            page.press_key(keys)?;
            has_focus(page, id)?;
        }
        page.press_key("Escape")?;
        holds(page, &format!("!{drawer}.matches(':popover-open')"))?;
        holds(page, &format!("!{drawer}.role && !{drawer}.ariaModal"))?;
        holds(page, IS_FREE)?;
        has_focus(page, "menu")
    });
}

#[test]
fn a_button_gets_the_focus_back_that_never_had_it() {
    // Safari leaves the focus where it was when somebody clicks a button, as this click of a script does.
    let click = "document.getElementById('menu').dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }))";
    let answer = |request: &Request| match request.path() {
        "/menu" => small_screen(request),
        _ => Answer::page(
            "Ask",
            r#"<button id="menu" command="show-modal" commandfor="ask">Ask</button>
               <dialog id="ask" data-modal aria-label="Ask"><input id="one" aria-label="Name"></dialog>"#,
        ),
    };
    on(answer, |page, _| {
        for address in ["/dialog", "/menu"] {
            page.open(address)?;
            starts(page)?;
            holds(page, "document.activeElement === document.body")?;
            page.evaluate(click)?;
            has_focus(page, "one")?;
            page.press_key("Escape")?;
            has_focus(page, "menu")?;
        }
        Ok(())
    });
}

#[test]
fn following_a_link_in_a_menu_closes_the_menu() {
    on(small_screen, |page, _| {
        page.press(&button("Menu"))?;
        page.press(&link("One"))?;
        page.sees(&heading("/one"))?;
        holds(page, "!document.querySelector(':popover-open')")?;
        holds(page, IS_FREE)?;
        has_focus(page, "menu")
    });
}

#[test]
fn a_button_closes_its_dialog_in_an_older_browser_as_well() {
    // That one does not know `command`. This one does, so what the program does by itself is counted.
    let older = "delete HTMLButtonElement.prototype.command;
        const { close } = HTMLDialogElement.prototype;
        window.times = 0;
        HTMLDialogElement.prototype.close = function () { times++; close.call(this) };";
    let body = r#"<button id="help" command="show-modal" commandfor="words">Help</button>
        <dialog id="words" data-modal aria-label="Help">
        <button command="close" commandfor="words">I see</button></dialog>"#;
    on_with(
        older,
        move |_| Answer::page("Chart", body),
        |page, _| {
            page.press(&button("Help"))?;
            page.press(&button("I see"))?;
            holds(
                page,
                "!document.getElementById('words').open && times === 1",
            )?;
            has_focus(page, "help")
        },
    );
}

#[test]
fn a_page_that_comes_closes_what_the_browser_has_opened_over_the_one_before() {
    // Both are on every page, so they would stay open.
    let answer = |request: &Request| {
        Answer::page(
            "Chart",
            &format!(
                r#"<h1>Page {}</h1><button id="help" command="show-modal" commandfor="words">Help</button>
                   <button id="menu" popovertarget="places">Menu</button>
                   <dialog id="words" data-modal aria-label="Help"><a href="/guide">Guide</a></dialog>
                   <div id="places" popover>Places</div>"#,
                request.path()
            ),
        )
    };
    let is_closed = "!document.querySelector('dialog[open], :popover-open')";
    on(answer, |page, _| {
        page.press(&button("Help"))?;
        page.press(&link("Guide"))?;
        page.sees(&heading("Page /guide"))?;
        holds(page, is_closed)?;
        has_focus(page, "help")?;
        page.press(&button("Menu"))?;
        holds(page, &format!("!({is_closed})"))?;
        page.evaluate("history.back()")?;
        page.sees(&heading(exactly("Page /")))?;
        holds(page, is_closed)
    });
}

#[test]
fn a_panel_beside_the_page_leaves_the_page_usable() {
    let answer = |request: &Request| {
        let panel = match request.path() {
            "/assistant" => {
                r#"<aside id="panel" data-panel tabindex="-1" aria-label="Assistant">
                   <label for="ask">Question</label><textarea id="ask" autofocus></textarea>
                   <a id="close" href="/" data-close>Close</a></aside>"#
            }
            _ => "",
        };
        Answer::page(
            "Chart",
            &format!(
                r#"<main id="main" tabindex="-1"><h1>Chart</h1><a id="open" href="/assistant">Assistant</a>
                   <label for="note">Note</label><input id="note"></main>{panel}"#
            ),
        )
    };
    on(answer, |page, _| {
        page.press(&link("Assistant"))?;
        has_focus(page, "ask")?;
        holds(page, IS_FREE)?;
        page.press(&selector("#note"))?;
        page.press_key("Escape")?;
        page.sees(&selector("#panel"))?;
        page.press(&selector("#ask"))?;
        page.press_key("Escape")?;
        page.does_not_see(&selector("#panel"))?;
        has_focus(page, "open")
    });
}

/// A page with something beside it that opens and closes with the pieces of an answer, and stays while the page changes.
fn beside_the_page(request: &Request) -> Answer {
    let replaces = |content: &str| {
        let piece =
            format!("<template data-into=\"#place\" data-how=\"replace\">{content}</template>");
        Answer::in_pieces(&[(0, &piece)])
    };
    match request.path() {
        "/open" => replaces(
            r#"<aside id="panel" data-panel tabindex="-1" aria-label="Assistant">
               <label for="ask">Question</label><textarea id="ask" autofocus></textarea>
               <form method="post" action="/close" data-stream><button data-close>Close</button></form></aside>"#,
        ),
        "/close" => replaces(""),
        _ => Answer::page(
            "Chart",
            r#"<main id="main" tabindex="-1"><h1>Chart</h1><a href="/labs">Labs</a>
               <form method="post" action="/open" data-stream><button id="open">Assistant</button></form></main>
               <div id="beside" data-keep><div id="place"></div></div>"#,
        ),
    }
}

#[test]
fn a_panel_that_comes_with_an_answer_takes_the_focus_and_gives_it_back() {
    on(beside_the_page, |page, _| {
        page.press(&selector("#open"))?;
        has_focus(page, "ask")?;
        page.press_key("Escape")?;
        page.does_not_see(&selector("#panel"))?;
        has_focus(page, "open")
    });
}

#[test]
fn a_page_that_changes_beside_a_panel_does_not_put_the_focus_into_it() {
    on(beside_the_page, |page, _| {
        page.press(&selector("#open"))?;
        has_focus(page, "ask")?;
        page.press(&link("Labs"))?;
        holds(page, "location.pathname === '/labs'")?;
        page.sees(&selector("#panel"))?;
        holds(
            page,
            "!document.getElementById('panel').contains(document.activeElement)",
        )
    });
}

/// A dialog with two fields and a way to another dialog.
fn two_dialogs(request: &Request) -> Answer {
    let dialog = match request.path() {
        "/first" => {
            r#"<dialog id="first" data-modal open tabindex="-1" aria-label="First">
               <input id="name" aria-label="Name" autofocus> <input id="born" aria-label="Born">
               <a href="/second">Another one</a></dialog>"#
        }
        "/second" => {
            r#"<dialog id="second" data-modal open tabindex="-1" aria-label="Second">
               <a href="/" data-close>Close</a></dialog>"#
        }
        _ => "",
    };
    let page = r#"<main id="main" tabindex="-1"><a id="open" href="/first">Open</a></main>"#;
    Answer::page("Desk", &format!("{page}{dialog}"))
}

/// Somebody who is faster than the program, and is in a field of a dialog before it has started.
const FASTER: &str = "new MutationObserver((_, watching) => {
    const born = document.getElementById('born');
    if (born) { watching.disconnect(); born.focus() }
}).observe(document, { childList: true, subtree: true })";

#[test]
fn whoever_writes_in_a_dialog_before_the_program_is_there_goes_on_where_they_are() {
    on_with(FASTER, two_dialogs, |page, _| {
        page.open("/first")?;
        starts(page)?;
        holds(page, "document.getElementById('main').inert")?;
        has_focus(page, "born")
    });
}

#[test]
fn a_dialog_in_the_place_of_another_gives_the_focus_back_to_what_opened_the_first() {
    on(two_dialogs, |page, _| {
        page.press(&link("Open"))?;
        page.press(&link("Another one"))?;
        page.sees(&selector("#second"))?;
        page.press_key("Escape")?;
        page.does_not_see(&selector("#second"))?;
        has_focus(page, "open")
    });
}

#[test]
fn escape_closes_the_dialog_in_a_panel_and_not_the_panel() {
    let answer = |request: &Request| {
        let dialog = match request.path() {
            "/" => {
                r#"<div class="scrim"><dialog id="dialog" data-modal open tabindex="-1" aria-label="Sure?">
                   <a href="/kept" data-close>No</a></dialog></div>"#
            }
            _ => "",
        };
        let panel = format!(
            r#"<aside id="panel" data-panel tabindex="-1" aria-label="Assistant">
               <a href="/closed" data-close>Close</a>{dialog}</aside>"#
        );
        Answer::page("Chart", &panel)
    };
    on(answer, |page, _| {
        has_focus(page, "dialog")?;
        page.press_key("Escape")?;
        page.arrives_at("/kept")
    });
}

#[test]
fn a_form_that_was_looked_over_is_empty_when_its_dialog_opens_again() {
    let answer = |request: &Request| {
        let name = request.value("name");
        Answer::page(
            "Ask",
            &format!(
                r#"<button command="show-modal" commandfor="ask">Ask</button>
                   <dialog id="ask" data-modal aria-label="Ask"><form id="question" method="post" action="/ask"
                   data-live="/check"><label for="name">Name</label><input id="name" name="name" value="{name}">
                   </form></dialog>"#
            ),
        )
    };
    on(answer, |page, _| {
        page.press(&button("Ask"))?;
        page.press(&field("Name"))?;
        page.type_text("Ana")?;
        holds(
            page,
            "document.getElementById('name').defaultValue === 'Ana'",
        )?;
        page.press_key("Escape")?;
        page.does_not_see(&selector("#ask"))?;
        holds(page, "document.getElementById('name').value === ''")
    });
}

#[test]
fn a_list_nothing_was_picked_from_is_so_again_when_a_dialog_is_closed() {
    let body = r#"<button command="show-modal" commandfor="ask">Ask</button>
        <dialog id="ask" data-modal aria-label="Ask"><form><label for="why">Why</label>
        <select id="why"><option value="" disabled selected>Choose</option><option value="a">Pain</option></select>
        </form></dialog>"#;
    on(
        move |_| Answer::page("Ask", body),
        |page, _| {
            page.press(&button("Ask"))?;
            page.choose(&selector("#why"), "Pain")?;
            page.press_key("Escape")?;
            page.does_not_see(&selector("#ask"))?;
            holds(page, "document.getElementById('why').value === ''")
        },
    );
}

/// The question before money goes back, with a way out of it.
fn refund(request: &Request, answer: &Answer) -> Answer {
    let (over, kind) = match request.path() {
        "/refund" => return answer.clone(),
        "/ask" => ("dialog", ""),
        "/aside" => ("drawer", r#"closedby="any""#),
        _ if request.address.contains("done") => return Answer::page("Bill", "<h1>Refunded</h1>"),
        _ => ("", ""),
    };
    let dialog = format!(
        r#"<div class="scrim"><dialog id="{over}" data-modal open {kind} tabindex="-1" aria-label="Refund">
           <form method="post" action="/refund"><a id="keep" href="/" data-close>Keep the payment</a>
           <button id="refund">Refund</button></form></dialog></div>"#
    );
    let dialog = if over.is_empty() {
        String::new()
    } else {
        dialog
    };
    let ways = r#"<a href="/ask">Ask</a> <a href="/aside">Beside</a>"#;
    Answer::page(
        "Bill",
        &format!("<main id=\"main\"><h1>Bill</h1>{ways}</main>{dialog}"),
    )
}

const IS_ASKING: &str = "!!document.querySelector('dialog[open] #keep')";

#[test]
fn nobody_gets_out_of_a_question_while_what_it_asks_about_is_being_done() {
    for way in ["Ask", "Beside"] {
        let gate = Gate::default();
        let answer = Answer::leads_to("/?done=1").held_back(&gate);
        on(
            move |request| refund(request, &answer),
            |page, server| {
                page.press(&link(way))?;
                page.press(&button("Refund"))?;
                page.wait_until("it is sent", |_| Ok(!server.asked("/refund").is_empty()))?;
                page.evaluate(
                    "window.closings = 0; addEventListener('close', () => closings++, true)",
                )?;
                page.evaluate("document.getElementById('keep').click()")?;
                page.press_key("Escape")?;
                press_from_to(page, (2, 2), (2, 2))?;
                wait(200);
                holds(page, &format!("{IS_ASKING} && closings === 0"))?;
                // A phone closes it without asking the page when somebody goes back twice.
                page.evaluate("document.querySelector('dialog').close()")?;
                holds(page, &format!("{IS_ASKING} && closings === 1"))?;
                holds(page, "document.getElementById('main').inert")?;
                assert_eq!(server.asked("/").len(), 1, "nothing leads away from it");
                gate.open();
                page.sees(&heading("Refunded"))?;
                holds(page, IS_FREE)
            },
        );
    }
}

#[test]
fn the_way_out_of_a_question_is_open_again_when_nothing_was_done() {
    let refused = Answer::page(
        "Bill",
        r#"<main id="main"><h1>Bill</h1></main><div class="scrim"><dialog id="dialog" data-modal open tabindex="-1"
           aria-label="Refund"><form method="post" action="/refund"><p>Say why.</p>
           <a id="keep" href="/" data-close>Keep the payment</a><button id="refund">Refund</button></form></dialog></div>"#,
    );
    for answer in [refused.with_status(422), Answer::silence()] {
        on(
            move |request| refund(request, &answer),
            |page, server| {
                page.tolerates("422")?;
                page.tolerates("ERR_EMPTY_RESPONSE")?;
                page.press(&link("Ask"))?;
                page.press(&button("Refund"))?;
                page.wait_until("it is sent", |_| Ok(!server.asked("/refund").is_empty()))?;
                holds(
                    page,
                    "!document.querySelector('[aria-busy], [aria-disabled]')",
                )?;
                page.press_key("Escape")?;
                page.arrives_at("/")?;
                holds(page, &format!("!({IS_ASKING})"))
            },
        );
    }
}

/// Looking for something changes nothing, so nobody has to wait for it.
#[test]
fn a_dialog_that_only_asks_for_something_can_be_closed_meanwhile() {
    let gate = Gate::default();
    let held = gate.clone();
    let answer = move |request: &Request| match request.address.as_str() {
        "/filter" => {
            let dialog = r#"<div class="scrim"><dialog id="dialog" data-modal open tabindex="-1" aria-label="Filter">
                <form action="/found"><a id="close" href="/" data-close>Close</a><button>Show</button></form></dialog></div>"#;
            Answer::page(
                "Filter",
                &format!("<main id=\"main\"><h1>Filter</h1></main>{dialog}"),
            )
        }
        "/" => Answer::page(
            "Patients",
            r#"<main id="main"><h1>Patients</h1><a href="/filter">Filter</a></main>"#,
        ),
        _ => Answer::page("Found", "<h1>Found</h1>").held_back(&held),
    };
    on(answer, |page, server| {
        page.press(&link("Filter"))?;
        page.press(&button("Show"))?;
        page.wait_until("it is asked for", |_| {
            Ok(!server.asked("/found").is_empty())
        })?;
        page.press_key("Escape")?;
        page.sees(&heading("Patients"))?;
        gate.open();
        wait(300);
        page.sees(&heading("Patients"))
    });
}
