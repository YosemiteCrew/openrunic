use std::sync::atomic::{AtomicUsize, Ordering};

use openrunic_browser_tests::{exactly, heading, link, selector, text};

use crate::support::{
    Answer, Gate, Request, has_focus, holds, is_loaded_anew, is_said, on, starts, wait,
};

const NAVIGATION: &str = r#"<nav id="navigation"><a id="patients" href="/">Patients</a>
    <a id="reports" href="/reports">Reports</a></nav>"#;

fn page(title: &str, rest: &str) -> Answer {
    let main = format!(r#"<main id="main" tabindex="-1"><h1>{title}</h1>{rest}</main>"#);
    Answer::page(title, &format!("{NAVIGATION}{main}"))
}

/// Two pages with the same navigation around them, and what they lead to.
fn app(request: &Request) -> Answer {
    match request.path() {
        "/" => page(
            "Patients",
            r#"<a href="/old">Old</a> <a href="/missing">Missing</a> <a href="/letter">Letter</a>
               <a href="/reports#august">August</a> <a href="/slow">Slow</a> <a href="/new">New</a>
               <p class="tall"></p><a href="/reports?from=below">All reports</a>"#,
        ),
        "/reports" => page(
            "Reports",
            r#"<p class="tall"></p><h2 id="august">August</h2><p class="tall"></p>"#,
        ),
        "/old" => Answer::leads_to("/reports?old=1"),
        "/letter" => Answer::text("Dear Testina"),
        "/new" => Answer::page_of_version(2, "New", "<h1>New</h1>"),
        _ => page("Not found", "").with_status(404),
    }
}

#[test]
fn a_link_changes_the_page_without_loading_it_again() {
    on(app, |page, server| {
        page.evaluate("void (window.before = document.getElementById('navigation'))")?;
        page.press(&link(exactly("Reports")))?;
        page.sees(&heading("Reports"))?;
        page.arrives_at("/reports")?;
        holds(page, "document.title === 'Reports' && isTheSame")?;
        holds(page, "before === document.getElementById('navigation')")?;
        has_focus(page, "reports")?;
        is_said(page, "Reports")?;
        let asked = server.asked("/reports");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].header("X-Openrunic-Unasked"), None);
        Ok(())
    });
}

#[test]
fn another_page_starts_at_its_top_and_going_back_asks_again_and_leads_to_the_same_place() {
    on(app, |page, server| {
        page.press(&link("All reports"))?;
        page.sees(&heading("Reports"))?;
        holds(page, "scrollY === 0")?;
        // The link has gone with its page, so the page itself is where a keyboard goes on.
        has_focus(page, "main")?;
        page.evaluate("history.back()")?;
        page.sees(&heading("Patients"))?;
        holds(page, "scrollY > 1000")?;
        assert_eq!(server.asked("/").len(), 2, "no copy of a page is kept");
        page.evaluate("history.forward()")?;
        page.sees(&heading("Reports"))?;
        page.arrives_at("/reports?from=below")?;
        holds(page, "scrollY === 0 && isTheSame")
    });
}

#[test]
fn a_page_that_is_loaded_again_stays_where_it_was() {
    on(app, |page, _| {
        page.evaluate("scrollTo(0, 1500)")?;
        page.command("Page.reload", serde_json::json!({}))?;
        is_loaded_anew(page)?;
        starts(page)?;
        holds(page, "Math.abs(scrollY - 1500) < 10")
    });
}

#[test]
fn a_place_on_another_page_is_shown_and_takes_the_focus() {
    on(app, |page, _| {
        page.press(&link(exactly("August")))?;
        page.sees(&heading("Reports"))?;
        page.arrives_at("/reports#august")?;
        has_focus(page, "august")?;
        holds(page, "scrollY > 1000")
    });
}

#[test]
fn a_place_on_the_same_page_is_for_the_browser_and_going_back_leads_back() {
    let body = r##"<a id="link" href="#end">End</a><p class="tall"></p><h2 id="end">The end</h2>
                   <p class="tall"></p>"##;
    on(
        move |_| Answer::page("Long", body),
        |page, server| {
            page.press(&link("End"))?;
            page.arrives_at("/#end")?;
            holds(page, "scrollY > 1000")?;
            page.evaluate("history.back()")?;
            holds(page, "scrollY === 0 && location.hash === ''")?;
            assert_eq!(server.asked("/").len(), 1);
            Ok(())
        },
    );
}

#[test]
fn an_address_that_leads_elsewhere_shows_where_it_led() {
    on(app, |page, _| {
        page.press(&link("Old"))?;
        page.sees(&heading("Reports"))?;
        page.arrives_at("/reports?old=1")
    });
}

