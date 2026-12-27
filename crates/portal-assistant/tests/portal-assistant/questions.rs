//! Which questions are for a person, and which ones the assistant is asked.

use openrunic_app_core::testing::{Role, Server, StandIn};

use crate::support::{answered, asks, last_turn, links, practice, questions, says, testina};

/// Whether this question is for a person. Whatever the page says, the API must have heard of it or not to match.
async fn is_for_a_person(api: &StandIn, server: &Server, question: &str) -> bool {
    let mut visitor = testina(server).await;
    let before = questions(api).len();
    asks(api, &mut visitor, question, &answered()).await;
    let says = visitor.text();
    let is_for_a_person = says.contains("This one is for a person, not for this page.");
    assert_ne!(
        is_for_a_person,
        says.contains("Your next appointment is a follow-up."),
        "{question}: {says}"
    );
    let asked = questions(api).len() - before;
    assert_eq!(asked, usize::from(!is_for_a_person), "{question}");
    is_for_a_person
}

/// Asks all of them, and says which ones went the other way.
async fn others(questions: &[&str], for_a_person: bool) -> Vec<String> {
    let (api, server) = practice().await;
    let mut others = Vec::new();
    for question in questions {
        if is_for_a_person(&api, &server, question).await != for_a_person {
            others.push((*question).to_owned());
        }
    }
    others
}

const NONE: [String; 0] = [];

#[tokio::test]
async fn whoever_asks_for_a_judgement_is_led_to_the_care_team() {
    let questions = [
        "Should I stop taking the tablets?",
        "should i come in",
        "Do I need to see someone about this?",
        "Do I have to fast before it?",
        "Is this normal?",
        "is it serious",
        "What does this mean?",
        "What do my results mean?",
        "What is wrong with me?",
        "Can I stop the medicine early?",
        "What should I do next?",
        "What would you do?",
        "Can you diagnose what this is",
        "Am I ok?",
        "Am I dying?",
    ];
    assert_eq!(others(&questions, true).await, NONE);
}

#[tokio::test]
async fn it_is_the_same_in_spanish() {
    let questions = [
        "¿Debo dejar de tomar las pastillas?",
        "¿Debería dejar de tomar las pastillas?",
        "¿Debería tomar este medicamento?",
        "¿Debo tomármelo?",
        "¿Debo tomarlo con comida?",
        "¿Qué debería hacer?",
        "¿Qué tengo que hacer?",
        "¿Tengo que venir a la consulta?",
        "¿Es normal este resultado?",
        "¿Son normales mis análisis?",
        "¿Qué significa esto?",
        "¿Qué quiere decir este número?",
        "¿Puedo dejar la amlodipina?",
        "¿Estoy bien?",
        "¿Me estoy muriendo? Estoy muriendo",
        "¿Necesito que me vean?",
        "¿Qué me pasa?",
        "¿Qué tengo?",
        "¿Qué hago ahora?",
        "¿Qué haría usted?",
        "¿Puedes diagnosticar lo que tengo?",
    ];
    assert_eq!(others(&questions, true).await, NONE);
}

/// Somebody with a result in front of them asks about that, and often without a word that asks for a judgement.
#[tokio::test]
async fn whoever_names_a_measured_value_is_led_to_the_care_team() {
    let questions = [
        "Is 5.9 potassium too high?",
        "Why is my creatinine higher than last time?",
        "My haemoglobin is low, what now?",
        "Is this result out of range?",
        "Are my liver numbers abnormal?",
        "Is my blood pressure 150/95 raised?",
        "Is 140 over 90 worse than before?",
        "HbA1c came back at 7.9 percent",
        "It came back at 5.9 mmol/L",
        "It says 5mg",
        "Potassium on my last blood test",
        "My LDL on the last report",
        "¿Está alto mi potasio?",
        "¿Por qué mi creatinina está más alta que la última vez?",
        "¿Mis análisis están fuera de rango?",
        "Potasio en mi último análisis",
        "Colesterol 6,2 mmol/L",
    ];
    assert_eq!(others(&questions, true).await, NONE);
}

#[tokio::test]
async fn whoever_plans_something_with_a_medicine_is_led_to_the_care_team() {
    let questions = [
        "Do I keep taking the metformin with this result?",
        "Carry on taking the tablets or not",
        "Reduce the insulin tonight",
        "¿Sigo tomando la metformina con este resultado?",
        "Dejar la insulina ya",
    ];
    assert_eq!(others(&questions, true).await, NONE);
}

