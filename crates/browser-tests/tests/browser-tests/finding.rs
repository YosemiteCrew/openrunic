//! Saying what is meant, and being told when it is not there.

use crate::support::{hasty, on, on_with, why};
use openrunic_browser_tests::{
    Answer, Area, Failure, any, button, dialog, exactly, field, heading, link, matching, role,
    selector, text,
};

#[test]
fn something_is_found_by_what_it_is_and_what_it_is_called() {
    let markup = r##"<h1>Schedule</h1><a href="#x">Patients</a><button>Find available</button>
        <button aria-label="Close"><svg></svg></button>
        <dialog open aria-label="Book appointment"><p>For Tess</p></dialog>
        <aside aria-label="Page context"></aside><div role="status">Saved</div>"##;
    on(markup, |page| {
        page.sees(&heading("Schedule")).unwrap();
        page.sees(&link("Patients")).unwrap();
        page.sees(&button("Find available")).unwrap();
        page.sees(&dialog("Book appointment")).unwrap();
        page.sees(&any("status")).unwrap();
        assert_eq!(page.name_of(&button("clos")).unwrap(), "Close");
    });
}

#[test]
fn a_plain_name_may_be_a_part_and_in_any_letters_and_an_exact_one_may_not() {
    let markup = "<button>Allocate oldest first</button><label>Amount <input></label>
        <label>Amount allocated <input></label>";
    on(markup, |page| {
        page.sees(&button("allocate   OLDEST")).unwrap();
        for (find, how_many) in [
            (field("Amount"), 2),
            (field(exactly("Amount")), 1),
            (field(exactly("amount")), 0),
            (button(matching("^Allocate .* first$")), 1),
            (button(matching("^allocate")), 0),
        ] {
            assert_eq!(page.count(&find).unwrap(), how_many, "{find}");
        }
    });
}

#[test]
fn a_field_is_found_by_its_label_whatever_kind_it_is_and_however_it_got_it() {
    let markup = "<label>Reason <input></label><label for=d>Born on</label><input type=date id=d>
        <select aria-label=Room><option>1</select><input type=checkbox aria-labelledby=c>
        <span id=c>Fasting</span><div role=switch tabindex=0 aria-label=Aloud>Off</div>";
    on(markup, |page| {
        for label in ["Reason", "Born on", "Room", "Fasting", "Aloud"] {
            page.sees(&field(label)).unwrap();
        }
        // A browser puts fields and buttons of its own into the one for a date. They are not the page's.
        assert_eq!(page.count(&any("spinbutton")).unwrap(), 0);
        assert_eq!(page.count(&any("button")).unwrap(), 0);
    });
}

#[test]
fn one_thing_is_meant_unless_the_test_says_which() {
    let markup = "<button>Sign 1 order</button><button>Sign 2 orders</button><p>a</p>";
    on_with(markup, hasty(), |page| {
        let sign = button(matching(r"^Sign \d+ order"));
        assert_eq!(
            why(page.sees(&sign)),
            "see button /^Sign \\d+ order/: there are 2 and it is not said which one is meant: \
             \"Sign 1 order\", \"Sign 2 orders\""
        );
        for (which, name) in [
            (sign.clone().first(), "Sign 1 order"),
            (sign.clone().at(1), "Sign 2 orders"),
            (sign.clone().last(), "Sign 2 orders"),
        ] {
            assert_eq!(page.name_of(&which).unwrap(), name);
        }
        assert_eq!(
            why(page.sees(&sign.at(2))),
            "see number 3 of button /^Sign \\d+ order/: there are only 2: \"Sign 1 order\", \
             \"Sign 2 orders\""
        );
    });
}

#[test]
fn things_are_counted_in_the_order_they_are_read() {
    let markup = "<ul><li><button>Fever</button><ul><li><button>Since Monday</button></ul>
        <li><button>Cough</button></ul>";
    on(markup, |page| {
        for (at, name) in ["Fever", "Since Monday", "Cough"].into_iter().enumerate() {
            assert_eq!(page.name_of(&any("button").at(at)).unwrap(), name);
        }
        assert_eq!(page.name_of(&any("button").last()).unwrap(), "Cough");
    });
}

