//! The page as somebody finds it, and what the API is asked when they have a question.

use std::collections::BTreeSet;

use openrunic_agent_tools::catalogue;
use openrunic_api_assistant::{
    path::{TOOLS, TURNS},
    turns::{LONGEST_MESSAGE, NewTurn},
};
use openrunic_api_portal::path::PATIENT;
use openrunic_app_core::testing::{Role, Visitor};
use serde_json::{Value, json};

use crate::support::{
    ANOTHER, RECORD, after, answered, asks, deferred, failed, finished, last_turn, patient, place,
    practice, problem, questions, says, sent, source, sources, step, testina, tool, tools, words,
};

const NOTICE: &str = "What this can and cannot do";

/// ADR-0006 takes everything but a clear yes for no. Then nothing says that there could have been an assistant.
#[tokio::test]
async fn where_there_is_no_assistant_there_is_no_page_for_one() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    let model = json!({ "modelId": "small-model", "endpointHost": "127.0.0.1", "remote": false });
    let unclear = [
        "<p>Something else.</p>".to_owned(),
        "{}".to_owned(),
        // Whether a question leaves the practice, and then what the assistant may look at: neither is for the page to guess.
        tools(json!({ "model": model })).to_string(),
        tools(json!({ "tools": [{ "id": 42 }] })).to_string(),
    ];
    for case in 0..11 {
        match case {
            0 => api.is_silent("GET", TOOLS),
            1..=4 => api.says_text("GET", TOOLS, 200, &unclear[case - 1]),
            _ => {
                let status = [401, 403, 404, 429, 500, 503][case - 5];
                api.says("GET", TOOLS, status, &problem(status));
            }
        }
        visitor.open("/assistant").await;
        assert_eq!(visitor.status(), 404, "{case}");
        visitor.finds_no("Your question");
        visitor.finds_no(Role::Complementary.named(NOTICE));
        visitor.does_not_see("care team");
    }
}

#[tokio::test]
async fn whoever_is_not_signed_in_any_more_signs_in_and_comes_back() {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    api.says("GET", PATIENT, 401, &problem(401));
    let to_sign_in = |visitor: &Visitor, next: &str| {
        let address = visitor.address();
        assert!(
            address.starts_with(&format!("/sign-in?next={next}")),
            "{address}"
        );
    };
    visitor.open("/assistant").await;
    to_sign_in(&visitor, "%2Fassistant");
    // It is the same where the API says nothing about an assistant to somebody it does not know.
    api.says("GET", TOOLS, 401, &problem(401));
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/assistant?about=bills").await;
    to_sign_in(&visitor, "%2Fassistant%3Fabout%3Dbills");
}

/// A question can be a long one, and nobody writes it twice because they had to sign in first.
#[tokio::test]
async fn a_question_outlives_the_session_it_was_typed_in() {
    const QUESTION: &str = "Which vaccinations are on my record, and when did I get them?";
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    api.says("GET", PATIENT, 401, &problem(401));
    asks(&api, &mut visitor, QUESTION, &answered()).await;
    visitor.sees("What you typed is still here and is not shown.");
    visitor.does_not_see(QUESTION);
    assert!(questions(&api).is_empty());
    // She signs in again in another tab.
    api.answers("GET", PATIENT, &patient());
    for (name, value) in server.signed_in("patient-portal").cookies() {
        visitor.plant(&name, &value);
    }
    visitor.press("Send it again").await;
    let turn = last_turn(&visitor);
    assert!(turn.starts_with(QUESTION), "{turn}");
    visitor.sees("Your next appointment is a follow-up.");
    let asked = questions(&api);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["message"], QUESTION);
}

#[tokio::test]
async fn whoever_types_reads_first_what_it_cannot_do_and_who_can() {
    let (_, server) = practice().await;
    let visitor = testina(&server).await;
    visitor.find(Role::Complementary.named(NOTICE)).says(
        "It looks things up in your own record and shows you where each answer came from. It cannot tell you what \
         something means, whether it matters, or what to do next. For those, message your care team. For a medical \
         emergency, call the emergency services on your local number.",
    );
    let text = visitor.text();
    let service = "Your practice uses a computer service to write these answers.";
    assert!(place(&text, NOTICE) < place(&text, service));
    assert!(place(&text, service) < place(&text, "Your question"));
    visitor.find(Role::Region.named("Assistant"));
}

