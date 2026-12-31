//! What a visitor reads on a page, where a simple reading is wrong.

use maud::html;
use openrunic_app_core::testing::{Element, Role};

use crate::support::{complaint, complaint_of, shown};

#[tokio::test]
async fn a_label_names_its_field_wherever_it_stands() {
    let visitor = shown(html! {
        label for="given" { "Given " span { "name" } }
        input id="given" value="Testina";
        label { "Family name" input value="Patientsson"; }
        input aria-label="Preferred name" value="Tess";
        span id="date" { "Date of" } span id="birth" { "birth" }
        input type="date" aria-labelledby="date birth" value="1980-02-29";
        input title="Pronouns" value="she/her";
        input placeholder="City" value="Lund";
    })
    .await;
    for (label, value) in [
        ("Given name", "Testina"),
        ("Family name", "Patientsson"),
        ("Preferred name", "Tess"),
        ("Date of birth", "1980-02-29"),
        ("Pronouns", "she/her"),
        ("City", "Lund"),
    ] {
        assert_eq!(visitor.find(label).value(), value, "{label}");
    }
}

#[tokio::test]
async fn of_several_names_the_one_counts_that_a_screen_reader_says() {
    let visitor = shown(html! {
        span id="outside" { "By reference" }
        label for="a" { "By label" }
        input id="a" aria-labelledby="outside" aria-label="By attribute" title="By title";
        label for="b" { "By label" }
        input id="b" aria-label="By attribute" title="By title" placeholder="By placeholder";
        label for="c" { "By label" }
        input id="c" title="By title" placeholder="By placeholder";
        input id="d" title="By title" placeholder="By placeholder";
        // An empty label is none.
        input id="e" aria-label=" " placeholder="By placeholder";
        // A label can come from two places at once.
        label for="f" { "Systolic" } label for="f" { "in mmHg" }
        input id="f";
    })
    .await;
    let names: Vec<_> = visitor
        .all(Role::TextBox)
        .iter()
        .map(Element::name)
        .collect();
    assert_eq!(
        names,
        [
            "By reference",
            "By attribute",
            "By label",
            "By title",
            "By placeholder",
            "Systolic in mmHg"
        ]
    );
}

#[tokio::test]
async fn what_is_hidden_in_a_label_is_not_said_and_a_hidden_label_is() {
    let visitor = shown(html! {
        label for="a" { "MRN" span aria-hidden="true" { "*" } }
        input id="a";
        label for="b" { "Search" span hidden { "not this" } span class="or-visually-hidden" { " patients" } }
        input id="b";
        span id="c-label" hidden { "Weight " b { "in kilograms" } }
        input id="c" aria-labelledby="c-label";
    })
    .await;
    let names: Vec<_> = visitor
        .all(Role::TextBox)
        .iter()
        .map(Element::name)
        .collect();
    assert_eq!(names, ["MRN", "Search patients", "Weight in kilograms"]);
}

#[tokio::test]
async fn a_name_has_a_gap_between_blocks_and_none_between_words_that_touch() {
    let visitor = shown(html! {
        button { span { "Inbox" } span { "3" } }
        button { div { "Inbox" } div { "4" } }
        button { "Inbox" br; "5" }
        button { "  Inbox \n   6 " }
    })
    .await;
    let names: Vec<_> = visitor
        .all(Role::Button)
        .iter()
        .map(Element::name)
        .collect();
    assert_eq!(names, ["Inbox3", "Inbox 4", "Inbox 5", "Inbox 6"]);
}

#[tokio::test]
async fn a_field_in_the_label_of_another_one_is_read_as_what_is_in_it() {
    let visitor = shown(html! {
        input id="flash" type="checkbox";
        label for="flash" {
            "Flash the screen "
            input aria-label="How often" value="3";
            " times "
            select aria-label="When" { option { "now" } option selected { "later" } }
        }
        // The one it belongs to is not a part of its own name.
        label { input type="checkbox"; " Remind me" }
    })
    .await;
    let names: Vec<_> = visitor
        .all(Role::Checkbox)
        .iter()
        .map(Element::name)
        .collect();
    assert_eq!(names, ["Flash the screen 3 times later", "Remind me"]);
}

