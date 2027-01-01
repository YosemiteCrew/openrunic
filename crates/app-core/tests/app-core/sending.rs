//! What a form sends when somebody presses something, where a simple reading is wrong.

use maud::html;
use openrunic_app_core::testing::{Role, Visitor};

use crate::support::{complaint, complaint_of, shown, shown_and_received};

#[tokio::test]
async fn a_form_sends_what_a_browser_sends() {
    let (mut visitor, received) = shown_and_received(html! {
        input aria-label="Field 1" name="before" value="outside, and belongs to it" form="form";
        form id="form" method="post" action="/form" {
            input aria-label="Field 2" name="text" value="a b&c=d+é";
            input aria-label="Field 3" value="no name";
            input aria-label="Field 4" name="disabled" value="1" disabled;
            input type="hidden" name="hidden" value="2";
            input aria-label="Field 5" type="password" name="password" value="3";
            input aria-label="Field 6" type="number" name="number" value="1.5";
            input aria-label="Field 7" type="number" name="no-number" value="+1.5";
            input aria-label="Field 8" type="date" name="no-date" value="2026-02-30";
            input aria-label="Field 9" type="time" name="time" value="09:30";
            input aria-label="Field 10" type="email" name="email" value=" a@example.org ";
            input aria-label="Field 11" type="checkbox" name="unticked";
            input aria-label="Field 12" type="checkbox" name="ticked" checked;
            input aria-label="Field 13" type="checkbox" name="several" value="x" checked;
            input aria-label="Field 14" type="checkbox" name="several" value="y" checked;
            input aria-label="Field 15" type="radio" name="radio" value="1";
            input aria-label="Field 16" type="radio" name="radio" value="2" checked;
            input aria-label="Field 17" name="elsewhere" form="other";
            input type="button" name="button" value="b";
            button name="step" value="first" { "First" }
            button name="step" value="second" { "Second" }
        }
        form id="other" {}
    })
    .await;
    visitor.press("Second").await;
    assert_eq!(
        received.last(),
        "POST /form before=outside%2C+and+belongs+to+it&text=a+b%26c%3Dd%2B%C3%A9&hidden=2&password=3\
         &number=1.5&no-number=&no-date=&time=09%3A30&email=a%40example.org&ticked=on&several=x&several=y\
         &radio=2&step=second"
    );
}

#[tokio::test]
async fn a_list_sends_what_is_shown_in_it() {
    let (mut visitor, received) = shown_and_received(html! {
        form method="post" action="/form" {
            // The first that can be chosen, when none is.
            select aria-label="Field 18" name="first" { option value="" disabled { "Choose" } option value="1" { "One" } }
            // The last, when somebody has marked two.
            select aria-label="Field 19" name="last" { option selected { "1" } option selected { "2" } option { "3" } }
            // An option without a value is its text.
            select aria-label="Field 20" name="text" { option { "  a   b " } }
            select aria-label="Field 21" name="disabled" { option value="x" selected disabled { "X" } }
            select aria-label="Field 22" name="group" { optgroup label="Old" disabled { option { "1" } } option { "2" } }
            select aria-label="Field 23" name="several" multiple { option selected { "1" } option { "2" } option selected { "3" } }
            select aria-label="Field 24" name="none" {}
            button { "Send" }
        }
    })
    .await;
    visitor.press("Send").await;
    assert_eq!(
        received.last(),
        "POST /form first=1&last=2&text=a+b&group=2&several=1&several=3"
    );
}

#[tokio::test]
async fn what_is_disabled_stays_out_and_the_legend_of_a_group_does_not_count_as_disabled() {
    let (mut visitor, received) = shown_and_received(html! {
        form method="post" action="/form" {
            fieldset disabled {
                legend { label { input type="checkbox" name="legend" checked; "On" } }
                legend { input name="second-legend" aria-label="A"; }
                label { "Inside" input name="inside" value="x"; }
                fieldset { input name="deeper" aria-label="B"; }
            }
            button { "Send" }
            button disabled { "Not now" }
        }
        a role="link" aria-disabled="true" { "Not either" }
    })
    .await;
    assert!(visitor.find("Inside").is_disabled());
    assert!(!visitor.find("On").is_disabled());
    let said = complaint(|| visitor.fill("Inside", "y"));
    assert!(said.contains("in a group that is disabled"), "{said}");
    visitor.press("Send").await;
    assert_eq!(received.last(), "POST /form legend=on");
    let said = complaint_of(async move { visitor.press("Not now").await }).await;
    assert!(said.contains("“Not now” is disabled"), "{said}");
}

