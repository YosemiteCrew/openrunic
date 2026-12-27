use openrunic_client::dictation::{Dictation, Failure, Hearing, Report, add, note};

const FAILURES: [(Failure, &str); 5] = [
    (Failure::Denied, "data-denied"),
    (Failure::NoSpeech, "data-no-speech"),
    (Failure::NoAudio, "data-no-audio"),
    (Failure::OffDevice, "data-off-device"),
    (Failure::Failed, "data-failed"),
];

fn heard(words: &str, settled: bool) -> Report {
    Report::Heard {
        words: words.to_owned(),
        settled,
    }
}

fn listening() -> (Dictation, u32) {
    let mut dictation = Dictation::default();
    let session = dictation.ask().unwrap();
    dictation.report(session, Report::Listening);
    (dictation, session)
}

#[test]
fn it_begins_closed_with_nothing_to_say() {
    let dictation = Dictation::default();
    assert!(!dictation.is_open());
    assert_eq!(dictation.says(), None);
    assert_eq!(dictation.heard(), "");
}

#[test]
fn only_a_press_opens_it_and_a_second_press_is_no_second_microphone() {
    let mut dictation = Dictation::default();
    assert!(dictation.ask().is_some());
    assert!(dictation.is_open());
    assert_eq!(dictation.ask(), None);
}

#[test]
fn it_says_that_it_listens_when_there_is_sound_and_not_when_it_was_pressed() {
    let mut dictation = Dictation::default();
    let session = dictation.ask().unwrap();
    assert_eq!(dictation.says(), Some("data-starting"));
    dictation.report(session, Report::Listening);
    assert_eq!(dictation.says(), Some("data-listening"));
}

#[test]
fn words_are_shown_while_they_arrive_and_go_into_the_field_once_they_are_settled() {
    let (mut dictation, session) = listening();
    assert_eq!(
        dictation.report(session, heard("which patients", false)),
        None
    );
    assert_eq!(dictation.heard(), "which patients");
    let settled = dictation.report(session, heard("Which patients are waiting?", true));
    assert_eq!(settled.as_deref(), Some("Which patients are waiting?"));
    assert_eq!(dictation.heard(), "");
    assert!(dictation.is_open(), "the next sentence can still come");
}

#[test]
fn words_that_are_not_settled_go_with_the_session() {
    let (mut dictation, session) = listening();
    dictation.report(session, heard("which", false));
    dictation.report(session, Report::Ended);
    assert!(!dictation.is_open());
    assert_eq!(dictation.heard(), "");
    assert_eq!(dictation.says(), None);
}

#[test]
fn it_says_why_nothing_was_heard() {
    for (failure, sentence) in FAILURES {
        let (mut dictation, session) = listening();
        dictation.report(session, Report::Failed(failure));
        assert!(!dictation.is_open());
        assert_eq!(dictation.says(), Some(sentence));
    }
}

#[test]
fn the_next_question_takes_the_last_failure_away() {
    let (mut dictation, session) = listening();
    dictation.report(session, Report::Failed(Failure::NoSpeech));
    dictation.ask();
    assert_eq!(dictation.says(), Some("data-starting"));
}

#[test]
fn another_record_closes_it_and_forgets_how_it_ended() {
    let (mut dictation, session) = listening();
    dictation.report(session, heard("which", false));
    dictation.revoke();
    assert!(!dictation.is_open());
    assert_eq!((dictation.heard(), dictation.says()), ("", None));

    let session = dictation.ask().unwrap();
    dictation.report(session, Report::Failed(Failure::Denied));
    dictation.revoke();
    assert_eq!(dictation.says(), None);
}

#[test]
fn nothing_that_arrives_after_the_end_counts() {
    let late = || {
        [
            Report::Listening,
            heard("hello", false),
            heard("hello", true),
            Report::Ended,
        ]
    };
    for report in late() {
        let (mut dictation, session) = listening();
        dictation.revoke();
        assert_eq!(
            dictation.report(session, report.clone()),
            None,
            "{report:?}"
        );
        assert!(!dictation.is_open());
        assert_eq!((dictation.heard(), dictation.says()), ("", None));
    }
}

