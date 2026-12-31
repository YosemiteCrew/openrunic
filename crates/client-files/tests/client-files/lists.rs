use openrunic_browser_tests::{button, exactly, field, heading, link, selector, text};

use crate::support::{Answer, Request, has_focus, holds, is_said, on, press_from_to};

/// A field with a list of medicines the server has already looked for.
fn medicines(request: &Request) -> Answer {
    let title = match request.path() {
        "/" => "Order".to_owned(),
        path => format!("Order {path}"),
    };
    Answer::page(
        &title,
        r#"<label for="find">Medicine</label>
           <input id="find" role="combobox" aria-controls="found" aria-expanded="true" aria-autocomplete="list" autocomplete="off">
           <ul id="found" role="listbox" aria-label="Medicines">
           <li id="a" role="option"><a href="/amoxicillin" tabindex="-1">Amoxicillin</a></li>
           <li id="b" role="option"><a href="/ibuprofen" tabindex="-1">Ibuprofen</a></li>
           <li id="c" role="option"><a href="/paracetamol" tabindex="-1">Paracetamol</a></li></ul>"#,
    )
}

/// Which option the arrow keys are at, for the eye and for a screen reader.
const AT: &str = "[document.getElementById('find').getAttribute('aria-activedescendant'),
    ...[...document.querySelectorAll('[role=option][aria-selected=true]')].map(option => option.id)].join()";

#[test]
fn arrow_keys_go_through_a_list_while_the_focus_stays_in_the_field() {
    on(medicines, |page, _| {
        page.focus(&selector("#find"))?;
        holds(page, &format!("{AT} === 'a,a'"))?;
        for (key, at) in [
            ("ArrowDown", "b"),
            ("ArrowDown", "c"),
            ("ArrowDown", "a"),
            ("ArrowUp", "c"),
            ("Home", "a"),
            ("End", "c"),
        ] {
            page.press_key(key)?;
            holds(page, &format!("{AT} === '{at},{at}'"))?;
        }
        has_focus(page, "find")?;
        page.press_key("Enter")?;
        page.arrives_at("/paracetamol")?;
        holds(page, "document.title === 'Order /paracetamol'")
    });
}

#[test]
fn the_pointer_moves_through_a_list_as_well_and_leaves_the_focus() {
    on(medicines, |page, _| {
        page.focus(&selector("#find"))?;
        let place = page.area_of(&link("Paracetamol"))?;
        let (x, y) = (place.left + 5.0, place.top + 5.0);
        page.command(
            "Input.dispatchMouseEvent",
            serde_json::json!({ "type": "mouseMoved", "x": x, "y": y }),
        )?;
        holds(page, &format!("{AT} === 'c,c'"))?;
        has_focus(page, "find")?;
        // The arrow keys go on from there.
        page.press_key("ArrowUp")?;
        holds(page, &format!("{AT} === 'b,b'"))
    });
}

#[test]
fn an_option_the_arrow_keys_reach_is_brought_into_view() {
    let options: String = (1..20)
        .map(|number| format!(r#"<a id="o{number}" role="option" href="/{number}">{number}</a>"#))
        .collect();
    let body = format!(
        r#"<input id="find" role="combobox" aria-label="Number" aria-controls="found" aria-expanded="true">
           <div id="found" class="low" role="listbox" aria-label="Numbers">{options}</div>"#
    );
    on(
        move |_| Answer::page("Numbers", &body),
        |page, _| {
            page.focus(&selector("#find"))?;
            for (key, id) in [("End", "o19"), ("ArrowUp", "o18"), ("Home", "o1")] {
                page.press_key(key)?;
                holds(
                    page,
                    &format!(
                        "(() => {{
                            const list = document.getElementById('found').getBoundingClientRect();
                            const option = document.getElementById('{id}').getBoundingClientRect();
                            return option.top >= list.top - 1 && option.bottom <= list.bottom + 1;
                        }})()"
                    ),
                )?;
            }
            Ok(())
        },
    );
}

#[test]
fn an_option_is_chosen_with_the_mouse_and_the_field_keeps_the_focus() {
    on(medicines, |page, _| {
        page.focus(&selector("#find"))?;
        page.press(&link("Ibuprofen"))?;
        page.arrives_at("/ibuprofen")?;
        has_focus(page, "find")
    });
}

#[test]
fn an_option_can_be_pressed_beside_its_words() {
    on(medicines, |page, server| {
        page.focus(&selector("#find"))?;
        let place = page.area_of(&selector("#b"))?;
        let right = place.left + place.width - 5.0;
        let beside = (right as u32, (place.top + 5.0) as u32);
        press_from_to(page, beside, beside)?;
        page.arrives_at("/ibuprofen")?;
        has_focus(page, "find")?;
        assert_eq!(server.asked("/ibuprofen").len(), 1);
        Ok(())
    });
}

