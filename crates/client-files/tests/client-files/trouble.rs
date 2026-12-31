use openrunic_browser_tests::{button, heading, link, selector};

use crate::support::{Answer, Gate, Request, holds, is_loaded_anew, on, wait};

fn app(request: &Request) -> Answer {
    Answer::page(
        "Home",
        &format!(
            r##"<main id="main" tabindex="-1"><h1>{}</h1><a id="next" href="/next">Next</a>
               <form method="post" action="/save"><label for="note">Note</label><input id="note" name="note">
               <button>Save</button></form><p id="old">Old</p>
               <form action="/find"><button data-alone>Find</button></form></main>
               <p id="counter" data-counter="#note">0</p>"##,
            request.path()
        ),
    )
}

#[test]
fn when_the_program_breaks_the_browser_takes_over() {
    on(app, |page, server| {
        page.tolerates("broken")?;
        // Something the program relies on and does not expect to fail.
        page.evaluate("document.getElementById = () => { throw new Error('broken') }")?;
        page.press(&selector("#note"))?;
        page.type_text("a")?;
        page.press(&link("Next"))?;
        is_loaded_anew(page)?;
        page.sees(&heading("/next"))?;
        assert_eq!(
            server.asked("/next")[0].header("Sec-Fetch-Dest"),
            Some("document")
        );
        Ok(())
    });
}

#[test]
fn a_form_still_goes_out_when_the_program_breaks() {
    on(app, |page, server| {
        page.tolerates("broken")?;
        page.evaluate("document.getElementById = () => { throw new Error('broken') }")?;
        page.press(&selector("#note"))?;
        page.type_text("a")?;
        page.press(&button("Save"))?;
        is_loaded_anew(page)?;
        page.sees(&heading("/save"))?;
        assert_eq!(server.asked("/save").len(), 1);
        assert_eq!(server.asked("/save")[0].body, "note=a");
        Ok(())
    });
}

#[test]
fn a_page_that_breaks_half_way_is_loaded_again_and_not_left_as_half_of_two_records() {
    let answer = |request: &Request| match request.path() {
        "/next" => Answer::page("Next", "<main id=\"main\"><h1>The next record</h1></main>"),
        _ => app(request),
    };
    on(answer, |page, _| {
        page.tolerates("broken")?;
        page.evaluate("Node.prototype.removeChild = () => { throw new Error('broken') }")?;
        page.press(&link("Next"))?;
        is_loaded_anew(page)?;
        page.arrives_at("/next")?;
        page.sees(&heading("The next record"))?;
        page.does_not_see(&selector("#old"))
    });
}

#[test]
fn a_part_that_breaks_half_way_is_loaded_again_as_well() {
    let answer = |request: &Request| {
        let rows = match request.address.contains("more") {
            true => "<li id=\"three\">Three</li>",
            false => "<li id=\"one\">One</li><li id=\"two\">Two</li>",
        };
        Answer::page(
            "Results",
            &format!(
                r##"<a href="/?more=1" data-into="#results">More</a><ul id="results">{rows}</ul>"##
            ),
        )
    };
    on(answer, |page, _| {
        page.tolerates("broken")?;
        page.evaluate("Node.prototype.insertBefore = () => { throw new Error('broken') }")?;
        page.press(&link("More"))?;
        is_loaded_anew(page)?;
        page.sees(&selector("#one"))?;
        page.sees(&selector("#two"))
    });
}

#[test]
fn nothing_the_program_marked_stays_marked_when_it_breaks() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/save" => app(request).held_back(&gate),
            _ => app(request),
        }
    };
    on(answer, |page, _| {
        page.tolerates("broken")?;
        page.press(&button("Save"))?;
        holds(page, "!!document.querySelector('[aria-busy]')")?;
        page.evaluate("setTimeout(() => { throw new Error('broken') })")?;
        holds(
            page,
            "!document.querySelector('[aria-busy], [aria-disabled], [data-loading]')",
        )?;
        gate.open();
        wait(300);
        Ok(())
    });
}

#[test]
fn a_button_that_is_only_needed_without_the_program_is_there_again_when_it_breaks() {
    on(app, |page, _| {
        page.tolerates("broken")?;
        page.does_not_see(&button("Find"))?;
        page.evaluate("setTimeout(() => { throw new Error('broken') })")?;
        page.sees(&button("Find"))
    });
}