#[tokio::test]
async fn html_has_a_place_of_its_own_for_some_names() {
    let visitor = shown(html! {
        fieldset { legend { "Saved views" } button { "All" } }
        table { caption { "Active patients" } tbody { tr { td { "Tess" } } } }
        a href="/" { img src="/logo.svg" alt="openrunic"; }
        a href="/find" { svg { title { "Find" } path d="M0 0" {} } }
        img src="/x.svg" alt="";
        form aria-label="Filter" { input type="submit"; input type="submit" value="Apply"; }
        form { input type="reset"; }
        nav aria-label="Main" { ul { li { a href="/schedule" { "Schedule" } } } }
        section aria-labelledby="vitals" { h2 id="vitals" { "Vital signs" } }
        section { p { "Without a name it is no region." } }
        progress aria-label="Import" value="0.5" {}
    })
    .await;
    for (role, names) in [
        (Role::Group, vec!["Saved views"]),
        (Role::Table, vec!["Active patients"]),
        (
            Role::Link,
            vec!["Skip to content", "openrunic", "Find", "Schedule"],
        ),
        (Role::Image, vec!["openrunic"]),
        (Role::Form, vec!["Filter"]),
        (Role::Button, vec!["All", "Submit", "Apply", "Reset"]),
        (Role::Navigation, vec!["Main"]),
        (Role::Region, vec!["Vital signs"]),
        (Role::ProgressBar, vec!["Import"]),
    ] {
        let found: Vec<_> = visitor.all(role).iter().map(Element::name).collect();
        assert_eq!(found, names, "{role:?}");
    }
}

#[tokio::test]
async fn an_element_is_what_it_says_it_is_and_otherwise_what_html_says() {
    let visitor = shown(html! {
        a href="/people" role="button" { "Looks like a button" }
        a { "No link without an address" }
        a role="link" aria-disabled="true" { "A link that leads nowhere" }
        ul role="presentation" { li { "Not an entry of a list" } }
        ul { li { "An entry" } }
        div role="made-up alert" { "The first that there is counts" }
        input type="search" aria-label="Search";
        input type="search" list="names" aria-label="Search with suggestions";
        datalist id="names" { option value="Tess"; }
        input type="made-up" aria-label="A line of text";
        select multiple aria-label="Several" { option { "One" } }
        input type="checkbox" role="switch" aria-label="A switch";
        header { "Not the top bar, because it is in the page" }
        aside { "A note beside the text" }
        section { aside { "A part of a part, which nobody looks for" } }
        table {
            thead { tr { th { "Name" } } }
            tbody { tr { th scope="row" { "Tess" } td { "1980" } } }
        }
    })
    .await;
    for (role, names) in [
        (Role::Button, vec!["Looks like a button"]),
        (
            Role::Link,
            vec!["Skip to content", "A link that leads nowhere"],
        ),
        (Role::ListItem, vec!["An entry"]),
        (Role::Alert, vec!["The first that there is counts"]),
        (Role::Complementary, vec!["A note beside the text"]),
        (Role::SearchBox, vec!["Search"]),
        (Role::Combobox, vec!["Search with suggestions"]),
        (Role::TextBox, vec!["A line of text"]),
        (Role::Listbox, vec!["Several"]),
        (Role::Switch, vec!["A switch"]),
        (Role::Checkbox, vec![]),
        (Role::ColumnHeader, vec!["Name"]),
        (Role::RowHeader, vec!["Tess"]),
        (Role::Cell, vec!["1980"]),
    ] {
        let read = |role| {
            if matches!(role, Role::ListItem | Role::Alert | Role::Complementary) {
                visitor
                    .all(role)
                    .iter()
                    .map(Element::text)
                    .collect::<Vec<_>>()
            } else {
                visitor.all(role).iter().map(Element::name).collect()
            }
        };
        assert_eq!(read(role), names, "{role:?}");
    }
    // A header is the top bar where it stands beside the page, and here it stands in it.
    assert!(visitor.all(Role::Banner).is_empty());
}

#[tokio::test]
async fn nobody_reads_or_presses_what_is_hidden() {
    let visitor = shown(html! {
        p hidden { "one" } button hidden { "Press one" }
        div aria-hidden="true" { button { "Press two" } "two" }
        template { button { "Press three" } "three" }
        dialog aria-label="Closed" { button { "Press four" } "four" }
        details { summary { "More" } button { "Press five" } "five" }
        div inert { button { "Press six" } "six" }
        div id="menu" popover { button { "Press seven" } "seven" }
        input type="hidden" name="eight" value="eight";
        select aria-label="Sex" { option { "nine" } option { "ten" } }
        textarea aria-label="Note" { "eleven" }
        noscript { "twelve" }
        p { "What anybody can read." }
    })
    .await;
    assert_eq!(
        visitor.text(),
        "Skip to content Test More What anybody can read."
    );
    let names: Vec<_> = visitor
        .all(Role::Button)
        .iter()
        .map(Element::name)
        .collect();
    assert!(names.is_empty(), "{names:?}");
    for (name, why) in [
        ("Press one", "hidden"),
        ("Press two", "hidden"),
        ("Press five", "folded away"),
        ("Press six", "inert"),
    ] {
        let said = complaint(|| _ = visitor.find(name));
        assert!(said.contains(why), "{name}: {said}");
    }
    // What stands in a template is not on the page at all.
    let said = complaint(|| _ = visitor.find("Press three"));
    assert!(said.contains("there is no control “Press three”"), "{said}");
}