/// A list the program itself looks through.
const ROOMS: &str = r#"
    <h1 id="top" tabindex="-1">Rooms</h1>
    <label for="find">Room</label>
    <input id="find" role="combobox" aria-controls="rooms" aria-expanded="true" aria-autocomplete="list" autocomplete="off" data-filter>
    <div id="rooms" role="listbox" aria-label="Rooms">
        <div id="ground" role="group" aria-label="Ground floor">Ground floor <span id="count" data-count></span>
            <a id="lab" role="option" href="/lab" tabindex="-1" data-words="blood test">Laboratory</a>
            <a id="exam" role="option" href="/exam" tabindex="-1">Examination room</a></div>
        <div id="first" role="group" aria-label="First floor">First floor
            <a id="room" role="option" href="/room" tabindex="-1" data-label="Room 12">12</a></div>
        <p id="none" data-none hidden>There is no <b data-typed></b></p>
    </div>"#;

const SHOWN: &str = "[...document.querySelectorAll('#rooms [role=option]')]
    .filter(option => option.checkVisibility()).map(option => option.id).join()";

#[test]
fn a_field_filters_its_list_and_puts_the_best_match_first() {
    on(
        |_| Answer::page("Rooms", ROOMS),
        |page, server| {
            holds(page, &format!("{SHOWN} === 'lab,exam,room'"))?;
            holds(page, "document.getElementById('count').textContent === '2'")?;
            page.press(&selector("#find"))?;
            page.type_text("room")?;
            holds(page, &format!("{SHOWN} === 'exam,room'"))?;
            holds(page, "document.getElementById('count').textContent === '1'")?;
            holds(page, &format!("{AT} === 'exam,exam'"))?;
            page.type_text(" 1")?;
            holds(page, &format!("{SHOWN} === 'room'"))?;
            page.does_not_see(&text("Ground floor"))?;
            page.fill(&selector("#find"), "blood")?;
            holds(page, &format!("{SHOWN} === 'lab'"))?;
            page.fill(&selector("#find"), "attic")?;
            page.sees(&text("There is no attic"))?;
            holds(
                page,
                "!document.getElementById('find').hasAttribute('aria-activedescendant')",
            )?;
            page.press_key("ArrowDown")?;
            page.press_key("Enter")?;
            page.fill(&selector("#find"), "")?;
            holds(page, &format!("{SHOWN} === 'lab,exam,room'"))?;
            page.does_not_see(&selector("#none"))?;
            assert_eq!(server.asked("/").len(), 1);
            Ok(())
        },
    );
}

#[test]
fn enter_chooses_no_option_that_does_not_say_what_was_typed() {
    on(
        |_| Answer::page("Rooms", ROOMS),
        |page, server| {
            page.press(&selector("#find"))?;
            // The letters are all in "Laboratory", in this order and with others between them.
            page.type_text("lot")?;
            page.sees(&text("There is no lot"))?;
            holds(page, &format!("{SHOWN} === ''"))?;
            page.press_key("Enter")?;
            // What is typed next is the next thing the program does, and it has asked for nothing until then.
            page.type_text("s")?;
            page.sees(&text("There is no lots"))?;
            holds(page, "document.getElementById('find').value === 'lots'")?;
            assert!(server.asked("/lab").is_empty());
            Ok(())
        },
    );
}

#[test]
fn a_field_keeps_what_it_filters_when_the_page_changes_around_it() {
    let answer = |request: &Request| {
        let more = r#"<section id="board" data-every="1"><p id="time">"#;
        let time = format!(
            "{more}{}</p></section>",
            request.header("X-Openrunic-Unasked").is_some()
        );
        Answer::page("Rooms", &format!("{ROOMS}{time}"))
    };
    on(answer, |page, _| {
        page.press(&selector("#find"))?;
        page.type_text("blood")?;
        holds(page, &format!("{SHOWN} === 'lab'"))?;
        page.sees(&text(exactly("true")))?;
        holds(page, &format!("{SHOWN} === 'lab' && {AT} === 'lab,lab'"))?;
        has_focus(page, "find")
    });
}

