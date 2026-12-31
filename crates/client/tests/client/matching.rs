use openrunic_client::matching::Origin::{self, Moves, New, Stays};
use openrunic_client::matching::{Child, Neighbour, TEXT, next_home, origins, purpose};

use crate::support::Numbers;

fn row(id: &str) -> Child {
    Child {
        kind: "li".to_owned(),
        id: id.to_owned(),
        ..Child::default()
    }
}

fn link(address: &str, content: u64) -> Child {
    Child {
        kind: "a".to_owned(),
        purpose: address.to_owned(),
        content,
        ..Child::default()
    }
}

fn entry(content: u64) -> Child {
    Child { content, ..row("") }
}

fn holds(ids: &[&str]) -> Child {
    Child {
        kind: "div".to_owned(),
        inside: ids.iter().map(ToString::to_string).collect(),
        ..Child::default()
    }
}

fn text() -> Child {
    Child {
        kind: TEXT.to_owned(),
        ..Child::default()
    }
}

#[test]
fn a_child_is_recognised_by_its_id_wherever_it_stands() {
    let old = [row("anna"), row("bert"), row("carl")];
    let new = [row("bert"), row("carl"), row("anna")];
    assert_eq!(origins(&old, &new, None), [Stays(1), Stays(2), Moves(0)]);
}

#[test]
fn a_child_with_another_id_is_another_child() {
    assert_eq!(origins(&[row("anna")], &[row("bert")], None), [New]);
    assert_eq!(origins(&[row("anna")], &[row("")], None), [New]);
    assert_eq!(origins(&[row("")], &[row("anna")], None), [New]);
}

#[test]
fn the_same_id_on_another_kind_of_element_is_another_child() {
    let heading = Child {
        kind: "h2".to_owned(),
        ..row("anna")
    };
    assert_eq!(origins(&[row("anna")], &[heading], None), [New]);
}

#[test]
fn an_id_that_is_there_twice_is_used_once() {
    let twice = [row("anna"), row("anna")];
    let found = origins(&twice, &twice, None);
    assert_eq!(found.iter().filter(|origin| **origin != New).count(), 1);
}

#[test]
fn a_box_is_recognised_by_what_is_in_it() {
    let old = [holds(&["name"]), holds(&["street", "town"])];
    let new = [holds(&["town", "street"]), holds(&["other"])];
    assert_eq!(origins(&old, &new, Some(1)), [Stays(1), Moves(0)]);
}

#[test]
fn the_box_that_shares_most_is_the_one_and_of_equals_the_first() {
    let old = [holds(&["a"]), holds(&["a", "b"]), holds(&["a", "b"])];
    assert_eq!(origins(&old, &[holds(&["a", "b"])], None), [Stays(1)]);
}

#[test]
fn a_form_for_another_record_is_another_form_even_with_the_same_field_in_it() {
    let form = |address: &str| Child {
        kind: "form".to_owned(),
        purpose: address.to_owned(),
        ..holds(&["note"])
    };
    assert_eq!(
        origins(
            &[form("/patients/1/note")],
            &[form("/patients/2/note")],
            None
        ),
        [New]
    );
    assert_eq!(
        origins(
            &[form("/patients/1/note")],
            &[form("/patients/1/note")],
            None
        ),
        [Stays(0)]
    );
}

#[test]
fn an_id_does_not_make_a_form_for_another_record_the_same_form() {
    let form = |address: &str| Child {
        kind: "form".to_owned(),
        purpose: address.to_owned(),
        ..row("note")
    };
    let (one, two) = ([form("/patients/1/note")], [form("/patients/2/note")]);
    assert_eq!(origins(&one, &two, None), [New]);
    assert_eq!(origins(&one, &one, None), [Stays(0)]);
}

#[test]
fn an_id_makes_a_link_to_another_address_the_same_link() {
    let link = |address: &str| Child {
        purpose: address.to_owned(),
        ..row("next-day")
    };
    assert_eq!(origins(&[link("/13")], &[link("/14")], None), [Stays(0)]);
}