#[test]
fn what_is_there_instead_is_said() {
    let markup = "<button>Book</button><button>Cancel</button><label>Reason <input></label>
        <p>Nothing is booked yet.</p><div role=status>Saved</div>";
    on_with(markup, hasty(), |page| {
        for (find, instead) in [
            (
                button("Check in"),
                "see button \"Check in\": there is none. What there is as button: \"Book\", \"Cancel\"",
            ),
            (
                role("tab", "Results"),
                "see tab \"Results\": there is none. There is no tab at all",
            ),
            (
                field("Patient"),
                "see field \"Patient\": there is none. What there is as field: \"Reason\"",
            ),
            (
                text("Checked in"),
                "see text \"Checked in\": there is none. The page says: Book Cancel Reason Nothing is \
                 booked yet. Saved",
            ),
            (
                selector(".or-table"),
                "see .or-table: there is none. Nothing on the page is like that",
            ),
            (
                any("status").saying("Checked in"),
                "see status saying \"Checked in\": there is none. What they say: \"Saved\"",
            ),
            (
                button("Book").inside(&dialog("Book appointment")),
                "see button \"Book\" inside dialog \"Book appointment\": there is none. Nothing can be \
                 inside dialog \"Book appointment\", because there is none. There is no dialog at all",
            ),
        ] {
            assert_eq!(why(page.sees(&find)), instead);
        }
    });
}

#[test]
fn a_long_list_of_what_is_there_is_cut_short() {
    let many: String = (1..=42)
        .map(|number| format!("<button>Slot {number}</button>"))
        .collect();
    let markup = format!("{many}<p>{}</p>", "word ".repeat(500));
    on_with(&markup, hasty(), |page| {
        let names = why(page.sees(&button("Check in")));
        assert!(
            names.ends_with("\"Slot 39\", \"Slot 40\", and 2 more"),
            "{names}"
        );
        let words = why(page.sees(&text("Check in")));
        assert!(words.ends_with("..."), "{words}");
        assert!(words.len() < 1600, "{words}");
    });
}

#[test]
fn only_what_is_inside_something_is_looked_at() {
    let markup = "<section aria-label=One><button>Sign</button><p class=a>x</p><p>Due</p></section>
        <section aria-label=Two><button>Sign</button><p class=a>x</p><p>Due</p>
        <section aria-label=Three>x</section></section>";
    on(markup, |page| {
        let two = role("region", "Two");
        for find in [button("Sign"), selector(".a"), text("Due")] {
            assert_eq!(page.count(&find).unwrap(), 2, "{find}");
            assert_eq!(page.count(&find.inside(&two)).unwrap(), 1);
        }
        // Something is not inside itself.
        assert_eq!(page.count(&any("region").inside(&two)).unwrap(), 1);
    });
}

#[test]
fn what_cannot_be_seen_is_not_there() {
    let markup = "<p style='display:none'>None</p><p style='visibility:hidden'>Hidden</p>
        <p hidden>Not shown</p><p class=empty></p>
        <button style='display:none'>Book</button><button style='visibility:hidden'>Sign</button>
        <section style='display:contents'><p>Shown</p></section>
        <div style='opacity:0'>Clear <p>Inside</p><input aria-label=Name></div>
        <input type=checkbox aria-label=Agree style='opacity:0'>";
    on_with(markup, hasty(), |page| {
        for words in ["None", "Hidden", "Not shown", "Clear", "Inside"] {
            page.does_not_see(&text(words)).unwrap();
        }
        for name in ["Book", "Sign"] {
            assert_eq!(page.count(&button(name)).unwrap(), 0);
        }
        page.sees(&text("Shown")).unwrap();
        page.sees(&selector("section")).unwrap();
        assert_eq!(page.count(&field("Name")).unwrap(), 0);
        // The design system hides a box like this and draws one in its place.
        page.sees(&field("Agree")).unwrap();
        for find in ["[hidden]", ".empty"] {
            assert_eq!(
                why(page.sees(&selector(find))),
                format!("see {find}: it is there and cannot be seen")
            );
        }
        // What nobody can see is not what the page says either.
        assert_eq!(page.words().unwrap(), "Shown");
    });
}

/// Whoever cannot see goes by the names of things. A field that is only made small is still read out to
/// them, and what they write into it counts.
#[test]
fn what_is_read_out_is_not_gone_because_nobody_sees_it() {
    let markup = "<div style='height:0;overflow:hidden'><textarea aria-label=Note
        style='height:0;padding:0;border:0'></textarea></div><div role=status></div>";
    on_with(markup, hasty(), |page| {
        for find in [field("Note"), role("textbox", "Note")] {
            assert_eq!(page.count(&find).unwrap(), 0);
            assert_eq!(
                why(page.does_not_see(&find)),
                format!("see no {find}: it is still there")
            );
        }
        // Nothing is read out of a region that is empty.
        page.does_not_see(&any("status")).unwrap();
    });
}

