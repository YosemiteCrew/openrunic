//! Speaking a question, and having an answer read aloud: where the sound and the words go, and who is told so.

use openrunic_api_assistant::path::{REALTIME_SESSIONS, TOOLS};
use openrunic_app_core::testing::{self, Role, Server};
use serde_json::{Value, json};

use crate::support::{CHART, beside_a_page, practice, sent, tools};

const LISTENS: &str = "https://listen.example.org/v1/sessions";

fn dictation() -> Value {
    json!({ "dictation": {
        "endpoint": LISTENS,
        "agreement": "BAA-2026-04",
        "languages": ["en-GB", "es"],
        "turnDetection": "server",
    }})
}

#[tokio::test]
async fn the_device_writes_down_what_somebody_says_unless_the_practice_has_a_service() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    let own = sent(&mut visitor, "/assistant/open", Some("")).await;
    assert!(
        own.contains("data-hint=\"Your device turns your speech into writing"),
        "{own}"
    );
    assert!(!own.contains("data-service"), "{own}");
    api.answers("GET", TOOLS, &tools(dictation()));
    let service = sent(&mut visitor, "/assistant/open", Some("")).await;
    for part in [
        "The microphone button sends what you say to listen.example.org to be turned into writing, under BAA-2026-04",
        &format!("data-service=\"{LISTENS}\""),
        "data-agreement=\"BAA-2026-04\"",
        "data-mint=\"/assistant/dictation\"",
    ] {
        assert!(service.contains(part), "{part}: {service}");
    }
}

#[tokio::test]
async fn a_page_may_only_talk_to_a_service_that_the_practice_has() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    let mut may_talk_to = async || {
        visitor.open("/day").await;
        visitor
            .header("content-security-policy")
            .unwrap_or_default()
            .to_owned()
    };
    assert!(!may_talk_to().await.contains("listen.example.org"));
    api.answers("GET", TOOLS, &tools(dictation()));
    assert!(may_talk_to().await.contains("https://listen.example.org"));
}

#[tokio::test]
async fn the_microphone_and_the_voice_belong_to_the_chart_that_is_open() {
    let (_, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    for (body, record) in [(format!("chart={CHART}"), CHART), (String::new(), "")] {
        let panel = sent(&mut visitor, "/assistant/open", Some(&body)).await;
        assert_eq!(
            panel.matches(&format!("data-for=\"{record}\"")).count(),
            2,
            "{panel}"
        );
    }
}

#[tokio::test]
async fn the_service_is_opened_for_a_language_and_told_nothing_about_a_chart() {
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
            "agreement": "BAA-2026-04",
        }),
    );
    let mut visitor = server.signed_in("clinician");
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
async fn whoever_has_answers_read_aloud_knows_where_the_words_go() {
    let (api, server) = practice().await;
    // The program in the browser shows the switch, once it knows that there is a voice.
    let page = sent(&mut server.signed_in("clinician"), "/assistant", None).await;
    let switch = page.split("role=\"switch\"").nth(1).unwrap();
    let switch = switch.split('>').next().unwrap();
    assert!(!switch.contains("checked"), "{switch}");
    assert!(
        page.contains("no record text is sent anywhere for it"),
        "{page}"
    );
    let server = Server::with(
        openrunic_app_core::App {
            pages: openrunic_web_assistant::pages(),
            ..testing::app(axum::Router::new())
        },
        &[
            ("OPENRUNIC_API_INTERNAL_URL", api.address()),
            (
                "OPENRUNIC_HOSTED_VOICE_ENDPOINT",
                "https://read.example.org/v1/speech",
            ),
            ("OPENRUNIC_HOSTED_VOICE_AGREEMENT", "BAA-2026-05"),
            ("OPENRUNIC_HOSTED_VOICE_LANGUAGES", "en-GB"),
        ],
    );
    let page = sent(&mut server.signed_in("clinician"), "/assistant", None).await;
    let hint = "are sent to read.example.org to be spoken, under BAA-2026-05";
    assert!(page.contains(hint), "{page}");
    assert!(!page.contains("no record text is sent"), "{page}");
}

#[tokio::test]
async fn only_a_whole_answer_with_its_records_can_be_read_aloud() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    crate::support::asks(&api, &mut visitor, "Why?", &crate::support::answered()).await;
    let answered = visitor.find(Role::Complementary.named("Assistant")).text();
    assert!(answered.contains("The knee was swollen."));
    crate::support::says(&api, &crate::support::answered());
    let said = sent(&mut visitor, "/assistant", Some("question=Why")).await;
    // It is marked in the turn that is over, and in nothing that was on the page before.
    let shown = said
        .split("<template ")
        .filter(|piece| !piece.contains("data-when="));
    let marked = shown.filter(|piece| piece.contains("data-answer"));
    assert_eq!(marked.count(), 1, "{said}");
    let marked = said.split("data-answer").nth(1).unwrap();
    assert!(
        marked.starts_with("><p class=\"or-body or-assistant__answer\">The knee was swollen.</p>"),
        "{marked}"
    );
}