#[tokio::test]
async fn a_text_area_sends_every_line_as_a_browser_ends_it() {
    let (mut visitor, received) = shown_and_received(html! {
        form method="post" action="/form" {
            // A browser drops the first line break, because it only stands there for whoever reads the HTML.
            textarea name="note" aria-label="Note" { "\nfirst\nsecond" }
            button { "Send" }
        }
    })
    .await;
    assert_eq!(visitor.find("Note").value(), "first\nsecond");
    visitor.press("Send").await;
    assert_eq!(received.last(), "POST /form note=first%0D%0Asecond");
    visitor.fill("Note", "one\ntwo\n");
    visitor.press("Send").await;
    assert_eq!(received.last(), "POST /form note=one%0D%0Atwo%0D%0A");
}

#[tokio::test]
async fn somebody_fills_in_a_form() {
    let (mut visitor, received) = shown_and_received(html! {
        form method="post" action="/form" {
            input name="name" aria-label="Name" value="before";
            select name="language" aria-label="Language" {
                option value="en" { "English" } option value="es" selected { "Spanish" }
            }
            fieldset {
                legend { "Sex" }
                label { input type="radio" name="sex" value="f"; "Female" }
                label { input type="radio" name="sex" value="m" checked; "Male" }
            }
            label { input type="checkbox" name="portal" checked; "Portal" }
            label { input type="checkbox" role="switch" name="active"; "Active" }
            button { "Send" }
        }
    })
    .await;
    visitor.fill("Name", "Tess");
    visitor.choose("Language", "English");
    visitor.choose("Sex", "Female");
    visitor.untick("Portal");
    visitor.tick("Active");
    assert_eq!(visitor.find("Language").chosen(), "English");
    assert!(visitor.find("Female").is_on() && !visitor.find("Male").is_on());
    visitor.press("Send").await;
    assert_eq!(
        received.last(),
        "POST /form name=Tess&language=en&sex=f&active=on"
    );
    visitor.tick("Male");
    visitor.press("Send").await;
    assert_eq!(
        received.last(),
        "POST /form name=Tess&language=en&sex=m&active=on"
    );
}

#[tokio::test]
async fn nobody_can_do_what_a_browser_does_not_let_them_do() {
    let mut visitor = shown(html! {
        input aria-label="Read only" readonly;
        input aria-label="Short" maxlength="3";
        input type="date" aria-label="Date";
        input type="number" aria-label="Number";
        select aria-label="Sex" { option { "Female" } option disabled { "Male" } }
        label { input type="checkbox" checked; "On" }
        label { input type="checkbox"; "Off" }
    })
    .await;
    type Step = Box<dyn FnOnce(&mut Visitor)>;
    let steps: [(&str, Step); 9] = [
        (
            "can only be read",
            Box::new(|visitor| visitor.fill("Read only", "x")),
        ),
        (
            "takes fewer letters",
            Box::new(|visitor| visitor.fill("Short", "four")),
        ),
        (
            "does not take “12.8.2026”",
            Box::new(|visitor| visitor.fill("Date", "12.8.2026")),
        ),
        (
            "does not take “1,5”",
            Box::new(|visitor| visitor.fill("Number", "1,5")),
        ),
        (
            "“Male” is disabled",
            Box::new(|visitor| visitor.choose("Sex", "Male")),
        ),
        (
            "has 0 times “Other”",
            Box::new(|visitor| visitor.choose("Sex", "Other")),
        ),
        ("is ticked already", Box::new(|visitor| visitor.tick("On"))),
        ("is not ticked", Box::new(|visitor| visitor.untick("Off"))),
        (
            "there is no control “Nothing”",
            Box::new(|visitor| visitor.fill("Nothing", "x")),
        ),
    ];
    for (why, step) in steps {
        let said = complaint(|| step(&mut visitor));
        assert!(said.contains(why), "{why}: {said}");
        assert!(said.contains("sending.rs:"), "it should say where: {said}");
    }
}

