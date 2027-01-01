use openrunic_client::reading_aloud::{Answer, Ending, Reading, Voice};

fn answer(id: &str) -> Answer {
    Answer {
        id: id.to_owned(),
        text: format!("The words of {id}."),
    }
}

fn offer(reading: &mut Reading, id: &str) {
    reading.offer(id, || answer(id).text);
}

/// The switch is on and the answer `one` is being read.
fn reading() -> Reading {
    let mut reading = Reading::default();
    reading.switch(true);
    offer(&mut reading, "one");
    assert_eq!(reading.speaking(), Some(&answer("one")));
    reading
}

#[test]
fn it_begins_off_and_an_answer_is_not_read_then() {
    let mut reading = Reading::default();
    assert!(!reading.is_on());
    offer(&mut reading, "one");
    assert_eq!(reading.speaking(), None);
}

#[test]
fn the_words_of_an_answer_that_is_not_read_are_never_asked_for() {
    let mut reading = Reading::default();
    reading.offer("one", || unreachable!());
    reading.switch(true);
    reading.offer("one", || unreachable!());
    assert_eq!(reading.speaking(), None);
}

#[test]
fn turning_it_on_does_not_read_the_conversation_so_far() {
    let mut reading = Reading::default();
    offer(&mut reading, "one");
    reading.switch(true);
    offer(&mut reading, "one");
    assert_eq!(reading.speaking(), None);
    offer(&mut reading, "two");
    assert_eq!(reading.speaking(), Some(&answer("two")));
}

#[test]
fn what_is_read_is_what_is_on_the_screen() {
    let mut reading = reading();
    assert_eq!(reading.speaking().unwrap().text, "The words of one.");
    assert_eq!(reading.says(Some("one")), Some("data-reading"));
    reading.offer("one", || "Other words.".to_owned());
    assert_eq!(
        reading.speaking().unwrap().text,
        "The words of one.",
        "each one only once"
    );
}

#[test]
fn an_answer_that_was_read_to_the_end_has_nothing_more_to_say() {
    let mut reading = reading();
    reading.ended("one", Ending::Heard);
    assert_eq!(reading.speaking(), None);
    assert_eq!(reading.says(Some("one")), None);
    assert!(reading.is_on());
}

#[test]
fn an_answer_that_was_stopped_was_not_heard_whatever_the_voice_says_next() {
    let mut reading = reading();
    reading.interrupt();
    assert_eq!(reading.says(Some("one")), Some("data-interrupted"));
    reading.ended("one", Ending::Heard);
    assert_eq!(reading.says(Some("one")), Some("data-interrupted"));
    reading.ended("one", Ending::Failed);
    assert_eq!(reading.says(Some("one")), Some("data-interrupted"));
    assert!(reading.is_on(), "the next answer is read again");
}

#[test]
fn the_end_of_an_answer_that_was_replaced_does_not_end_the_next_one() {
    let mut reading = reading();
    offer(&mut reading, "two");
    reading.ended("one", Ending::Heard);
    assert_eq!(reading.speaking(), Some(&answer("two")));
}

#[test]
fn a_voice_that_could_not_speak_says_so() {
    let mut reading = reading();
    reading.ended("one", Ending::Failed);
    assert_eq!(reading.says(Some("one")), Some("data-failed"));
}

#[test]
fn turning_it_off_in_the_middle_of_an_answer_cuts_it_off() {
    let mut reading = reading();
    reading.switch(false);
    assert!(!reading.is_on());
    assert_eq!(reading.speaking(), None);
    assert_eq!(reading.says(Some("one")), Some("data-interrupted"));
}

#[test]
fn a_failure_stays_on_the_screen_when_the_switch_is_turned() {
    let mut reading = reading();
    reading.ended("one", Ending::Failed);
    reading.switch(false);
    assert_eq!(reading.says(Some("one")), Some("data-failed"));
    reading.switch(true);
    assert_eq!(reading.says(Some("one")), Some("data-failed"));
    reading.interrupt();
    assert_eq!(
        reading.says(Some("one")),
        Some("data-failed"),
        "there was nothing to stop"
    );
}

#[test]
fn the_next_answer_takes_the_end_of_the_last_one_away() {
    let mut reading = reading();
    reading.interrupt();
    offer(&mut reading, "two");
    reading.ended("two", Ending::Heard);
    assert_eq!(reading.says(Some("one")), None);
    assert_eq!(reading.says(Some("two")), None);
}

#[test]
fn how_an_answer_ended_is_only_said_while_it_is_the_last_one_on_the_screen() {
    let mut reading = reading();
    reading.interrupt();
    assert_eq!(reading.says(Some("one")), Some("data-interrupted"));
    assert_eq!(reading.says(Some("two")), None);
    assert_eq!(reading.says(None), None);
}

#[test]
fn another_record_takes_everything_the_wish_to_be_read_to_as_well() {
    let mut reading = reading();
    reading.revoke();
    assert!(!reading.is_on());
    assert_eq!(reading.speaking(), None);
    assert_eq!(reading.says(Some("one")), None);
    reading.switch(true);
    offer(&mut reading, "one");
    assert_eq!(
        reading.speaking(),
        Some(&answer("one")),
        "it is another conversation"
    );
}

#[test]
fn a_voice_that_goes_away_turns_the_switch_off() {
    let mut reading = reading();
    reading.silence(Voice::Ready);
    assert_eq!(reading.speaking(), Some(&answer("one")));
    reading.silence(Voice::NoVoice);
    assert!(!reading.is_on());
    assert_eq!(reading.speaking(), None);
    assert_eq!(reading.says(Some("one")), Some("data-interrupted"));
}

#[test]
fn a_failure_is_not_wiped_off_the_screen_by_the_voice_that_failed() {
    for voice in [Voice::NoVoice, Voice::NotThisLanguage] {
        let mut reading = reading();
        reading.ended("one", Ending::Failed);
        reading.silence(voice);
        assert_eq!(reading.says(Some("one")), Some("data-failed"));
    }
}

#[test]
fn where_the_control_is_not_shown_there_is_nothing_to_remember() {
    let mut reading = reading();
    reading.ended("one", Ending::Failed);
    reading.silence(Voice::Missing);
    assert!(!reading.is_on());
    assert_eq!(reading.says(Some("one")), None);
}

#[test]
fn a_device_without_speech_is_told_from_one_without_voices() {
    assert_eq!(Voice::of(None, "en"), Voice::Missing);
    assert_eq!(Voice::of(Some(&[]), "en"), Voice::NoVoice);
}

#[test]
fn a_page_is_not_read_by_a_voice_for_another_language() {
    let voices = ["es-MX".to_owned(), "DE-de".to_owned()];
    assert_eq!(Voice::of(Some(&voices), "en-GB"), Voice::NotThisLanguage);
    assert_eq!(Voice::of(Some(&voices), "es-ES"), Voice::Ready);
    assert_eq!(Voice::of(Some(&voices), "de"), Voice::Ready);
}

#[test]
fn the_note_says_why_the_switch_cannot_be_used() {
    assert_eq!(Voice::NoVoice.note(), Some("data-no-voice"));
    assert_eq!(Voice::NotThisLanguage.note(), Some("data-no-language"));
    assert_eq!(Voice::Ready.note(), None);
    assert_eq!(Voice::Missing.note(), None);
}
