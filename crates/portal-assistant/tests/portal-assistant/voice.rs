//! Speaking a question, and having an answer read aloud: where the sound and the words go, and who is told so.

use openrunic_api_assistant::path::{REALTIME_SESSIONS, TOOLS};
use openrunic_app_core::testing::{self, Server};
use serde_json::{Value, json};

use crate::support::{RECORD, answered, failed, finished, practice, says, sent, tools, words};

const LISTENS: &str = "https://listen.example.org/v1/sessions";

fn dictation() -> Value {
    json!({ "dictation": {
        "endpoint": LISTENS,
        "agreement": "the agreement of 2026-04",
        "languages": ["en-GB", "es"],
        "turnDetection": "server",
    }})
}

#[tokio::test]
async fn the_device_writes_down_what_somebody_says_unless_the_practice_has_a_service() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    let own = sent(&mut visitor, "/assistant", None).await;
    for part in [
        "data-dictate=\"#assistant-composer-question\"",
        "data-hint=\"Your device turns your speech into writing on the device itself, and nothing is sent anywhere",
        "data-no-language=\"This device cannot turn speech into writing in the language this page is in",
        "data-not-installed=\"This device could do this once its language pack for this page is installed",
        "Speak your question",
    ] {
        assert!(own.contains(part), "{part}: {own}");
    }
    assert!(!own.contains("data-service"), "{own}");

    api.answers("GET", TOOLS, &tools(dictation()));
    let service = sent(&mut visitor, "/assistant", None).await;
    for part in [
        "data-hint-service=\"The microphone button sends what you say to listen.example.org to be turned into writing, \
         under the agreement of 2026-04, and nothing is sent until you press it.",
        "data-no-language-service=\"The speech service your practice uses does not write in the language this page is in",
        &format!("data-service=\"{LISTENS}\""),
        "data-agreement=\"the agreement of 2026-04\"",
        "data-languages=\"en-GB,es\"",
        "data-mint=\"/assistant/dictation\"",
    ] {
        assert!(service.contains(part), "{part}: {service}");
    }
}

#[tokio::test]
async fn the_service_is_told_the_language_and_nothing_about_the_record() {
    let (api, server) = practice().await;
    api.answers(
        "POST",
        REALTIME_SESSIONS,
        &json!({
            "endpoint": LISTENS,
            "credential": "only once",
            "expiresAt": "2026-08-12T10:21:00Z",
            "language": "es",
            "turnDetection": "server",
            "agreement": "the agreement of 2026-04",
        }),
    );
    let mut visitor = server.signed_in("patient-portal");
    let answer = sent(&mut visitor, "/assistant/dictation", Some("language=es")).await;
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(
        answer,
        json!({ "endpoint": LISTENS, "credential": "only once" })
    );
    assert_eq!(
        api.took("POST", REALTIME_SESSIONS).json(),
        json!({ "language": "es" })
    );
}

#[tokio::test]
async fn the_microphone_and_the_voice_belong_to_the_record_of_whoever_is_there() {
    let (_, server) = practice().await;
    let page = sent(&mut server.signed_in("patient-portal"), "/assistant", None).await;
    let record = format!("data-for=\"{RECORD}\"");
    assert_eq!(page.matches(&record).count(), 2, "{page}");
}

/// Somebody has to know it before a bill is read out in a waiting room, and not after.
#[tokio::test]
async fn whoever_has_answers_read_aloud_knows_where_the_words_go() {
    let (api, server) = practice().await;
    // The program in the browser shows the switch, once it knows that there is a voice.
    let page = sent(&mut server.signed_in("patient-portal"), "/assistant", None).await;
    let switch = page.split("role=\"switch\"").nth(1).unwrap();
    let switch = switch.split('>').next().unwrap();
    assert!(!switch.contains("checked"), "{switch}");
    let own = "The device does the reading, so no words are sent anywhere for it.";
    assert!(page.contains(own), "{page}");
    let device = "data-no-language=\"This device has no voice for the language this page is in";
    assert!(page.contains(device), "{page}");

    let server = Server::with(
        testing::app(openrunic_portal_assistant::pages()),
        &[
            ("OPENRUNIC_API_INTERNAL_URL", api.address()),
            (
                "OPENRUNIC_HOSTED_VOICE_ENDPOINT",
                "https://read.example.org/v1/speech",
            ),
            (
                "OPENRUNIC_HOSTED_VOICE_AGREEMENT",
                "the agreement of 2026-05",
            ),
            ("OPENRUNIC_HOSTED_VOICE_LANGUAGES", "en-GB"),
        ],
    );
    let mut visitor = server.signed_in("patient-portal");
    // The device is not asked then, so nothing is said about it either.
    for (language, hint, cannot) in [
        (
            "en",
            "are sent to read.example.org to be spoken, under the agreement of 2026-05,",
            "The speech service your practice uses does not read the language this page is in",
        ),
        (
            "es",
            "se envían a read.example.org para leerlas en voz alta, según the agreement of 2026-05,",
            "El servicio de voz que usa su consulta no lee el idioma de esta página",
        ),
    ] {
        visitor.reads(language);
        let page = sent(&mut visitor, "/assistant", None).await;
        assert!(page.contains(hint), "{page}");
        assert!(!page.contains(own), "{page}");
        assert!(
            page.contains(&format!("data-no-language=\"{cannot}")),
            "{page}"
        );
        assert!(
            page.contains("data-service=\"https://read.example.org/v1/speech\""),
            "{page}"
        );
    }
}

/// The voice reads what is marked, so it cannot say more than the page.
#[tokio::test]
async fn only_an_answer_that_stands_by_itself_is_read_aloud_and_word_for_word() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    let mut marked = async |question: &str, events: &[Value]| {
        says(&api, events);
        let said = sent(&mut visitor, "/assistant", Some(question)).await;
        // What is only shown if somebody stops the answer, or if it breaks off, is not an answer yet.
        let pieces = said.split("<template ");
        let pieces = pieces.filter(|piece| !piece.contains("data-when="));
        let marked =
            pieces.filter_map(|piece| Some(piece.split_once("data-answer>")?.1.to_owned()));
        marked.collect::<Vec<_>>()
    };
    let whole = marked("question=When", &answered()).await;
    let answer = "<p class=\"portal-assistant__answer\">Your next appointment is a follow-up.</p>";
    assert_eq!(whole.len(), 1);
    assert!(whole[0].starts_with(answer), "{whole:?}");

    let unsourced = [words("It is on Monday."), finished("completed")];
    assert!(marked("question=When", &unsourced).await.is_empty());
    let [started, done, said, sources, end] = answered();
    let with_failure = [started, done, said, sources, failed("SOMETHING_NEW"), end];
    assert!(marked("question=When", &with_failure).await.is_empty());
    assert!(marked("question=Should+I", &answered()).await.is_empty());
}