#[test]
fn a_page_that_says_what_went_wrong_is_shown_like_any_other() {
    on(app, |page, _| {
        page.tolerates("404")?;
        page.press(&link("Missing"))?;
        page.sees(&heading("Not found"))?;
        page.arrives_at("/missing")?;
        holds(page, "isTheSame")
    });
}

#[test]
fn an_answer_that_is_no_page_is_shown_by_the_browser() {
    on(app, |page, _| {
        page.press(&link("Letter"))?;
        page.sees(&text("Dear Testina"))?;
        holds(page, "document.contentType === 'text/plain'")
    });
}

#[test]
fn what_is_not_for_the_program_is_left_to_the_browser() {
    let links = r#"<a id="file" href="/letter" download>File</a>
        <a id="window" href="/letter" target="_blank">Window</a>
        <a id="elsewhere" href="https://example.org/">Elsewhere</a>
        <a id="plain" href="/letter" data-plain>Plain</a>
        <p data-plain><a id="inside" href="/letter">Inside</a></p>
        <a id="mail" href="mailto:desk@example.org">Mail</a>
        <svg height="20"><a href="/letter"><text id="drawn" y="15">Drawn</text></a></svg>
        <a id="ours" href="/letter">Ours</a>"#;
    on(
        move |_| Answer::page("Links", links),
        |page, server| {
            // What the program leaves alone gets here, and no further.
            page.evaluate(
                "void (window.left = [], addEventListener('click', event => {
                    if (!event.defaultPrevented) { left.push(event.target.id); event.preventDefault() }
                }))",
            )?;
            for name in [
                "File",
                "Window",
                "Elsewhere",
                "Plain",
                "Inside",
                "Mail",
                "Drawn",
            ] {
                page.press(&link(exactly(name)))?;
            }
            for held in ["ctrlKey", "metaKey", "shiftKey", "altKey"] {
                page.evaluate(&format!(
                    "document.getElementById('ours').dispatchEvent(new MouseEvent('click',
                        {{ bubbles: true, cancelable: true, {held}: true }}))"
                ))?;
            }
            let left = page.evaluate("left.join(' ')")?;
            assert_eq!(
                left,
                "file window elsewhere plain inside mail drawn ours ours ours ours"
            );
            assert_eq!(server.asked("/letter").len(), 0);
            Ok(())
        },
    );
}

#[test]
fn only_the_last_link_that_was_pressed_counts() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/slow" => page("Slow", "").held_back(&gate),
            _ => app(request),
        }
    };
    on(answer, |page, server| {
        page.press(&link(exactly("Slow")))?;
        page.wait_until("it is asked", |_| Ok(!server.asked("/slow").is_empty()))?;
        page.press(&link(exactly("Reports")))?;
        page.sees(&heading("Reports"))?;
        gate.open();
        wait(300);
        page.sees(&heading("Reports"))?;
        page.arrives_at("/reports")
    });
}

#[test]
fn a_page_that_takes_long_is_said_to_be_on_its_way() {
    let gate = Gate::default();
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/slow" => page("Slow", "").held_back(&gate),
            _ => app(request),
        }
    };
    on(answer, |page, _| {
        page.press(&link(exactly("Slow")))?;
        holds(
            page,
            "document.documentElement.hasAttribute('data-loading')",
        )?;
        is_said(page, "Loading.")?;
        gate.open();
        page.sees(&heading("Slow"))?;
        holds(
            page,
            "!document.documentElement.hasAttribute('data-loading')",
        )?;
        is_said(page, "Slow")
    });
}

#[test]
fn a_new_version_of_the_server_is_loaded_by_the_browser() {
    on(app, |page, _| {
        page.press(&link(exactly("New")))?;
        is_loaded_anew(page)?;
        page.sees(&heading("New"))?;
        page.arrives_at("/new")
    });
}

/// The banner and a form somebody has written into.
const AT_WORK: &str = r#"
    <div id="connection" role="alert" data-connection="/health">
        <template data-state="offline"><p>Nothing answers.</p></template>
        <template data-state="degraded"><p>The server cannot work.</p></template></div>
    <a href="/gone">Gone</a>
    <form action="/note" method="post"><label for="note">Note</label>
        <textarea id="note" name="note"></textarea></form>"#;

