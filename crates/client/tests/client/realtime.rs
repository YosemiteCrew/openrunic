use openrunic_client::dictation::{Failure, Report};
use openrunic_client::realtime::{COMMIT, Message, Question, Stop};

const COMMIT_AND_WAIT: Stop = Stop {
    commit: true,
    is_over: false,
};
const WAIT: Stop = Stop {
    commit: false,
    is_over: false,
};
const OVER: Stop = Stop {
    commit: false,
    is_over: true,
};

fn message(kind: &str, item: Option<&str>, text: Option<&str>) -> Message {
    Message {
        kind: kind.to_owned(),
        item: item.map(str::to_owned),
        text: text.map(str::to_owned),
    }
}

fn part(item: &str, words: &str) -> Message {
    let kind = "conversation.item.input_audio_transcription.delta";
    message(kind, Some(item), Some(words))
}

fn completed(item: &str, words: &str) -> Message {
    let kind = "conversation.item.input_audio_transcription.completed";
    message(kind, Some(item), Some(words))
}

fn started(item: &str) -> Message {
    message("input_audio_buffer.speech_started", Some(item), None)
}

fn committed(item: &str) -> Message {
    message("input_audio_buffer.committed", Some(item), None)
}

fn heard(words: &str, settled: bool) -> Report {
    Report::Heard {
        words: words.to_owned(),
        settled,
    }
}

/// A question whose service decides where speech ends, with sound flowing.
fn question() -> Question {
    let mut question = Question::new("server");
    assert_eq!(question.listening(), Report::Listening);
    question
}

#[test]
fn words_grow_part_by_part_and_settle_once() {
    let mut question = question();
    assert_eq!(
        question.read(part("one", "Which ")),
        [heard("Which ", false)]
    );
    assert_eq!(
        question.read(part("one", "patients")),
        [heard("Which patients", false)]
    );
    assert_eq!(
        question.read(completed("one", "Which patients?")),
        [heard("Which patients?", true)]
    );
    assert_eq!(question.read(completed("one", "Which patients?")), []);
    assert_eq!(question.read(part("one", "late")), []);
}

#[test]
fn stretches_of_speech_are_kept_apart() {
    let mut question = question();
    question.read(part("one", "Which "));
    assert_eq!(question.read(part("two", "And ")), [heard("And ", false)]);
    assert_eq!(
        question.read(part("one", "patients")),
        [heard("Which patients", false)]
    );
}

#[test]
fn a_message_that_makes_no_sense_changes_nothing() {
    let mut question = question();
    let kind = "conversation.item.input_audio_transcription.delta";
    for strange in [
        message("", None, None),
        message(kind, None, Some("words")),
        message(kind, Some("one"), None),
        message(
            "conversation.item.input_audio_transcription.completed",
            Some("one"),
            None,
        ),
        message(
            "conversation.item.input_audio_transcription.completed",
            None,
            Some("words"),
        ),
        message("input_audio_buffer.committed", None, None),
        message("input_audio_buffer.speech_started", None, None),
    ] {
        assert_eq!(question.read(strange.clone()), [], "{strange:?}");
    }
    assert_eq!(question.stop(), WAIT, "nothing was heard yet");
}

#[test]
fn nothing_the_service_says_by_itself_reaches_the_field() {
    let mut question = question();
    for kind in [
        "response.output_text.delta",
        "response.output_audio_transcript.delta",
        "response.function_call_arguments.delta",
        "conversation.item.added",
        "session.updated",
    ] {
        assert_eq!(
            question.read(message(kind, Some("one"), Some("Hello"))),
            [],
            "{kind}"
        );
    }
}

#[test]
fn an_error_ends_the_question() {
    for kind in [
        "conversation.item.input_audio_transcription.failed",
        "error",
    ] {
        let failed = question().read(message(kind, None, None));
        assert_eq!(failed, [Report::Failed(Failure::Failed)], "{kind}");
    }
}

#[test]
fn stop_tells_the_service_once_and_the_question_ends_when_the_words_settle() {
    let mut question = question();
    question.read(started("one"));
    question.read(part("one", "Which"));
    assert_eq!(question.stop(), COMMIT_AND_WAIT);
    assert_eq!(question.stop(), WAIT, "a second press does nothing");
    assert_eq!(question.read(committed("one")), []);
    assert_eq!(
        question.read(completed("one", "Which one?")),
        [heard("Which one?", true), Report::Ended]
    );
}

#[test]
fn stop_waits_for_every_stretch_and_not_for_the_first_that_settles() {
    let mut question = question();
    question.read(started("one"));
    question.read(committed("one"));
    question.read(started("two"));
    question.read(committed("two"));
    assert_eq!(
        question.stop(),
        WAIT,
        "the service has cut both off by itself"
    );
    assert_eq!(
        question.read(completed("one", "First.")),
        [heard("First.", true)]
    );
    assert_eq!(
        question.read(completed("two", "Second.")),
        [heard("Second.", true), Report::Ended]
    );
}

#[test]
fn the_words_can_settle_before_the_service_confirms_the_end() {
    let mut question = question();
    question.read(part("one", "Which"));
    assert_eq!(question.stop(), COMMIT_AND_WAIT);
    assert_eq!(
        question.read(completed("one", "Which one?")),
        [heard("Which one?", true)]
    );
    assert_eq!(question.read(committed("one")), [Report::Ended]);
}

#[test]
fn stop_is_the_end_when_everything_has_settled() {
    let mut question = question();
    question.read(started("one"));
    question.read(committed("one"));
    question.read(completed("one", "Which one?"));
    assert_eq!(question.stop(), OVER);
}

#[test]
fn a_short_question_the_service_has_not_mentioned_yet_is_waited_for() {
    let mut question = question();
    assert_eq!(question.stop(), WAIT);
    assert_eq!(question.read(started("one")), []);
    assert_eq!(question.read(committed("one")), []);
    assert_eq!(
        question.read(completed("one", "Who?")),
        [heard("Who?", true)]
    );
    assert_eq!(question.read(committed("two")), []);
    assert_eq!(
        question.read(completed("two", "When?")),
        [heard("When?", true)],
        "and so is the next"
    );
}

#[test]
fn before_there_was_any_sound_stop_is_the_end() {
    assert_eq!(Question::new("server").stop(), OVER);
}

#[test]
fn speech_that_was_noticed_and_not_written_down_yet_is_waited_for() {
    let mut question = question();
    question.read(started("one"));
    assert_eq!(question.stop(), COMMIT_AND_WAIT);
}

#[test]
fn a_service_that_does_not_decide_is_always_told() {
    let mut question = Question::new("manual");
    question.listening();
    assert_eq!(question.stop(), COMMIT_AND_WAIT);
    assert_eq!(question.read(committed("one")), []);
    assert_eq!(
        question.read(completed("one", "Which one?")),
        [heard("Which one?", true), Report::Ended]
    );
}

#[test]
fn the_message_that_ends_a_question_is_the_only_one_that_is_sent() {
    assert_eq!(COMMIT, r#"{"type":"input_audio_buffer.commit"}"#);
}
