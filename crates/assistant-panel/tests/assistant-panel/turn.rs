//! What may be shown of a turn. These are the rules of ADR-0005 and ADR-0006.

use openrunic_assistant_panel::{
    Heard, Outcome, Reader, Turn, UNEXPECTED_DRAFT, UNREACHED, Withheld,
};
use serde_json::Value;

use crate::support::{deferred, event, failed, finished, proposal, sources, step, words};

/// A turn in which the API has said this.
fn after(reader: Reader, events: &[Value]) -> Turn {
    let mut turn = Turn::new(0, "What changed?", reader);
    for said in events {
        turn.hear(event(said.clone()));
    }
    turn
}

fn staff(events: &[Value]) -> Turn {
    after(Reader::Staff, events)
}

fn patient(events: &[Value]) -> Turn {
    after(Reader::Patient, events)
}

/// How a turn ended: what is left of the answer, and why the rest is not there.
fn left(turn: &Turn) -> (&str, Option<Withheld>) {
    assert!(turn.is_over());
    (&turn.answer, turn.withheld)
}

#[test]
fn an_answer_grows_by_what_arrives() {
    let mut turn = staff(&[]);
    let mut says = |text: &str| turn.hear(event(words(text)));
    // There is no paragraph before the first word.
    assert_eq!(says("\n"), Heard::Nothing);
    assert_eq!(says("The last"), Heard::More);
    assert_eq!(says(" vis"), Heard::Words(" vis".to_owned()));
    assert_eq!(says("it.\nIt"), Heard::Words("it.\nIt".to_owned()));
    // Nor is there one after an empty line, until something stands in it.
    assert_eq!(says("\n\n"), Heard::Nothing);
    assert_eq!(says("  "), Heard::Nothing);
    assert_eq!(says("Then"), Heard::More);
    assert_eq!(says("\n"), Heard::Words("\n".to_owned()));
    // The line was the beginning of an empty one, and is no part of the paragraph any more.
    assert_eq!(says("\n"), Heard::More);
    assert_eq!(turn.answer, "\nThe last visit.\nIt\n\n  Then\n\n");
}

#[test]
fn every_paragraph_is_text_and_only_the_last_one_grows() {
    let turn = staff(&[words("<b>One</b> & two.\n\n\n\nThree"), sources(&["Visit"])]);
    let drawn = turn.paragraphs("said").into_string();
    let first = "<p class=\"said\">&lt;b&gt;One&lt;/b&gt; &amp; two.</p>\n\n";
    let last = "<p class=\"said\" id=\"assistant-turn-0-text\">Three</p>\n\n";
    assert_eq!(drawn, format!("{first}{last}"));
}

#[test]
fn a_patient_reads_an_answer_from_the_moment_its_records_are_there() {
    let shows = |turn: &Turn| turn.paragraphs("said").into_string();
    let cold = "It was a cold.";
    let mut turn = patient(&[]);
    assert_eq!(turn.hear(event(words(cold))), Heard::Nothing);
    assert_eq!(shows(&turn), "");
    assert_eq!(turn.hear(event(sources(&["Visit"]))), Heard::More);
    assert!(shows(&turn).contains(cold));
    let more = turn.hear(event(words(" You")));
    assert_eq!(more, Heard::Words(" You".to_owned()));
    // The staff reads along from the first word.
    assert!(shows(&staff(&[words(cold)])).contains(cold));
}

#[test]
fn a_step_that_is_over_does_not_begin_again() {
    let steps = [
        step("chart.read", "Reading the chart", "active"),
        step("notes.read", "Reading the notes", "active"),
        step("chart.read", "Reading the chart", "done"),
        step("chart.read", "Reading the chart", "active"),
    ];
    let turn = staff(&steps);
    let steps: Vec<_> = turn
        .steps
        .iter()
        .map(|step| (step.label.as_str(), step.is_done))
        .collect();
    assert_eq!(
        steps,
        [("Reading the chart", true), ("Reading the notes", false)]
    );
}