/// Results somebody works through.
fn queue(request: &Request) -> Answer {
    let rows = ["one", "two", "three"].map(|name| {
        format!(r#"<li id="row-{name}"><a id="{name}" href="/{name}">{name}</a> <button>Sign</button></li>"#)
    });
    Answer::page(
        "Results",
        &format!(
            "<h1>{}</h1><ul data-arrows>{}</ul>",
            request.path(),
            rows.concat()
        ),
    )
}

#[test]
fn arrow_keys_move_the_focus_through_a_list_of_rows() {
    on(queue, |page, _| {
        page.focus(&link("one"))?;
        for (key, id) in [
            ("ArrowDown", "two"),
            ("ArrowDown", "three"),
            ("ArrowDown", "one"),
            ("ArrowUp", "three"),
            ("Home", "one"),
            ("End", "three"),
        ] {
            page.press_key(key)?;
            has_focus(page, id)?;
        }
        page.press_key("Enter")?;
        page.sees(&heading("/three"))
    });
}

/// Three tabs, of which one cannot be used.
fn tabs(request: &Request) -> Answer {
    let tab = |name: &str| {
        let is_selected = request.address.ends_with(name);
        format!(
            r#"<a id="{name}" role="tab" href="/?tab={name}" aria-selected="{is_selected}">{name}</a>"#
        )
    };
    Answer::page(
        "Chart",
        &format!(
            r#"<h1>{}</h1><div role="tablist" aria-label="Chart">{}
               <a role="tab" aria-disabled="true" id="orders">orders</a>{}</div>"#,
            request.address,
            tab("notes"),
            tab("results")
        ),
    )
}

#[test]
fn a_strip_of_tabs_is_one_stop_and_its_arrow_keys_go_round() {
    on(tabs, |page, _| {
        page.open("/?tab=notes")?;
        crate::support::starts(page)?;
        holds(page, "document.getElementById('notes').tabIndex === 0")?;
        holds(page, "document.getElementById('results').tabIndex === -1")?;
        page.focus(&selector("#notes"))?;
        for (key, id) in [
            ("ArrowRight", "results"),
            ("ArrowRight", "notes"),
            ("ArrowLeft", "results"),
            ("Home", "notes"),
            ("End", "results"),
        ] {
            page.press_key(key)?;
            page.sees(&heading(format!("/?tab={id}").as_str()))?;
            has_focus(page, id)?;
        }
        holds(page, "document.getElementById('results').tabIndex === 0")?;
        holds(page, "document.getElementById('notes').tabIndex === -1")?;
        // Looking at another tab is no page more to go back through.
        holds(page, "history.length === 3")
    });
}

#[test]
fn a_key_that_belongs_to_the_browser_is_left_to_it() {
    on(tabs, |page, server| {
        page.focus(&selector("#notes"))?;
        page.press_key("Alt+ArrowRight")?;
        page.press_key("Control+End")?;
        has_focus(page, "notes")?;
        assert_eq!(server.asked("/").len(), 1);
        Ok(())
    });
}

/// A note with commands that are written with a slash.
const NOTE: &str = r##"
    <form id="form" method="post" action="/note"><label for="note">Note</label>
    <textarea id="note" name="note" data-slash="#commands"></textarea>
    <button type="button" id="open" data-slash-open="#note" hidden>Commands</button>
    <div id="commands" role="listbox" aria-label="Commands" hidden>
        <div id="vitals" role="option" data-insert="BP 120/80, pulse 64" data-label="vitals">Vitals</div>
        <div id="well" role="option" data-insert="Appears well." data-label="well">Appears well</div>
        <div id="sign" role="option" data-insert="" data-label="sign">Sign
            <button name="step" value="sign" tabindex="-1">Sign the note</button></div>
        <p data-none hidden>No command <b data-typed></b></p>
    </div>
    <output id="says" data-found="#commands" data-one="1 command" data-other="{count} commands"></output></form>"##;

const NOTE_IS: &str = "document.getElementById('note').value";

#[test]
fn a_slash_opens_the_commands_and_choosing_one_writes_it() {
    on(
        |_| Answer::page("Note", NOTE),
        |page, _| {
            page.press(&selector("#note"))?;
            page.type_text("Seen today. ")?;
            page.does_not_see(&selector("#commands"))?;
            page.type_text("/")?;
            page.sees(&selector("#commands"))?;
            holds(
                page,
                "document.getElementById('says').textContent === '3 commands'",
            )?;
            // Enter would choose the first, so it is marked at once.
            holds(
                page,
                "document.getElementById('vitals').getAttribute('aria-selected') === 'true'",
            )?;
            page.type_text("vi")?;
            holds(
                page,
                "document.getElementById('says').textContent === '1 command'",
            )?;
            holds(
                page,
                "document.getElementById('note').getAttribute('aria-activedescendant') === 'vitals'",
            )?;
            page.press_key("Enter")?;
            page.does_not_see(&selector("#commands"))?;
            holds(
                page,
                &format!("{NOTE_IS} === 'Seen today. BP 120/80, pulse 64'"),
            )?;
            has_focus(page, "note")?;
            // The next letter is written behind what was put in.
            page.type_text("!")?;
            holds(page, &format!("{NOTE_IS}.endsWith('!')"))
        },
    );
}

#[test]
fn arrow_keys_go_through_the_commands_and_the_caret_stays_in_the_text() {
    on(
        |_| Answer::page("Note", NOTE),
        |page, _| {
            let at = "document.getElementById('note').getAttribute('aria-activedescendant')";
            page.press(&selector("#note"))?;
            // As long as there is no list these keys belong to the text.
            page.type_text("one")?;
            page.press_key("Enter")?;
            page.type_text("two ")?;
            page.press_key("ArrowUp")?;
            page.type_text("!")?;
            holds(page, &format!("{NOTE_IS} === 'one!\\ntwo '"))?;
            page.press_key("ArrowDown")?;
            page.press_key("End")?;
            page.type_text("/")?;
            for (key, id) in [
                ("ArrowUp", "sign"),
                ("ArrowDown", "vitals"),
                ("ArrowDown", "well"),
            ] {
                page.press_key(key)?;
                holds(page, &format!("{at} === '{id}'"))?;
            }
            has_focus(page, "note")?;
            page.press_key("Enter")?;
            holds(page, &format!("{NOTE_IS} === 'one!\\ntwo Appears well.'"))?;
            page.type_text(" /")?;
            page.sees(&selector("#commands"))?;
            page.press_key("Backspace")?;
            page.does_not_see(&selector("#commands"))
        },
    );
}

#[test]
fn escape_closes_the_commands_and_leaves_what_was_typed() {
    on(
        |_| Answer::page("Note", NOTE),
        |page, _| {
            page.press(&selector("#note"))?;
            page.type_text("/zebra")?;
            page.sees(&text("No command zebra"))?;
            page.press_key("ArrowDown")?;
            page.press_key("Escape")?;
            page.does_not_see(&selector("#commands"))?;
            holds(page, &format!("{NOTE_IS} === '/zebra'"))
        },
    );
}

#[test]
fn a_command_that_does_something_presses_its_button() {
    let answer = |request: &Request| match request.path() {
        "/note" => Answer::page("Signed", "<h1>Signed</h1>"),
        _ => Answer::page("Note", NOTE),
    };
    on(answer, |page, server| {
        page.press(&selector("#note"))?;
        page.type_text("/sign")?;
        page.press_key("Enter")?;
        page.sees(&heading("Signed"))?;
        assert_eq!(server.asked("/note")[0].body, "note=&step=sign");
        Ok(())
    });
}

#[test]
fn the_button_beside_a_note_opens_the_commands_as_well() {
    on(
        |_| Answer::page("Note", NOTE),
        |page, _| {
            page.press(&selector("#note"))?;
            page.type_text("Seen")?;
            page.press(&button("Commands"))?;
            page.sees(&selector("#commands"))?;
            has_focus(page, "note")?;
            page.press(&selector("#well"))?;
            holds(
                page,
                &format!("{NOTE_IS}.trimEnd() === 'Seen Appears well.'"),
            )?;
            has_focus(page, "note")
        },
    );
}

#[test]
fn how_many_there_are_is_never_said_twice() {
    on(
        |_| Answer::page("Note", NOTE),
        |page, _| {
            page.press(&selector("#note"))?;
            page.type_text("/")?;
            holds(
                page,
                "document.getElementById('says').textContent === '3 commands'",
            )?;
            is_said(page, "")
        },
    );
}

#[test]
fn a_list_that_can_be_picked_from_without_the_program_is_one_stop_with_it() {
    let list = r#"<label for="q">Order</label>
        <input id="q" role="combobox" aria-controls="orders" aria-expanded="true" aria-autocomplete="list" data-filter>
        <form method="post" action="/add"><div id="orders" role="listbox" aria-label="What was found">
          <button id="first" role="option" name="add" value="1">Lipids</button>
          <button id="second" role="option" name="add" value="2">Ferritin</button></div>
          <p id="none" data-none hidden>Nothing matches <q data-typed></q>.</p></form>
        <a id="after" href="/">After</a>"#;
    let answer = move |request: &Request| match request.path() {
        "/add" => Answer::page("Added", &format!("<h1>Added {}</h1>", request.value("add"))),
        _ => Answer::page("Orders", list),
    };
    on(answer, |page, _| {
        page.press(&field("Order"))?;
        page.press_key("Tab")?;
        has_focus(page, "after")?;
        page.press(&field("Order"))?;
        page.type_text("ferz")?;
        page.sees(&selector("#none"))?;
        page.press_key("Backspace")?;
        page.does_not_see(&selector("#none"))?;
        page.type_text("r")?;
        page.press_key("Enter")?;
        page.sees(&heading("Added 2"))
    });
}