#[tokio::test]
async fn the_button_decides_where_a_form_goes_and_how() {
    let (mut visitor, received) = shown_and_received(html! {
        form action="/find?kept=no#there" {
            input name="q" aria-label="Search" value="Tess" required;
            button { "Find" }
            button formmethod="post" formaction="/save" { "Save" }
            button type="button" data-part="x" { "Dictate" }
            button type="submit" name="all" value="1" formnovalidate { "All" }
        }
    })
    .await;
    // What was in the address is replaced by what is in the form.
    visitor.press("Find").await;
    assert_eq!(received.last(), "GET /find?q=Tess");
    visitor.press("Save").await;
    assert_eq!(received.last(), "POST /save q=Tess");
    visitor.fill("Search", "");
    visitor.press("All").await;
    assert_eq!(received.last(), "GET /find?q=&all=1");
    let count = received.count();
    let said = complaint_of(async move { visitor.press("Find").await }).await;
    assert!(
        said.contains("the browser does not send the form, because of “Search”: it is empty"),
        "{said}"
    );
    assert_eq!(received.count(), count);
}

#[tokio::test]
async fn whoever_presses_twice_sends_the_same_form_twice() {
    let (mut visitor, received) = shown_and_received(html! {
        form method="post" action="/pay" {
            input name="amount" aria-label="Amount" value="1";
            button name="take" value="7" { "Take" }
        }
    })
    .await;
    visitor.fill("Amount", "50");
    let before = received.count();
    visitor.press_twice("Take").await;
    assert_eq!(received.count(), before + 2);
    assert_eq!(received.last(), "POST /pay amount=50&take=7");
}

#[tokio::test]
async fn nothing_happens_at_a_button_that_needs_the_program() {
    let mut visitor = shown(html! {
        form { button type="button" data-part="start" { "Dictate" } }
        button { "In no form" }
    })
    .await;
    let said = complaint_of(async move {
        visitor.press("Dictate").await;
    })
    .await;
    assert!(
        said.contains("without the program in the browser"),
        "{said}"
    );
}

#[tokio::test]
async fn enter_presses_the_first_button_of_the_form() {
    let (mut visitor, received) = shown_and_received(html! {
        form action="/a" {
            input name="a" aria-label="A";
            button type="button" data-part="x" { "Not this one" }
            button name="b" value="1" { "This one" }
            button name="b" value="2" { "Nor this one" }
        }
        form action="/c" { input name="c" aria-label="C"; }
        form action="/d" { input name="d" aria-label="D"; button disabled { "Off" } }
        form action="/e" { input name="e" aria-label="E"; input name="f" aria-label="F"; }
    })
    .await;
    visitor.press_enter("A").await;
    assert_eq!(received.last(), "GET /a?a=&b=1");
    // One field alone needs no button.
    visitor.press_enter("C").await;
    assert_eq!(received.last(), "GET /c?c=");
    for (field, why) in [
        ("D", "is disabled"),
        ("E", "has several fields and no button"),
    ] {
        let (mut visitor, _) = shown_and_received(html! {
            form action="/d" { input name="d" aria-label="D"; button disabled { "Off" } }
            form action="/e" { input name="e" aria-label="E"; input name="f" aria-label="F"; }
        })
        .await;
        let said = complaint_of(async move { visitor.press_enter(field).await }).await;
        assert!(said.contains(why), "{field}: {said}");
    }
}

#[tokio::test]
async fn a_link_leads_where_a_browser_goes() {
    let (mut visitor, received) = shown_and_received(html! {
        a href="other?x=1&y=2#z" { "Relative" }
        a href="#main" { "On this page" }
        a href="https://example.org/patients" { "Another server" }
        a href="//example.org/patients" { "Another server without saying how" }
        a href="/\\example.org/patients" { "Another server in disguise" }
        a href="https://openrunic.example.org/here" { "This server in full" }
    })
    .await;
    visitor.press("Relative").await;
    assert_eq!(received.last(), "GET /other?x=1&y=2");
    let count = received.count();
    visitor.press("On this page").await;
    assert_eq!((visitor.address(), received.count()), ("/#main", count));
    for name in [
        "Another server",
        "Another server without saying how",
        "Another server in disguise",
    ] {
        visitor.press(name).await;
        assert_eq!(
            visitor.elsewhere(),
            Some("https://example.org/patients"),
            "{name}"
        );
        assert_eq!(received.count(), count, "{name}");
    }
    visitor.press("This server in full").await;
    assert_eq!(
        (received.last().as_str(), visitor.elsewhere()),
        ("GET /here", None)
    );
    assert_eq!(
        visitor.all(Role::Link).len(),
        7,
        "with the one that skips the navigation"
    );
}