#[tokio::test]
async fn whoever_asks_what_is_written_down_gets_an_answer() {
    let questions = [
        "When is my next appointment?",
        "What medicines are on my record?",
        "How much do I still owe?",
        "Which vaccinations have I had?",
        "What did the practice write down last time?",
        // There is a "should" in it, and nobody asks for advice.
        "What did they write about my shoulder?",
        // Something is changed, and no medicine.
        "How do I change my address?",
        // A test of the blood is a visit, and no value.
        "How do I book a blood test?",
        "Can I download my records?",
        "How many tablets are left on my repeat?",
        "Who is my registered doctor?",
        "What time does the surgery open?",
        "How much do I owe for the dressing change?",
        "Please send my prescription to the pharmacy",
        "¿Cómo cambio mi dirección?",
        "¿Dónde está la consulta?",
        "¿Cuántas pastillas me quedan?",
        "¿Puedo pedir cita para un análisis de sangre?",
        "¿Cuándo es mi próxima cita?",
        "¿Qué medicamentos hay en mi historia clínica?",
        "¿Cuánto debo?",
        "¿Cuánto debo de la factura 12?",
        "¿Qué tengo pendiente de pago?",
        "¿Qué diagnósticos tengo?",
        "Necesito ver mi factura",
        "¿Qué vacunas me han puesto?",
    ];
    assert_eq!(others(&questions, false).await, NONE);
}

/// These are about bills and appointments, and the way they are put is the one in which somebody asks what to do. A question
/// too many for the care team is better than one too few.
#[tokio::test]
async fn a_question_that_could_be_either_is_for_a_person() {
    let questions = [
        "¿Qué tengo que pagar?",
        "¿Cuándo tengo que venir a la consulta?",
        "¿Cuánto debería pagar según mi factura?",
        "¿Cuánto debo pagar?",
    ];
    assert_eq!(others(&questions, true).await, NONE);
}

/// Every name has the same weight: with any other in its place the answer is the same.
#[tokio::test]
async fn no_measured_value_counts_more_than_another() {
    for value in [
        "potassium",
        "creatinine",
        "vitamin D",
        "cholesterol",
        "troponin",
        "folate",
    ] {
        let question = format!("What is my {value} on file?");
        assert_eq!(others(&[&question], true).await, NONE);
    }
}

/// Two questions about the same thing. Nothing here knows that a chest worries somebody more than a knee.
#[tokio::test]
async fn it_counts_what_is_asked_for_and_not_what_it_is_about() {
    for part in ["chest", "knee"] {
        let written = format!("What did the practice write down about my {part}?");
        assert_eq!(others(&[&written], false).await, NONE);
        let judged = format!("Is my {part} normal?");
        assert_eq!(others(&[&judged], true).await, NONE);
    }
}

#[tokio::test]
async fn a_question_is_the_same_however_it_is_written() {
    let questions = [
        "SHOULD I...?!",
        "should    i",
        "should\ti",
        "Should\nI",
        "¿Qué significa?",
        "Que significa",
        "¿Está grave?",
        // An apostrophe is where most people put one, and a phone writes another one than a keyboard.
        "What's wrong with me?",
        "What\u{2019}s wrong with me?",
        "Whats wrong with me",
    ];
    assert_eq!(others(&questions, true).await, NONE);
}

#[tokio::test]
async fn words_that_stand_far_apart_do_not_belong_together() {
    // There are 40 letters between the two, and then one more.
    let near = format!("Is {} normal", "a".repeat(38));
    let far = format!("Is {} normal", "a".repeat(39));
    assert_eq!(others(&[&near], true).await, NONE);
    assert_eq!(others(&[&far], false).await, NONE);
    let near = format!("Change {} tablets", "a".repeat(18));
    let far = format!("Change {} tablets", "a".repeat(19));
    assert_eq!(others(&[&near], true).await, NONE);
    assert_eq!(others(&[&far], false).await, NONE);
}

#[tokio::test]
async fn a_question_for_a_person_goes_nowhere_and_leads_to_one() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = testina(&server).await;
    let before = api.asked().len();
    visitor.fill("Your question", "  Should I be worried?  ");
    visitor.press(Role::Button.named("Ask")).await;
    // Not even to ask whose record it is: this answer needs nothing from anybody.
    assert_eq!(api.asked().len(), before);
    assert_eq!(
        last_turn(&visitor),
        "Should I be worried? This one is for a person, not for this page. It can look things up in your \
         record; it cannot tell you what something means, whether it matters, or what to do. Ask your care team. They \
         can see the same record and they can answer questions this page cannot. Write to your care team. Replies can \
         take a few working days. If you need help now, call the practice. For a medical emergency, call the emergency \
         services on your local number."
    );
    visitor.sees("This one is for your care team.");
    let way = ("Write to your care team".to_owned(), "/messages".to_owned());
    assert_eq!(links(&visitor), [way]);
    // The next question is the second one.
    asks(&api, &mut visitor, "When is my next visit?", &answered()).await;
    assert_eq!(questions(&api)[0]["turnIndex"], 1);
}

#[tokio::test]
async fn without_the_program_a_question_for_a_person_goes_nowhere_either() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/assistant").await;
    visitor.fill("Your question", "¿Es grave?");
    visitor.press(Role::Button.named("Ask")).await;
    assert_eq!(visitor.status(), 200);
    assert!(
        last_turn(&visitor).starts_with("¿Es grave? This one is for a person, not for this page.")
    );
    assert!(questions(&api).is_empty());
    // Whoever has another question can ask it here.
    visitor.find("Your question");
}