#[tokio::test]
async fn an_open_dialog_is_all_there_is() {
    let mut visitor = shown(html! {
        button { "Behind" }
        dialog id="old" aria-label="Not modal" open { button { "Beside" } }
        div {
            dialog id="dialog" aria-label="Book" data-modal open {
                button { "Cancel" }
                form method="dialog" { button { "Close" } }
            }
        }
    })
    .await;
    visitor.finds_no("Behind");
    visitor.finds_no("Beside");
    assert_eq!(visitor.text(), "Cancel Close");
    let said = complaint(|| _ = visitor.find("Behind"));
    assert!(said.contains("behind the dialog that is open"), "{said}");
    visitor.press("Close").await;
    visitor.finds_no("Cancel");
    assert_eq!(visitor.find("Behind").name(), "Behind");
}

#[tokio::test]
async fn of_two_dialogs_that_are_open_the_later_one_is_on_top() {
    let mut visitor = shown(html! {
        dialog aria-label="Refund" data-modal open {
            form method="dialog" { button { "Keep the payment" } }
        }
        dialog aria-label="Why" data-modal open { form method="dialog" { button { "Close" } } }
    })
    .await;
    visitor.finds_no("Keep the payment");
    visitor.press("Close").await;
    assert_eq!(visitor.find("Keep the payment").name(), "Keep the payment");
}

#[tokio::test]
async fn a_browser_opens_and_closes_things_by_itself() {
    let mut visitor = shown(html! {
        details { summary { "History" } p { "Seen in May." } }
        button type="button" command="show-modal" commandfor="palette" { "Commands" }
        dialog id="palette" data-modal aria-label="Commands" {
            button type="button" command="close" commandfor="palette" { "Never mind" }
        }
        button type="button" popovertarget="menu" { "Menu" }
        div id="menu" popover { a href="/x" { "Reports" } }
        // On a wide screen the navigation is there without anybody opening it.
        nav id="navigation" popover data-modal aria-label="Main" { a href="/y" { "Schedule" } }
    })
    .await;
    visitor.does_not_see("Seen in May.");
    visitor.press("History").await;
    visitor.sees("Seen in May.");
    visitor.press("History").await;
    visitor.does_not_see("Seen in May.");

    assert_eq!(visitor.find("Schedule").attribute("href"), Some("/y"));
    visitor.finds_no("Reports");
    visitor.press("Menu").await;
    assert_eq!(visitor.find("Reports").attribute("href"), Some("/x"));
    visitor.press("Menu").await;
    visitor.finds_no("Reports");

    visitor.press(Role::Button.named("Commands")).await;
    visitor.finds_no("Schedule");
    visitor.press("Never mind").await;
    assert_eq!(visitor.find("Schedule").name(), "Schedule");
}

#[tokio::test]
async fn something_that_is_there_twice_has_to_be_named_more_exactly() {
    let visitor = shown(html! {
        table {
            caption { "Medicines" }
            @for name in ["Amoxicillin", "Ibuprofen"] {
                tr { th scope="row" { (name) } td { button { "Stop" } } td { "Since May" } }
            }
        }
        a href="/patients" { "Patients" }
        p { "All " a href="/patients" { "Patients" } }
        h2 { "Notes" }
        a href="/notes" { "Notes" }
        p { a href="#mrn" { "MRN" } ": Enter six digits." }
        input id="mrn" aria-label="MRN";
        a href="#phone" { "Phone" }
        input id="mobile" aria-label="Phone";
        span id="phone" {}
    })
    .await;
    let said = complaint(|| _ = visitor.find("Stop"));
    assert!(said.contains("there are 2 of control “Stop”"), "{said}");
    let stop = Role::Button.named("Stop").within(Role::Row, "Ibuprofen");
    assert_eq!(visitor.find(stop).name(), "Stop");
    let said =
        complaint(|| _ = visitor.find(Role::Button.named("Stop").within(Role::Row, "Aspirin")));
    assert!(said.contains("there is no Row “Aspirin”"), "{said}");
    // Two ways to the same page are no question.
    assert_eq!(
        visitor.find("Patients").attribute("href"),
        Some("/patients")
    );
    // Without a role only what can be used is meant, with one it is that.
    assert_eq!(visitor.find("Notes").attribute("href"), Some("/notes"));
    assert_eq!(
        visitor.find(Role::Heading.named("Notes")).attribute("href"),
        None
    );
    // A link to a field means the field, and one that leads somewhere else does not.
    assert_eq!(visitor.find("MRN").attribute("href"), None);
    let link = visitor.find(Role::Link.named("MRN"));
    assert_eq!(link.attribute("href"), Some("#mrn"));
    let said = complaint(|| _ = visitor.find("Phone"));
    assert!(said.contains("there are 2 of control “Phone”"), "{said}");
    // The whole name counts.
    visitor.finds_no("Patient");
    visitor.finds_no("patients");
}