#[test]
fn a_patient_reads_every_step_once_and_the_staff_every_tool() {
    let steps = [
        step("bills.list", "Reading your bills", "active"),
        step("bills.payments", "Reading your bills", "done"),
    ];
    assert_eq!(staff(&steps).steps.len(), 2);
    let turn = patient(&steps);
    assert_eq!(turn.steps.len(), 1);
    assert!(turn.steps[0].is_done);
}

#[test]
fn nothing_is_shown_of_an_answer_whose_records_did_not_arrive() {
    let answer = [words("It was a cold."), finished("completed")];
    for turn in [staff(&answer), patient(&answer)] {
        assert_eq!(left(&turn), ("", Some(Withheld::Unsourced)));
    }
    let answer = [
        words("It was a cold."),
        sources(&["Visit"]),
        finished("completed"),
    ];
    for turn in [staff(&answer), patient(&answer)] {
        assert_eq!(left(&turn), ("It was a cold.", None));
    }
    // Without a word there is nothing to withhold.
    let turn = staff(&[words(" \n"), finished("completed")]);
    assert_eq!(left(&turn), ("", None));
}

#[test]
fn a_patient_sees_nothing_of_a_turn_that_failed_and_the_staff_what_has_its_records() {
    let answer = [
        words("It was a cold. It was"),
        sources(&["Visit"]),
        failed("AGENT_TURN_LIMIT"),
        finished("failed"),
    ];
    let turn = staff(&answer);
    assert_eq!(left(&turn), ("It was a cold. It was", None));
    assert_eq!(turn.sources.len(), 1);
    let turn = patient(&answer);
    assert_eq!(left(&turn), ("", None));
    assert!(turn.sources.is_empty());
    assert_eq!(turn.failures[0].code, "AGENT_TURN_LIMIT");
    // Nobody is told that something is withheld when there was nothing.
    let turn = staff(&[failed("AGENT_TURN_LIMIT"), finished("failed")]);
    assert_eq!(left(&turn), ("", None));
    // Without its records it is nothing for the staff either.
    let turn = staff(&[words("It was a cold."), finished("failed")]);
    assert_eq!(left(&turn), ("", Some(Withheld::Unsourced)));
}

#[test]
fn an_answer_that_is_stopped_ends_with_a_whole_sentence() {
    for (said, kept) in [
        ("One. Two. Thr", "One. Two."),
        ("One! Is it two? Thr", "One! Is it two?"),
        ("She said \"no.\" Then", "She said \"no.\""),
        ("(One.) [Two.] 'Three.' Fo", "(One.) [Two.] 'Three.'"),
        ("One.\n\nTwo", "One."),
        ("One.", "One."),
        // A number is not the end of a sentence.
        ("Take 2.5 mg", ""),
        ("Take 1. Then 2.5 mg", "Take 1."),
        ("No sentence", ""),
        ("Größe: 1,80 m. Gewicht", "Größe: 1,80 m."),
    ] {
        let turn = staff(&[words(said), sources(&["Visit"])]).stopped();
        let why = kept.is_empty().then_some(Withheld::Incomplete);
        assert_eq!(left(&turn), (kept, why), "{said}");
        assert_eq!(turn.outcome, Some(Outcome::Stopped));
    }
}

#[test]
fn an_answer_that_is_stopped_before_its_records_arrive_is_not_shown() {
    let turn = staff(&[words("It was a cold. It")]).stopped();
    assert_eq!(left(&turn), ("", Some(Withheld::Unsourced)));
    let turn = staff(&[]).stopped();
    assert_eq!(left(&turn), ("", None));
}

#[test]
fn whoever_stops_a_moment_too_late_loses_nothing() {
    let turn = staff(&[words("One. Tw"), sources(&["Visit"]), finished("completed")]);
    assert_eq!(turn.stopped(), turn);
    assert_eq!(turn.broken_off(), turn);
}

#[test]
fn an_answer_that_breaks_off_has_failed() {
    let turn = staff(&[words("One. Tw"), sources(&["Visit"])]).broken_off();
    assert_eq!(turn.outcome, Some(Outcome::Failed));
    assert_eq!(turn.failures[0].code, UNREACHED);
    assert_eq!(left(&turn), ("One. Tw", None));
}