#[test]
fn a_report_about_an_earlier_session_does_not_reach_the_open_one() {
    let (mut dictation, first) = listening();
    dictation.revoke();
    let second = dictation.ask().unwrap();
    assert_ne!(first, second);
    dictation.report(first, Report::Listening);
    assert_eq!(
        dictation.report(first, heard("for the other record", true)),
        None
    );
    dictation.report(first, heard("for the other", false));
    dictation.report(first, Report::Failed(Failure::Failed));
    dictation.report(first, Report::Ended);
    assert!(dictation.is_open());
    assert_eq!(
        (dictation.heard(), dictation.says()),
        ("", Some("data-starting"))
    );
}

#[test]
fn the_device_can_do_a_language_only_when_the_browser_says_so() {
    assert_eq!(Hearing::on_the_device("available"), Hearing::Ready);
    assert_eq!(
        Hearing::on_the_device("unavailable"),
        Hearing::NotThisLanguage
    );
    for unknown in ["", "yes", "Available", "readily"] {
        assert_eq!(
            Hearing::on_the_device(unknown),
            Hearing::NotThisLanguage,
            "{unknown}"
        );
    }
}

#[test]
fn a_language_that_could_be_installed_is_told_from_one_that_does_not_exist() {
    for answer in ["downloadable", "downloading"] {
        assert_eq!(Hearing::on_the_device(answer), Hearing::NotInstalled);
    }
}

#[test]
fn the_errors_of_the_browser_become_sentences_somebody_understands() {
    for (name, failure) in [
        ("not-allowed", Failure::Denied),
        ("service-not-allowed", Failure::Denied),
        ("no-speech", Failure::NoSpeech),
        ("audio-capture", Failure::NoAudio),
        ("language-not-supported", Failure::OffDevice),
        ("network", Failure::OffDevice),
        ("bad-grammar", Failure::Failed),
        ("something-new", Failure::Failed),
    ] {
        assert_eq!(Failure::of_recognition(name), Some(failure), "{name}");
    }
}

#[test]
fn a_session_that_was_called_off_has_not_failed() {
    assert_eq!(Failure::of_recognition("aborted"), None);
}

#[test]
fn a_microphone_that_is_refused_or_missing_is_told_apart() {
    for (name, failure) in [
        ("NotAllowedError", Failure::Denied),
        ("SecurityError", Failure::Denied),
        ("NotFoundError", Failure::NoAudio),
        ("NotReadableError", Failure::NoAudio),
        ("OverconstrainedError", Failure::NoAudio),
        ("TypeError", Failure::Failed),
        ("", Failure::Failed),
    ] {
        assert_eq!(Failure::of_microphone(name), failure, "{name}");
    }
}

#[test]
fn the_note_says_what_happens_to_the_sound_or_why_there_is_none() {
    assert_eq!(note(Hearing::Ready, false), Some("data-hint"));
    assert_eq!(note(Hearing::Ready, true), Some("data-hint-service"));
    assert_eq!(
        note(Hearing::NotThisLanguage, false),
        Some("data-no-language")
    );
    assert_eq!(
        note(Hearing::NotThisLanguage, true),
        Some("data-no-language-service")
    );
    assert_eq!(
        note(Hearing::NotInstalled, false),
        Some("data-not-installed")
    );
    assert_eq!(note(Hearing::Missing, false), None);
    assert_eq!(note(Hearing::Missing, true), None);
}

#[test]
fn what_is_said_is_added_to_what_is_typed() {
    assert_eq!(
        add("Which patients", "are waiting?", None),
        "Which patients are waiting?"
    );
}

#[test]
fn there_is_one_space_between_them_however_they_are_written() {
    assert_eq!(
        add("Which patients \n", "  are waiting? ", None),
        "Which patients are waiting?"
    );
    assert_eq!(add("Which\u{feff}", "\u{a0}one", None), "Which one");
}

#[test]
fn an_empty_field_gets_the_words_alone() {
    assert_eq!(add("", "Which patients?", None), "Which patients?");
    assert_eq!(add("  \n", "Which patients?", None), "Which patients?");
}

#[test]
fn nothing_said_changes_nothing() {
    assert_eq!(add("Which patients ", "", None), "Which patients ");
    assert_eq!(add("Which patients ", " \n", None), "Which patients ");
}

#[test]
fn it_stops_at_what_the_field_takes() {
    assert_eq!(add("ab", "cdef", Some(5)), "ab cd");
    assert_eq!(
        add("ab", "🩺", Some(4)),
        "ab ",
        "half a character is left out"
    );
}