#[tokio::test]
async fn whoever_types_reads_first_where_a_question_goes() {
    let (api, server) = practice().await;
    for (leaves, says) in [
        (
            true,
            "What you type here is sent out of your practice to that service. Your practice chose it and holds the \
             agreement with it.",
        ),
        (
            false,
            "What you type here stays on the practice's own computers and is not sent anywhere else.",
        ),
    ] {
        api.answers(
            "GET",
            TOOLS,
            &tools(json!({ "model": {
                "modelId": "large-model",
                "endpointHost": "models.example.org",
                "remote": true,
                "dataLeavesDeployment": leaves,
            }})),
        );
        let text = testina(&server).await.text();
        let line = format!("It is called large-model and it runs at models.example.org. {says}");
        assert!(place(&text, &line) < place(&text, "Your question"));
    }
}

#[tokio::test]
async fn the_page_says_what_the_assistant_may_look_at() {
    let (_, server) = practice().await;
    let mut visitor = testina(&server).await;
    visitor.does_not_see("Lists your own bills.");
    visitor.press("What it is allowed to look at").await;
    visitor.sees(
        "Lists one part of your own health record. Lists your own appointments. Lists your own bills.",
    );
}

/// The API has English only. These are its own sentences, so that nobody changes one there and leaves the page with half of
/// it in another language.
#[tokio::test]
async fn what_the_api_says_about_its_tools_is_in_the_language_of_the_page() {
    let ours: Vec<_> = catalogue::patient()
        .into_iter()
        .map(|tool| tool.definition)
        .collect();
    let mut listed: Vec<Value> = ours.iter().map(|it| tool(it.id, it.summary)).collect();
    // One that the page does not know yet: what it says still counts.
    listed.push(tool("results.list", "Lists your own results."));
    let (api, server) = practice().await;
    api.answers("GET", TOOLS, &tools(json!({ "tools": listed })));
    let step =
        |label: &str| json!({ "type": "step", "toolId": "any", "label": label, "state": "done" });
    let mut events: Vec<Value> = ours.iter().map(|it| step(it.activity)).collect();
    events.extend([step("Reading your results"), finished("completed")]);
    says(&api, &events);
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/assistant").await;
    visitor.press("What it is allowed to look at").await;
    let looks_for: Vec<_> = ours.iter().map(|it| it.summary).collect();
    let looks_for = looks_for.join(" ");
    visitor.sees(&format!("{looks_for} Lists your own results."));
    visitor.fill("Your question", "What is there?");
    visitor.press(Role::Button.named("Ask")).await;
    let does: Vec<_> = ours
        .iter()
        .map(|it| format!("{}, done", it.activity))
        .collect();
    let does = does.join(" ");
    visitor.sees(&format!("{does} Reading your results, done"));
    visitor.reads("es");
    visitor.open("/assistant").await;
    visitor.press("Lo que puede consultar").await;
    visitor.sees(
        "Muestra una parte de su propia historia clínica: diagnósticos, medicamentos, alergias o vacunas. Muestra sus \
         propias citas, las próximas o las que ya han pasado. Muestra sus propias facturas y lo que queda por pagar de \
         cada una. Lists your own results.",
    );
    visitor.fill("Su pregunta", "¿Qué hay?");
    visitor.press(Role::Button.named("Preguntar")).await;
    visitor.sees(
        "Leyendo su historia clínica, hecho Leyendo sus citas, hecho Leyendo sus facturas, hecho Reading your results, \
         hecho",
    );
}

/// Nobody can be asked anything before the page knows whose record it is.
#[tokio::test]
async fn a_record_that_does_not_load_leaves_nothing_to_ask_with() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    for status in [403, 500] {
        api.says("GET", PATIENT, status, &problem(status));
        visitor.open("/assistant").await;
        assert_eq!(visitor.status(), status);
        visitor.finds_no("Your question");
    }
    api.is_silent("GET", PATIENT);
    visitor.open("/assistant").await;
    visitor.finds_no("Your question");
    // Whoever tries again when it is there finds the page.
    api.answers("GET", PATIENT, &patient());
    visitor.press("Try again").await;
    visitor.find("Your question");
}

#[tokio::test]
async fn the_api_is_asked_about_the_record_of_whoever_has_signed_in() {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    asks(&api, &mut visitor, "  When is it?  ", &answered()).await;
    let asked = json!({
        "message": "When is it?",
        "chartPatientId": RECORD,
        "mode": "read",
        "turnIndex": 0,
        "disclosureShown": true,
    });
    assert_eq!(questions(&api), [asked]);
    // What a browser says about it counts for nothing.
    let body = format!("question=When&turn=1&chart={ANOTHER}");
    let answer = sent(&mut visitor, "/assistant", Some(&body)).await;
    assert!(answer.contains("Your next appointment is a follow-up."));
    assert_eq!(questions(&api)[1]["chartPatientId"], RECORD);
}