#[tokio::test]
async fn a_table_is_read_row_by_row() {
    let visitor = shown(html! {
        table {
            caption { "Patients" }
            thead { tr { th { "Name" } th { "Born" } } }
            tbody {
                tr { td { a href="/1" { "Patientsson, " b { "Tess" } } } td { "1980" span hidden { "x" } } }
                tr { th scope="row" { "Testov, Boris" } td {} }
            }
        }
    })
    .await;
    assert_eq!(
        visitor.find(Role::Table).rows(),
        [["Patientsson, Tess", "1980"], ["Testov, Boris", ""]]
    );
}

#[tokio::test]
async fn a_hint_and_a_mistake_are_read_after_the_name() {
    let visitor = shown(html! {
        input aria-label="MRN" aria-describedby="hint more";
        p id="hint" { "Printed on the card." } p id="more" hidden { "Six digits." }
        input aria-label="Phone" aria-invalid="true" aria-describedby="wrong";
        p id="wrong" { "Enter a number." }
        button title="Ctrl and P" { "Print" }
        button title="Next day" { svg {} }
    })
    .await;
    assert_eq!(
        visitor.find("MRN").description(),
        "Printed on the card. Six digits."
    );
    assert_eq!(visitor.find("MRN").mistake(), None);
    assert_eq!(
        visitor.find("Phone").mistake().as_deref(),
        Some("Enter a number.")
    );
    assert_eq!(visitor.find("Print").description(), "Ctrl and P");
    // A title that is the name is not said twice.
    assert_eq!(visitor.find("Next day").description(), "");
}

#[tokio::test]
async fn a_page_with_something_no_page_may_have_ends_the_test() {
    for (body, why) in [
        (html! { p id="a" {} p id="a" {} }, "the id a is there twice"),
        (html! { p id="a b" {} }, "an id that nothing can refer to"),
        (
            html! { input aria-label="One" autofocus; input aria-label="Two" autofocus; },
            "<input> wants the cursor, and something before it has it",
        ),
        (
            html! { input aria-label="One" autofocus; p role="alert" tabindex="-1" autofocus {} },
            "<p> wants the cursor, and something before it has it",
        ),
        (html! { input; }, "<input> has no name"),
        (html! { button { svg {} } }, "<button> has no name"),
        (html! { a href="/x" { img src="/x"; } }, "has no name"),
        (html! { dialog open {} }, "<dialog> has no name"),
        (
            html! { label for="none" { "Name" } },
            "refers to none in for",
        ),
        (html! { a href="#none" { "Go" } }, "leads to #none"),
        (html! { p style="color: red" {} }, "has the attribute style"),
        (html! { p onclick="x()" {} }, "has the attribute onclick"),
        (html! { script { "x()" } }, "has its content in the page"),
        (html! { p role="alrt" {} }, "has a role that is none"),
        (html! { h1 { "Another one" } }, "it has 2 times <h1>"),
        (html! { p { div {} } }, "a browser has to repair it"),
        (
            html! { a href="/x" { "Go " button { "there" } } },
            "<button> stands in something else",
        ),
        (
            html! { button type="button" { "Copy" } },
            "nothing happens at",
        ),
        (
            html! { dialog aria-label="Refund" { a href="/bill" data-close { "Close" } a href="/bill" { "Keep" } } },
            "<a> leads out of the dialog like its way out",
        ),
        (
            html! {
                form method="post" action="/x" {
                    dialog aria-label="Sign" {
                        button name="step" value="look" data-close { "Close" }
                        button name="step" value="look" { "Not yet" }
                        button { "Sign" }
                    }
                }
            },
            "<button> leads out of the dialog like its way out",
        ),
    ] {
        let text = body.clone().into_string();
        let said = complaint_of(async { drop(shown(body).await) }).await;
        assert!(said.contains(why), "{text}: {said}");
    }
    // What is wrong with a form takes the cursor from the field that begins with it, and a dialog has its own.
    let visitor = shown(html! {
        p role="alert" tabindex="-1" autofocus { "Enter a name." }
        input aria-label="One" autofocus;
        dialog id="more" aria-label="More" { input aria-label="Two" autofocus; }
    })
    .await;
    assert_eq!(visitor.focus().unwrap().text(), "Enter a name.");
}