#[test]
fn without_an_answer_the_page_stays_with_everything_on_it() {
    let answer = |request: &Request| match request.path() {
        "/" => Answer::page("Note", AT_WORK),
        _ => Answer::silence(),
    };
    on(answer, |page, _| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.evaluate("document.getElementById('note').value = 'Coughs at night'")?;
        page.press(&link("Gone"))?;
        page.sees(&text("Nothing answers."))?;
        holds(
            page,
            "document.getElementById('note').value === 'Coughs at night'",
        )?;
        holds(page, "isTheSame && location.pathname === '/'")
    });
}

#[test]
fn a_page_that_does_not_come_although_the_server_is_there_is_left_to_the_browser() {
    let answer = |request: &Request| match request.path() {
        "/" => Answer::page("Note", AT_WORK),
        "/health" => Answer::text("fine"),
        // The browser asks for a document, and the program for something that is none.
        _ if request.header("Sec-Fetch-Dest") == Some("document") => {
            Answer::page("Gone", "<h1>It was only once</h1>")
        }
        _ => Answer::silence(),
    };
    on(answer, |page, _| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.press(&link("Gone"))?;
        is_loaded_anew(page)?;
        page.sees(&heading("It was only once"))
    });
}

#[test]
fn a_page_from_somebody_else_is_never_mixed_with_ours() {
    let answer = |request: &Request| match request.path() {
        "/" => Answer::page("Note", r#"<a href="/portal">Portal</a><h1>Note</h1>"#),
        _ => Answer::foreign_page("<title>Hotel</title><h1>Pay for this network</h1>"),
    };
    on(answer, |page, _| {
        page.press(&link("Portal"))?;
        is_loaded_anew(page)?;
        page.sees(&heading("Pay for this network"))?;
        page.does_not_see(&heading("Note"))
    });
}

#[test]
fn one_part_of_the_page_can_be_brought_alone() {
    let answer = |request: &Request| {
        let more = request.address.contains("more");
        let results = if more { "Ten more" } else { "The first ten" };
        let title = if more { "Everything" } else { "Results" };
        Answer::page(
            title,
            &format!(
                r##"<h1>{title}</h1><a href="/?more=1" data-into="#results">More</a>
                    <ul id="results"><li>{results}</li></ul>"##
            ),
        )
    };
    on(answer, |page, _| {
        page.press(&link("More"))?;
        page.sees(&text("Ten more"))?;
        page.sees(&heading("Results"))?;
        holds(
            page,
            "document.title === 'Results' && location.search === ''",
        )
    });
}

/// A page about one of two patients, with forms about that one. The remark belongs to the first of them
/// and stands beside it.
fn chart(request: &Request) -> Answer {
    let number = if request.path() == "/2" { 2 } else { 1 };
    Answer::page(
        "Chart",
        &format!(
            r#"<h1>Patient {number}</h1> <a href="/?more=1">More</a> <a href="/2">The next one</a>
               <form id="note" method="post" action="/patients/{number}/note">
               <label for="text">Note</label><textarea id="text" name="text"></textarea></form>
               <label for="remark">Remark</label><input id="remark" name="remark" form="note">
               <form id="task" method="post" action="/tasks">
               <input type="hidden" name="patient" value="{number}">
               <label for="what">Task</label><input id="what" name="what"></form>
               <label for="seen">Seen</label><input type="checkbox" id="seen">"#
        ),
    )
}

const FIELDS: &str = "['text', 'what', 'remark'].map(id => document.getElementById(id))";

#[test]
fn what_somebody_has_typed_stays_while_the_page_changes_around_it() {
    on(chart, |page, server| {
        page.evaluate(&format!(
            "{FIELDS}.forEach(field => {{ field.value = 'My ' + field.id }})"
        ))?;
        page.evaluate("document.getElementById('seen').checked = true")?;
        page.press(&link("More"))?;
        page.arrives_at("more=1")?;
        assert_eq!(server.asked("/").len(), 2);
        holds(
            page,
            &format!("{FIELDS}.every(field => field.value === 'My ' + field.id)"),
        )?;
        holds(page, "document.getElementById('seen').checked")
    });
}

#[test]
fn a_section_stays_as_somebody_has_left_it_and_the_page_can_open_one_that_nobody_has_touched() {
    let answer = |request: &Request| {
        let is_open = if request.address.contains("more") {
            "open"
        } else {
            ""
        };
        Answer::page(
            "Chart",
            &format!(
                r#"<h1>Chart</h1><a href="/?more=1">More</a>
                   <details id="one"><summary>Allergies</summary>None.</details>
                   <details id="two" open><summary>Visits</summary>Two.</details>
                   <details id="three" {is_open}><summary>Letters</summary>Three.</details>"#
            ),
        )
    };
    on(answer, |page, _| {
        let are_open = "['one', 'two', 'three'].map(id => document.getElementById(id).open).join()";
        page.press(&text("Allergies"))?;
        page.press(&text("Visits"))?;
        holds(page, &format!("{are_open} === 'true,false,false'"))?;
        page.press(&link("More"))?;
        page.arrives_at("/?more=1")?;
        holds(page, &format!("{are_open} === 'true,false,true'"))
    });
}

#[test]
fn what_was_typed_about_one_patient_never_appears_under_another() {
    on(chart, |page, _| {
        page.evaluate(&format!(
            "{FIELDS}.forEach(field => {{ field.value = 'My ' + field.id }})"
        ))?;
        // This one stands in no form, so only the page says whom it is about.
        page.evaluate("document.getElementById('seen').checked = true")?;
        page.press(&link("The next one"))?;
        page.sees(&heading("Patient 2"))?;
        holds(
            page,
            &format!("{FIELDS}.every(field => field.value === '')"),
        )?;
        holds(page, "!document.getElementById('seen').checked")
    });
}

#[test]
fn a_page_that_did_not_come_takes_nobody_away_from_the_one_they_have_gone_to_since() {
    let gate = Gate::default();
    let asked = AtomicUsize::new(0);
    let answer = {
        let gate = gate.clone();
        move |request: &Request| match request.path() {
            "/" => Answer::page(
                "Note",
                &format!(r#"{AT_WORK}<a href="/reports">Reports</a>"#),
            ),
            "/health" => match asked.fetch_add(1, Ordering::Relaxed) {
                0 => Answer::text("fine"),
                _ => Answer::text("fine").held_back(&gate),
            },
            "/gone" => Answer::silence(),
            _ => app(request),
        }
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.wait_until("the first question", |_| {
            Ok(server.asked("/health").len() == 1)
        })?;
        page.press(&link("Gone"))?;
        page.wait_until("the second question", |_| {
            Ok(server.asked("/health").len() == 2)
        })?;
        page.press(&link("Reports"))?;
        page.sees(&heading("Reports"))?;
        gate.open();
        wait(500);
        page.sees(&heading("Reports"))?;
        holds(page, "isTheSame")
    });
}

#[test]
fn the_address_is_that_of_the_page_on_the_screen_when_another_one_did_not_come() {
    let asked = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/gone" | "/health" => Answer::silence(),
        "/middle" => page("Middle", AT_WORK),
        _ if asked.fetch_add(1, Ordering::Relaxed) == 0 => {
            page("Home", r#"<a id="middle" href="/middle">Middle</a>"#)
        }
        _ => page("Home", "").held_back(&Gate::default()),
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.press(&selector("#middle"))?;
        page.sees(&heading("Middle"))?;
        page.evaluate("history.back()")?;
        page.wait_until("the page before is asked for", |_| {
            Ok(server.asked("/").len() == 2)
        })?;
        page.press(&link("Gone"))?;
        page.wait_until("the other one is asked for", |_| {
            Ok(!server.asked("/gone").is_empty())
        })?;
        holds(page, "location.pathname === '/middle'")?;
        page.sees(&heading("Middle"))
    });
}