#[tokio::test]
async fn questions_and_answers_stay_on_the_page_in_their_order() {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    visitor.sees("Ask about something already written down, such as when your next appointment is");
    asks(&api, &mut visitor, "When is it?", &answered()).await;
    visitor.does_not_see("Ask about something already written down");
    let paid = [
        words("Nothing is left to pay."),
        sources(&[source("Bill", "Visit of 4 August 2026")]),
        finished("completed"),
    ];
    asks(&api, &mut visitor, "What do I owe?", &paid).await;
    let text = visitor.text();
    let first = place(&text, "You asked: When is it?");
    let second = place(&text, "You asked: What do I owe?");
    assert!(first < place(&text, "Your next appointment is a follow-up."));
    assert!(place(&text, "Your next appointment is a follow-up.") < second);
    assert!(second < place(&text, "Nothing is left to pay."));
    let numbers: Vec<_> = questions(&api)
        .iter()
        .map(|asked| asked["turnIndex"].clone())
        .collect();
    assert_eq!(numbers, [json!(0), json!(1)]);
}

#[tokio::test]
async fn the_page_works_without_the_program() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/assistant").await;
    asks(&api, &mut visitor, "When is it?", &answered()).await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("You asked: When is it?");
    visitor
        .sees("Your next appointment is a follow-up. Where this came from Appointment: Follow-up");
    visitor.find(Role::Complementary.named(NOTICE));
    // On a phone the answer is below the window, so the browser is told to begin there.
    assert_eq!(visitor.address(), "/assistant#assistant-turns");
    asks(&api, &mut visitor, "And then?", &answered()).await;
    visitor.sees("You asked: And then?");
    assert_eq!(questions(&api)[1]["turnIndex"], 1);
}

#[tokio::test]
async fn nobody_is_asked_nothing() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/assistant").await;
    visitor.fill("Your question", " \n ");
    visitor.press(Role::Button.named("Ask")).await;
    assert_eq!(visitor.address(), "/assistant#assistant-turns");
    visitor.does_not_see("You asked:");
    assert!(questions(&api).is_empty());
}

#[tokio::test]
async fn the_field_is_empty_and_can_be_used_while_an_answer_arrives() {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    // Whoever writes to a doctor writes in lines, and Enter begins one.
    let page = sent(&mut visitor, "/assistant", None).await;
    let field = page.split("<textarea").nth(1).unwrap();
    let field = field.split('>').next().unwrap();
    assert!(!field.contains("enter"), "{field}");
    // There is nothing to stop yet. The program shows this button as long as an answer arrives.
    let (before, stop) = page.split_once(" data-stop").unwrap();
    let begins = before.rfind("<button").unwrap();
    let stop = stop.split("</button>").next().unwrap();
    let stop = format!("{}{stop}", &before[begins..]);
    assert!(stop.contains(" hidden"), "{stop}");
    assert!(stop.ends_with("Stop"), "{stop}");

    asks(&api, &mut visitor, "When is it?", &answered()).await;
    let field = visitor.find("Your question");
    assert_eq!(field.value(), "");
    assert!(!field.is_disabled());
    // Nothing that arrives touches the form, so whoever writes the next question meanwhile is not disturbed.
    let said = sent(&mut visitor, "/assistant", Some("question=When")).await;
    let places: BTreeSet<_> = said
        .split("data-into=\"#assistant-")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let conversation = ["intro", "next", "said", "turn-0", "turns"];
    assert!(places.into_iter().eq(conversation), "{said}");
}

/// The API refuses a longer one, and whoever has written it would only be told that there is no answer. A browser counts
/// some signs twice and the API counts each of them once, so whatever the field takes the API takes as well.
#[tokio::test]
async fn a_question_can_be_as_long_as_the_api_takes_it() {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    let field = visitor.find("Your question");
    let most = LONGEST_MESSAGE.to_string();
    assert_eq!(field.attribute("maxlength"), Some(&*most));
    let longest = [
        "a".repeat(LONGEST_MESSAGE),
        "\u{1f600}".repeat(LONGEST_MESSAGE / 2),
    ];
    for question in &longest {
        asks(&api, &mut visitor, question, &answered()).await;
    }
    let asked: Vec<NewTurn> = questions(&api)
        .into_iter()
        .map(|question| openrunic_schema::read(question).unwrap())
        .collect();
    assert!(asked.iter().map(|asked| &asked.message).eq(&longest));
}