#[test]
fn a_text_is_the_innermost_thing_that_says_it() {
    let markup = "<section><p>Nothing <b>blocks</b>\n this visit</p></section>";
    on(markup, |page| {
        let words = text("nothing blocks this visit");
        assert_eq!(page.property_of(&words, "tagName").unwrap(), "P");
        page.sees(&selector("p b")).unwrap();
    });
}

#[test]
fn a_text_has_a_space_wherever_it_can_be_seen_to_end() {
    let markup = "<button>Book</button><button>Cancel</button><p>12<b>5</b> mg<br>daily</p>
        <table><tr><td>Tess</td><td>38.00</td></tr></table><ul><li>One</li><li>Two</li></ul>";
    on(markup, |page| {
        assert_eq!(
            page.words().unwrap(),
            "Book Cancel 125 mg daily Tess 38.00 One Two"
        );
    });
}

#[test]
fn it_is_waited_for_what_comes_and_for_what_goes() {
    let markup = "<p id=p>Loading</p><button id=b disabled>Sign</button><script>
        setTimeout(()=>{p.textContent='Twelve visits';b.disabled=false},400)</script>";
    on(markup, |page| {
        page.sees_disabled(&button("Sign")).unwrap();
        page.does_not_see(&text("Loading")).unwrap();
        page.says(&selector("p"), "twelve").unwrap();
        page.sees_enabled(&button("Sign")).unwrap();
    });
}

#[test]
fn what_does_not_come_to_pass_is_said() {
    let markup = "<p>Loading</p><button>Sign</button><button disabled>Send</button>";
    on_with(markup, hasty(), |page| {
        assert_eq!(
            why(page.does_not_see(&text("Loading"))),
            "see no text \"Loading\": it is still there"
        );
        assert_eq!(
            why(page.sees_disabled(&button("Sign"))),
            "see button \"Sign\" disabled: it is not disabled"
        );
        assert_eq!(
            why(page.sees_enabled(&button("Send"))),
            "see button \"Send\" enabled: it is not enabled"
        );
        assert_eq!(
            why(page.says(&selector("p"), "Twelve visits")),
            "see \"Twelve visits\" in p: it says: Loading"
        );
        assert_eq!(
            why(page.wait_until("have moved", |_| Ok(false))),
            "have moved: it did not come to that"
        );
    });
}

#[test]
fn everything_about_an_element_can_be_read() {
    let markup = "<style>body{margin:0}</style>
        <p id=reading data-unit=mg style='margin:0;padding:3px 7px;width:80px;height:20px'>
        12  <b>mg</b></p><span>two<br>lines</span>";
    on_with(markup, hasty(), |page| {
        let reading = selector("#reading");
        assert_eq!(page.text_of(&reading).unwrap(), "12 mg");
        assert_eq!(page.property_of(&reading, "id").unwrap(), "reading");
        let unit = page.attribute_of(&reading, "data-unit").unwrap();
        assert_eq!(unit.as_deref(), Some("mg"));
        assert_eq!(page.attribute_of(&reading, "title").unwrap(), None);
        assert_eq!(page.style_of(&reading, "padding-left").unwrap(), "7px");
        let place = Area {
            left: 0.0,
            top: 0.0,
            width: 94.0,
            height: 26.0,
        };
        assert_eq!(page.area_of(&reading).unwrap(), place);
        // What is written over two lines has a box on each, and one area around both.
        let lines = page.boxes_of(&selector("span")).unwrap();
        let [first, second] = lines.as_slice() else {
            panic!("it has the boxes {lines:?}");
        };
        let both = page.area_of(&selector("span")).unwrap();
        assert_eq!((both.left, both.top), (0.0, first.top));
        assert_eq!(both.width, first.width.max(second.width));
        assert_eq!(both.height, second.top + second.height - first.top);
        assert_eq!(
            why(page.text_of(&selector("table"))),
            "read innerText of table: there is none. Nothing on the page is like that"
        );
    });
}

#[test]
fn a_pattern_that_is_none_is_a_fault_of_the_test() {
    on_with("<p>x</p>", hasty(), |page| {
        let (it, none) = (selector("p"), || matching("("));
        for went in [
            page.sees(&text(none())),
            page.sees(&button(none())),
            page.sees(&selector("p").saying(none())),
            page.says(&it, none()),
            page.choose(&it, none()),
            page.arrives_at(none()),
            page.receives(none()).map(drop),
            page.tolerates(none()),
            page.prepare(none(), Answer::BreaksOff),
        ] {
            assert!(
                matches!(&went, Err(Failure::CouldNotRun(why)) if why.contains("cannot be compared")),
                "{went:?}"
            );
        }
    });
}