#[test]
fn whoever_goes_back_again_after_a_page_did_not_come_gets_to_the_page_before() {
    let asked = AtomicUsize::new(0);
    let answer = move |request: &Request| match request.path() {
        "/gone" | "/health" => Answer::silence(),
        "/middle" => page("Middle", AT_WORK),
        _ => {
            let home = page("Home", r#"<a id="middle" href="/middle">Middle</a>"#);
            if asked.fetch_add(1, Ordering::Relaxed) == 1 {
                home.held_back(&Gate::default())
            } else {
                home
            }
        }
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.press(&selector("#middle"))?;
        page.sees(&heading("Middle"))?;
        page.evaluate("history.back()")?;
        page.wait_until("the page before is asked for", |_| {
            Ok(server.asked("/").len() == 2)
        })?;
        page.press(&link("Gone"))?;
        page.wait_until("the other one is asked for", |_| {
            Ok(!server.asked("/gone").is_empty())
        })?;
        holds(page, "location.pathname === '/middle'")?;
        page.evaluate("history.back()")?;
        page.sees(&heading("Home"))?;
        page.arrives_at("/")?;
        page.evaluate("history.forward()")?;
        page.sees(&heading("Middle"))?;
        page.arrives_at("/middle")
    });
}

#[test]
fn whoever_came_back_from_a_place_on_the_page_stays_at_its_top_when_another_page_does_not_come() {
    let answer = |request: &Request| match request.path() {
        "/gone" | "/health" => Answer::silence(),
        _ => page(
            "Home",
            &format!(r##"{AT_WORK}<a href="#part">Part</a><p id="part">Here</p>"##),
        ),
    };
    on(answer, |page, server| {
        page.tolerates("ERR_EMPTY_RESPONSE")?;
        page.press(&link("Part"))?;
        holds(page, "location.hash === '#part'")?;
        page.evaluate("history.back()")?;
        holds(page, "location.hash === ''")?;
        page.press(&link("Gone"))?;
        page.wait_until("it is asked for", |_| Ok(!server.asked("/gone").is_empty()))?;
        wait(300);
        holds(page, "location.hash === '' && isTheSame")
    });
}

#[test]
fn going_back_twice_at_once_loses_no_place_on_the_page_between() {
    let answer = |request: &Request| {
        let next = match request.path() {
            "/" => "/middle",
            _ => "/last",
        };
        let answer = page(
            request.path(),
            &format!(r#"<a id="next" href="{next}">Next</a><p class="tall"></p>"#),
        );
        match request.path() {
            "/middle" => answer.after(300),
            _ => answer,
        }
    };
    let press = "document.getElementById('next').click()";
    on(answer, |page, _| {
        page.evaluate(press)?;
        page.sees(&heading("/middle"))?;
        page.evaluate("scrollTo(0, 1200)")?;
        page.evaluate(press)?;
        page.sees(&heading("/last"))?;
        page.evaluate("history.back()")?;
        page.arrives_at("/middle")?;
        page.evaluate("history.back()")?;
        page.sees(&heading(exactly("/")))?;
        page.evaluate("history.forward()")?;
        page.sees(&heading("/middle"))?;
        holds(page, "scrollY === 1200")
    });
}

/// Pages that say the same things in ever new places, always the same ones for the same number.
fn shuffled(number: u32) -> String {
    let mut state = number.wrapping_mul(2_654_435_761) | 1;
    let mut pick = |among: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % among
    };
    let mut html = format!(r#"<a id="next" href="/{}">Next</a>"#, number + 1);
    let mut open = Vec::new();
    let mut names: Vec<u32> = (0..30).collect();
    for _ in 0..40 {
        let id = match pick(3) {
            0 if !names.is_empty() => {
                let place = pick(names.len() as u32) as usize;
                format!(r#" id="n{}""#, names.swap_remove(place))
            }
            _ => String::new(),
        };
        let word = ["one", "two", "three", "four"][pick(4) as usize];
        match pick(7) {
            0 | 1 => {
                let kind = ["div", "section", "ul"][pick(3) as usize];
                html += &format!("<{kind}{id} class=\"{word}\">");
                open.push(kind);
            }
            2 => html += &format!("<p{id}>{word}</p>"),
            3 => html += &format!("<li{id} data-{word}=\"{}\">{word}</li>", pick(3)),
            4 => html += &format!("<input{id} name=\"{word}\" value=\"{}\">", pick(3)),
            5 => html += word,
            _ => {
                if let Some(kind) = open.pop() {
                    html += &format!("</{kind}>");
                }
            }
        }
    }
    for kind in open.into_iter().rev() {
        html += &format!("</{kind}>");
    }
    html
}

/// Says where the page on the screen is another one than the server has sent, and nothing if it is not.
const DIFFERENCE: &str = "(async () => {
    const sent = await (await fetch(location.href)).text();
    const there = new DOMParser().parseFromString(sent, 'text/html').body;
    const here = document.body.cloneNode(true);
    here.querySelectorAll('[data-client]').forEach(ours => ours.remove());
    here.querySelectorAll('[tabindex]').forEach(focused => focused.removeAttribute('tabindex'));
    const values = [...document.querySelectorAll('input')].every(field => field.value === field.defaultValue);
    return here.isEqualNode(there) && values ? '' : `${here.innerHTML}\n\n${there.innerHTML}`;
})()";

#[test]
fn whatever_page_comes_it_is_the_one_the_server_has_sent() {
    let answer = |request: &Request| {
        let number = request.path().trim_start_matches('/').parse();
        let number = number.unwrap_or_default();
        Answer::page(&format!("Page {number}"), &shuffled(number))
    };
    on(answer, |page, _| {
        for number in 1..=60 {
            page.evaluate("document.getElementById('next').click()")?;
            holds(page, &format!("document.title === 'Page {number}'"))?;
            assert_eq!(page.evaluate(DIFFERENCE)?, "", "page {number}");
        }
        holds(page, "isTheSame")
    });
}