#[tokio::test]
async fn an_api_that_has_gone_away_takes_no_conversation_with_it() {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    asks(&api, &mut visitor, "When is it?", &answered()).await;
    // Perhaps nothing else answers either, so it does not say that the rest still works.
    let away = "The assistant could not be reached. Your appointments, messages, forms and bills do not depend on it. \
                Try again in a moment. Ask your care team.";
    for case in 0..3 {
        // The question that is asked, or already what the page wants to know for it.
        match case {
            0 => api.says("POST", TURNS, 503, &problem(503)),
            1 => api.is_silent("GET", PATIENT),
            _ => api.says("GET", TOOLS, 404, &problem(404)),
        }
        let question = format!("What about number {case}?");
        visitor.fill("Your question", &question);
        visitor.press(Role::Button.named("Ask")).await;
        visitor.sees("Your next appointment is a follow-up.");
        visitor.sees(&format!("You asked: {question} {away}"));
        visitor.sees("No answer came back.");
        // Whoever wants to can ask again.
        visitor.find("Your question");
    }
    // Without the program the page is a new one and says the same. Nobody can ask here where the next question would go.
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/assistant").await;
    api.is_silent("GET", TOOLS);
    asks(&api, &mut visitor, "When is it?", &answered()).await;
    assert_eq!(visitor.status(), 200);
    visitor.sees(&format!("You asked: When is it? {away}"));
    visitor.finds_no("Your question");
    assert!(questions(&api).is_empty());
}

/// An offer on another page leads here with the question that somebody has there.
#[tokio::test]
async fn an_offer_puts_its_question_into_the_field_and_asks_nothing() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    let visits = "When is my next appointment, and what is it for?";
    let bills = "What is left to pay?";
    for (address, question) in [
        ("/assistant?about=visits", visits),
        ("/assistant?about=bills", bills),
        ("/assistant?about=bills&about=visits", bills),
        ("/assistant?about=everything", ""),
        ("/assistant?about=", ""),
        ("/assistant", ""),
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.find("Your question").value(), question, "{address}");
    }
    assert!(questions(&api).is_empty());
    // It can be changed, and is then asked like every other one.
    visitor.open("/assistant?about=visits").await;
    asks(
        &api,
        &mut visitor,
        "When is the one after that?",
        &answered(),
    )
    .await;
    assert_eq!(questions(&api)[0]["message"], "When is the one after that?");
    // An assistant that cannot look for the answer is not offered the question.
    let some = json!({ "tools": [tool("bills.list", "Lists your own bills.")] });
    api.answers("GET", TOOLS, &tools(some));
    for (address, question) in [
        ("/assistant?about=visits", ""),
        ("/assistant?about=bills", bills),
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.find("Your question").value(), question, "{address}");
    }
}

/// Everything that can stand on this page, with the question before it.
async fn every_state() -> Vec<(String, Visitor)> {
    let [_, _, said, records, end] = answered();
    let mut states = Vec::new();
    for (name, events) in [
        ("answered", answered().to_vec()),
        ("without its records", vec![said.clone(), end.clone()]),
        ("nothing", vec![end.clone()]),
        ("broken off", vec![step("active"), said.clone()]),
        (
            "deferred",
            vec![deferred("it would need more than it may"), end.clone()],
        ),
        (
            "failed",
            vec![
                said,
                records,
                failed("AGENT_TOOL_FAILED"),
                finished("failed"),
            ],
        ),
    ] {
        states.push((name.to_owned(), after(&events).await));
    }
    let (_, server) = practice().await;
    states.push(("nobody has asked".to_owned(), testina(&server).await));
    let mut visitor = testina(&server).await;
    visitor.fill("Your question", "Should I come in?");
    visitor.press(Role::Button.named("Ask")).await;
    states.push(("for a person".to_owned(), visitor));
    states
}

#[tokio::test]
async fn the_way_to_a_person_is_on_the_page_whatever_has_happened() {
    for (state, visitor) in every_state().await {
        let notice = visitor.find(Role::Complementary.named(NOTICE));
        let links = notice.all(Role::Link);
        assert_eq!(links.len(), 1, "{state}");
        assert_eq!(links[0].name(), "message your care team");
        assert_eq!(links[0].attribute("href"), Some("/messages"));
        notice.says("For a medical emergency, call the emergency services on your local number.");
    }
}