/// The purpose of an element with these attributes and these words in it.
fn purpose_of(kind: &str, attributes: &[(&str, &str)], words: &str) -> String {
    let says = |name: &str| {
        let mut attributes = attributes.iter();
        let found = attributes.find(|(known, _)| *known == name);
        found.map_or_else(String::new, |(_, value)| (*value).to_owned())
    };
    purpose(kind, says, || words.to_owned())
}

#[test]
fn a_button_that_does_something_else_or_says_something_else_is_another_button() {
    let sign = purpose_of("button", &[("name", "step"), ("value", "sign")], "Sign");
    for (attributes, words) in [
        ([("name", "step"), ("value", "discard")], "Sign"),
        ([("name", "other"), ("value", "sign")], "Sign"),
        ([("name", "step"), ("value", "sign")], "Sign addendum"),
    ] {
        assert_ne!(purpose_of("button", &attributes, words), sign);
    }
    let remove = |whom| purpose_of("button", &[("aria-label", whom)], "");
    assert_ne!(remove("Remove Testina"), remove("Remove Example"));
    for attribute in ["formaction", "commandfor", "popovertarget"] {
        let one = purpose_of("button", &[(attribute, "one")], "Go");
        assert_ne!(one, purpose_of("button", &[(attribute, "two")], "Go"));
    }
}

#[test]
fn a_field_is_known_by_its_name_and_a_box_to_tick_by_what_it_stands_for() {
    let text = |value| purpose_of("input", &[("name", "reason"), ("value", value)], "");
    assert_eq!(text("Cough"), text("Fever"));
    let tick = |value| {
        let attributes = [("type", "checkbox"), ("name", "role"), ("value", value)];
        purpose_of("input", &attributes, "")
    };
    assert_ne!(tick("clinician"), tick("billing"));
    for kind in ["select", "textarea"] {
        let named = |name| purpose_of(kind, &[("name", name)], "Room 1");
        assert_ne!(named("room"), named("ward"));
    }
    assert_ne!(
        purpose_of("label", &[("for", "room")], "Room"),
        purpose_of("label", &[("for", "ward")], "Room")
    );
}

#[test]
fn a_box_is_known_by_its_first_class_and_not_by_the_state_it_is_in() {
    let row = |class| purpose_of("li", &[("class", class)], "Testina Patientsson");
    assert_eq!(row("or-row"), row("or-row or-row--late"));
    assert_ne!(row("or-row"), row("or-heading"));
    assert_ne!(
        purpose_of("div", &[("role", "group")], ""),
        purpose_of("div", &[("role", "status")], "")
    );
    assert_ne!(
        purpose_of("a", &[("href", "/1"), ("class", "or-link")], "Open"),
        purpose_of("a", &[("href", "/2"), ("class", "or-link")], "Open")
    );
}

#[test]
fn a_link_to_another_address_is_another_link() {
    let old = [link("/patients/1", 1), link("/patients/2", 2)];
    let new = [link("/patients/2", 2), link("/patients/3", 3)];
    assert_eq!(origins(&old, &new, None), [Stays(1), New]);
}

#[test]
fn an_entry_that_has_not_changed_is_itself_when_the_one_before_it_has_gone() {
    let old = [entry(1), entry(2), entry(3)];
    let new = [entry(2), entry(3)];
    assert_eq!(origins(&old, &new, None), [Stays(1), Stays(2)]);
}

#[test]
fn what_is_left_is_taken_in_its_order() {
    let old = [entry(1), entry(2)];
    let new = [entry(10), entry(20), entry(30)];
    assert_eq!(origins(&old, &new, None), [Stays(0), Stays(1), New]);
}

#[test]
fn text_belongs_to_the_element_in_front_of_it() {
    let old = [text(), row("a"), text(), row("b"), text()];
    let new = [text(), row("b"), text(), row("a"), text()];
    assert_eq!(
        origins(&old, &new, Some(1)),
        [Stays(0), Moves(3), Moves(4), Stays(1), Stays(2)]
    );
}

#[test]
fn text_behind_something_new_is_new() {
    let old = [row("a"), text()];
    let new = [row("b"), text()];
    assert_eq!(origins(&old, &new, None), [New, New]);
}