#[test]
fn nothing_is_added_after_the_end() {
    let mut turn = staff(&[words("One."), sources(&["Visit"]), finished("completed")]);
    let before = turn.clone();
    for late in [
        words(" Two."),
        sources(&["Note"]),
        failed("LATE"),
        finished("failed"),
    ] {
        assert_eq!(turn.hear(event(late)), Heard::Nothing);
    }
    assert_eq!(turn, before);
}

#[test]
fn the_records_of_every_part_of_an_answer_count() {
    let turn = staff(&[
        sources(&["Visit"]),
        words("One."),
        sources(&["Note", "Result"]),
    ]);
    let labels: Vec<_> = turn
        .sources
        .iter()
        .map(|source| source.label.as_str())
        .collect();
    assert_eq!(labels, ["Visit", "Note", "Result"]);
}

#[test]
fn a_change_is_a_draft_for_the_staff_and_a_failure_for_a_patient() {
    let turn = staff(&[proposal(), finished("completed")]);
    assert_eq!(
        turn.drafts[0].effect,
        [("Plan".to_owned(), "Recheck in two weeks".to_owned())]
    );
    assert!(turn.drafts[0].is_from_outside);
    assert!(turn.failures.is_empty());
    let turn = patient(&[proposal(), finished("completed")]);
    assert!(turn.drafts.is_empty());
    assert_eq!(turn.failures[0].code, UNEXPECTED_DRAFT);
}

#[test]
fn only_an_answer_that_stands_by_itself_is_read_aloud() {
    let answer = [words("One. Two."), sources(&["Visit"])];
    let with = |more: &[Value]| staff(&[&answer, more].concat());
    let turn = with(&[finished("completed")]);
    assert!(turn.may_be_read_aloud());
    assert_eq!(
        turn.paragraphs("said").into_string(),
        "<div data-answer><p class=\"said\">One. Two.</p>\n\n</div>"
    );
    for (why, turn) in [
        ("it goes on", with(&[])),
        ("it was stopped", with(&[]).stopped()),
        ("it broke off", with(&[]).broken_off()),
        ("it has failed", with(&[finished("failed")])),
        (
            "a part of it has failed",
            with(&[failed("AGENT_SCOPE_DENIED"), finished("completed")]),
        ),
        (
            "something is left to a person",
            with(&[deferred(), finished("completed")]),
        ),
        (
            "something is only proposed",
            with(&[proposal(), finished("completed")]),
        ),
        (
            "it has no records",
            staff(&[words("One."), finished("completed")]),
        ),
        (
            "it has no words",
            staff(&[sources(&["Visit"]), finished("completed")]),
        ),
        (
            "it was cut before the end of a sentence",
            staff(&[words("It was"), sources(&["Visit"])]).stopped(),
        ),
        (
            "it was never asked",
            Turn::redirected(0, "Is this normal?", Reader::Patient),
        ),
    ] {
        assert!(!turn.may_be_read_aloud(), "{why}");
        assert!(
            !turn
                .paragraphs("said")
                .into_string()
                .contains("data-answer"),
            "{why}"
        );
    }
}

#[test]
fn a_question_that_is_answered_otherwise_is_over_at_once() {
    let turn = Turn::redirected(3, "Is this normal?", Reader::Patient);
    assert_eq!(
        (turn.id.as_str(), turn.outcome),
        ("assistant-turn-3", Some(Outcome::Redirected))
    );
    assert_eq!(left(&turn), ("", None));
}

#[test]
fn everything_that_is_no_answer_is_kept_as_well() {
    let turn = staff(&[
        proposal(),
        deferred(),
        failed("AGENT_SCOPE_DENIED"),
        proposal(),
        failed("AGENT_TURN_LIMIT"),
        finished("completed"),
    ]);
    assert_eq!(turn.drafts.len(), 2);
    assert_eq!(turn.deferrals[0].tool, "order.sign");
    assert_eq!(turn.deferrals[0].reason, "a person signs orders");
    let codes: Vec<_> = turn
        .failures
        .iter()
        .map(|trouble| trouble.code.as_str())
        .collect();
    assert_eq!(codes, ["AGENT_SCOPE_DENIED", "AGENT_TURN_LIMIT"]);
}