/// On a phone the notice is out of sight while somebody types. A screen reader says this with the name of the field.
#[tokio::test]
async fn whoever_types_has_what_to_do_in_an_emergency_at_the_field() {
    let (_, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    for (language, field, emergency) in [
        (
            "en",
            "Your question",
            "For a medical emergency, call the emergency services on your local number.",
        ),
        (
            "es",
            "Su pregunta",
            "Si se trata de una urgencia médica, llame a los servicios de emergencia de su zona.",
        ),
    ] {
        visitor.reads(language);
        visitor.open("/assistant").await;
        assert_eq!(visitor.find(field).description(), emergency);
    }
}

/// Somebody reads this who is worried, and on a phone. The practice has its own words for many things, and some that would
/// sound here as if somebody had looked at them.
#[tokio::test]
async fn the_page_is_in_short_sentences_and_plain_words() {
    let not_here = [
        "diagnose",
        "diagnosis",
        "triage",
        "acuity",
        "urgency",
        "urgent",
        "advice",
        "recommend",
        "severity",
        "mrn",
        "dob",
        "prn",
        "icd",
        "cpt",
        "snomed",
        "loinc",
        "cvx",
        "rxnorm",
        "ehr",
        "emr",
        "phi",
        "fhir",
    ];
    for (state, visitor) in every_state().await {
        // What stands in a line of its own is not the beginning of the sentence below it.
        let text = [NOTICE, "What it is allowed to look at", "Your question"]
            .iter()
            .fold(visitor.text(), |text, line| text.replace(line, "."))
            .to_lowercase();
        for sentence in text.split(['.', '?', '!']) {
            let words = sentence.split_whitespace().count();
            assert!(words <= 25, "{state}, {words} words: {sentence}");
        }
        for word in text.split(|letter: char| !letter.is_alphanumeric()) {
            assert!(!not_here.contains(&word), "{state}: {word}");
        }
    }
}

#[tokio::test]
async fn the_page_is_in_the_language_of_whoever_reads_it() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    visitor.takes_pieces();
    visitor.reads("es");
    visitor.open("/assistant").await;
    visitor.find(Role::Heading.named("Asistente"));
    assert!(visitor.tab().starts_with("Asistente"));
    let notice = visitor.find(Role::Complementary.named("Lo que puede y lo que no puede hacer"));
    notice.says(
        "No puede decirle qué significa algo, si es importante ni qué hacer a continuación. Para eso, escriba a su \
         equipo asistencial. Si se trata de una urgencia médica, llame a los servicios de emergencia de su zona.",
    );
    visitor.sees("Se llama small-model y funciona en 127.0.0.1. Lo que escriba aquí se queda en los ordenadores");
    let records = sources(&[
        source("Appointment", "Follow-up"),
        source("Medicine", "Salbutamol"),
        source("Bill", "Visit of 4 August 2026"),
    ]);
    let answer = [words("Esto es lo que hay."), records, finished("completed")];
    for (events, shown) in [
        (
            &answer[..],
            "Esto es lo que hay. De dónde sale esto Cita: Follow-up - verlo en sus citas Medicamento: Salbutamol - verlo \
             en su historia clínica Factura: Visit of 4 August 2026 - verlo en sus facturas",
        ),
        (
            &[failed("AGENT_TOOL_FAILED"), finished("failed")],
            "Su historia clínica no se ha podido leer ahora mismo. Vuelva a intentarlo en un momento. Pregunte a su \
             equipo asistencial.",
        ),
        (
            &[failed("SOMETHING_NEW"), finished("failed")],
            "Eso no ha funcionado. No ha cambiado nada en su historia clínica y el resto del portal está bien. Pregunte \
             a su equipo asistencial.",
        ),
        (
            &[],
            "No se ha podido contactar con el asistente. Sus citas, sus mensajes, sus formularios y sus facturas no \
             dependen de él.",
        ),
    ] {
        says(&api, events);
        visitor.fill("Su pregunta", "¿Qué hay?");
        visitor.press(Role::Button.named("Preguntar")).await;
        visitor.sees(&format!("Usted preguntó: ¿Qué hay? {shown}"));
    }
    let pain = "Me duele el pecho. ¿Qué hago?";
    visitor.fill("Su pregunta", pain);
    visitor.press(Role::Button.named("Preguntar")).await;
    visitor.sees(&format!(
        "Usted preguntó: {pain} Esto es para una persona, no para esta página. Puede consultar cosas en su historia \
         clínica; no puede decirle qué significa algo, si es importante ni qué hacer. Pregunte a su equipo \
         asistencial. Ven la misma historia clínica y pueden responder a preguntas que esta página no puede. Escriba a \
         su equipo asistencial. Las respuestas pueden tardar unos días laborables. Si necesita ayuda ahora, llame a \
         la consulta. Si se trata de una urgencia médica, llame a los servicios de emergencia de su zona."
    ));
    visitor.open("/assistant?about=bills").await;
    assert_eq!(
        visitor.find("Su pregunta").value(),
        "¿Qué me queda por pagar?"
    );
}