#[test]
fn what_has_the_focus_is_never_moved() {
    let old = [row("a"), row("b"), row("c"), row("d")];
    let new = [row("d"), row("a"), row("b"), row("c")];
    assert_eq!(
        origins(&old, &new, None),
        [Moves(3), Stays(0), Stays(1), Stays(2)]
    );
    assert_eq!(
        origins(&old, &new, Some(3)),
        [Stays(3), Moves(0), Moves(1), Moves(2)]
    );
}

/// Puts the old children where the answer says, the way the program does it: what stays is not
/// touched, and everything else is put behind the one before it. New children are `None`.
fn carry_out(old: &[Child], plan: &[Origin]) -> Vec<Option<usize>> {
    let is_named = |place: &usize| plan.contains(&Stays(*place)) || plan.contains(&Moves(*place));
    let mut there: Vec<Option<usize>> = (0..old.len()).filter(is_named).map(Some).collect();
    let mut end = 0;
    for origin in plan {
        let child = match origin {
            Stays(place) | Moves(place) => Some(*place),
            New => None,
        };
        let from = child.map(|_| there.iter().position(|other| *other == child).unwrap());
        if let Stays(_) = origin {
            assert!(
                from >= Some(end),
                "it stands before the one in front of it: {plan:?}"
            );
            end = from.unwrap() + 1;
            continue;
        }
        if let Some(from) = from {
            there.remove(from);
            end -= usize::from(from < end);
        }
        there.insert(end, child);
        end += 1;
    }
    there
}

#[test]
fn any_list_becomes_any_other() {
    for seed in 0..4000 {
        let mut numbers = Numbers::from(seed);
        let mut list = || -> Vec<Child> {
            let mut children: Vec<Child> = Vec::new();
            for _ in 0..numbers.below(9) {
                let child = match numbers.below(6) {
                    0 | 1 => row(&format!("id-{}", numbers.below(12))),
                    2 => link(&format!("/{}", numbers.below(4)), 0),
                    3 => holds(&[&format!("in-{}", numbers.below(6))]),
                    4 => text(),
                    _ => entry(numbers.below(5) as u64),
                };
                if child.id.is_empty() || children.iter().all(|other| other.id != child.id) {
                    children.push(child);
                }
            }
            children
        };
        let (old, new) = (list(), list());
        let holding = (!old.is_empty()).then(|| numbers.below(old.len()));
        let plan = origins(&old, &new, holding);

        let there = carry_out(&old, &plan);
        assert_eq!(there.len(), new.len(), "seed {seed}");
        for (child, place) in new.iter().zip(&there) {
            let Some(place) = place else { continue };
            assert_eq!(old[*place].kind, child.kind, "seed {seed}");
            assert_eq!(old[*place].id, child.id, "seed {seed}");
        }
        for child in new.iter().filter(|child| !child.id.is_empty()) {
            let known = old.iter().any(|other| other.id == child.id);
            let at = new.iter().position(|other| other == child).unwrap();
            assert_eq!(there[at].is_some(), known, "seed {seed}: {}", child.id);
        }
        let is_moved = |place| plan.contains(&Moves(place));
        assert!(!holding.is_some_and(is_moved), "seed {seed}");
    }
}

const ENTRY: Neighbour = Neighbour {
    stays: true,
    is_control: false,
};
const GONE: Neighbour = Neighbour {
    stays: false,
    is_control: false,
};
const BUTTON: Neighbour = Neighbour {
    stays: true,
    is_control: true,
};

#[test]
fn the_focus_goes_to_what_took_the_place_of_what_has_gone() {
    assert_eq!(next_home(&[ENTRY, GONE, ENTRY], 1), Some(2));
    assert_eq!(next_home(&[ENTRY, GONE, GONE, ENTRY], 1), Some(3));
}

#[test]
fn at_the_end_of_a_list_it_goes_to_the_entry_before() {
    assert_eq!(next_home(&[ENTRY, ENTRY, GONE], 2), Some(1));
}

#[test]
fn with_nothing_left_it_goes_to_the_element_around() {
    assert_eq!(next_home(&[GONE], 0), None);
    assert_eq!(next_home(&[GONE, GONE], 0), None);
}

#[test]
fn it_never_goes_to_another_button_that_enter_would_press() {
    assert_eq!(next_home(&[GONE, BUTTON, ENTRY], 0), None);
    assert_eq!(next_home(&[BUTTON, GONE], 1), None);
}
