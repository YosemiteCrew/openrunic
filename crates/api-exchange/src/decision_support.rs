//! Advice for the program that somebody orders with, at the moment they do.
//!
//! Our own screens ask whether something speaks against a medicine when somebody has thought of asking. With
//! CDS Hooks it is the other way round: whatever program a clinician uses asks by itself, every time. How such a
//! question and its answer look is in `openrunic-cds-hooks`, and what is said is here.
//!
//! It is not much, and that is on purpose. When a chart is opened, the dangerous allergies are named, and
//! otherwise nothing is said. A card that is always there is not read any more on the day it matters. When a
//! medicine is chosen, and again when the order is signed, that medicine is screened.
//!
//! Every card says what was looked for and what was not, so that nobody takes it for a promise that nothing
//! else is the matter.

use openrunic_api_core::{
    AnyJson, Caller, Event, Method, Permission, Problem, Response, Route, Visitor, anyone,
    axum::{
        extract::Path,
        http::{HeaderValue, header::CACHE_CONTROL},
    },
    content, needs,
    screening::{active_allergies, current_medicines, medicine_allergies},
};
use openrunic_cds_hooks::{
    Card, CdsRequest, CdsResponse, Error, Indicator, ServiceDefinition, Source, discovery_document,
    service_by_id,
};
use openrunic_clinical_safety::{
    BuiltInSafety, MedicationSafetyPort, ProposedMedication, SafetyAction, SafetyCapability,
    ScreenRequest,
};
use openrunic_database::tables::{clinical::AllergyCriticality, registration::Patient};
use openrunic_fhir::system;
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{path, readable};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        Route::unlisted(Method::GET, path::SERVICES, anyone(discover)),
        // Whatever a service says comes from the allergies and the medicines. So it takes the same to hear it
        // as to read those anywhere else. One that reads something else needs a permission of its own.
        Route::unlisted(
            Method::POST,
            path::service("{service}"),
            needs(Permission::EncounterRead, invoke),
        ),
    ]
}

/// One of the services, and what it has to say.
struct Service {
    definition: ServiceDefinition,
    advice: Advice,
}

impl AsRef<ServiceDefinition> for Service {
    fn as_ref(&self) -> &ServiceDefinition {
        &self.definition
    }
}

enum Advice {
    /// The allergies to know about before anything else.
    DangerousAllergies,
    /// What speaks against the medicines that somebody is about to order.
    DraftOrders,
}

fn services() -> [Service; 3] {
    // The standard asks what a service would like to be sent along. None of them needs it: what is in the
    // chart here counts, and not the copy of it that comes with the question.
    let prefetch = [
        ("patient", "Patient/{{context.patientId}}"),
        (
            "allergies",
            "AllergyIntolerance?patient={{context.patientId}}&clinical-status=active",
        ),
    ];
    let service = |id, hook, title, description, advice| Service {
        definition: ServiceDefinition {
            id,
            hook,
            title: Some(title),
            description,
            prefetch: prefetch.into(),
            usage_requirements: None,
        },
        advice,
    };
    let mut allergies = service(
        "allergy-summary",
        "patient-view",
        "High-criticality allergies",
        "Shows the allergies a clinician should know about before doing anything else on this chart. \
         Silent when there are none.",
        Advice::DangerousAllergies,
    );
    allergies.definition.usage_requirements =
        Some("Requires the encounter.read permission on the calling token.");
    [
        allergies,
        // The same twice, because these are two moments: here something else can still be chosen easily.
        service(
            "order-select-safety",
            "order-select",
            "Medication safety at selection",
            "Screens a medication being chosen against the recorded allergies, the current medication list \
             and what this practice has prescribed, while an alternative is still cheap to pick.",
            Advice::DraftOrders,
        ),
        // And this is the last one.
        service(
            "order-sign-safety",
            "order-sign",
            "Medication safety at signing",
            "The last screening before an order is committed: each draft in the signing bundle against the \
             recorded allergies, the current medication list and what this practice has prescribed. The \
             drafts are not held against each other.",
            Advice::DraftOrders,
        ),
    ]
}

/// What there is to ask.
///
/// It is for everybody, because a program has to read it before it is set up with anything. So nothing in it
/// is about this practice.
async fn discover(_: &mut Visitor) -> Result<Response, Problem> {
    let services = services();
    let mut answer = written(&discovery_document(services.iter().map(AsRef::as_ref)))?;
    // Not for longer, or a program would go on asking a service that an update has taken away.
    answer.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    Ok(answer)
}

/// Answers in the form that CDS Hooks gives, and not in one of ours.
fn written(answer: &impl Serialize) -> Result<Response, Problem> {
    let answer = serde_json::to_string(answer).map_err(Problem::internal)?;
    Ok(content("application/json", answer))
}

fn refused(error: Error) -> Problem {
    match error {
        Error::NoSuchService(_) => Problem::not_found(error.to_string()),
        Error::Malformed(message) => Problem::malformed(message),
    }
}

async fn invoke(
    caller: &mut Caller,
    Path(service): Path<String>,
    AnyJson(body): AnyJson,
) -> Result<Response, Problem> {
    let services = services();
    let service = service_by_id(&services, &service).map_err(refused)?;
    let ServiceDefinition { id, hook, .. } = service.definition;
    let request = CdsRequest::parse(&body).map_err(refused)?;
    if request.hook != hook {
        return Err(Problem::malformed(format!(
            "{id} answers the {hook} hook; this request names {}.",
            request.hook
        )));
    }

    // No card means that there is nothing to say about this patient. So it is said only to somebody who
    // looks after them, and only about somebody who is here.
    let patient = caller.read::<Patient>(patient(&request)?).await?.id;
    let cards = match service.advice {
        Advice::DangerousAllergies => dangerous_allergies(caller, patient).await?,
        Advice::DraftOrders => screened(caller, patient, &request).await?,
    };
    caller.note(Event {
        action: "cds.invoked",
        target: "CdsService",
        id: id.to_owned(),
        chart: Some(patient),
        facility: None,
        metadata: described(&request, cards.len()),
    });
    written(&CdsResponse { cards })
}

/// The patient that a question is about. Some programs send the identifier alone, and others the reference
/// `Patient/` with it.
fn patient(request: &CdsRequest) -> Result<Uuid, Problem> {
    let named = request.require_context("patientId").map_err(refused)?;
    let id = named.rsplit_once('/').map_or(named, |(_, id)| id);
    Uuid::try_parse(id).map_err(|_| Problem::not_found("No such patient."))
}

/// What the entry in the trail says about a question.
///
/// With the number of the call a card that somebody was shown can be found again. And it says that nothing
/// was fetched from the server that was offered, and that what was sent along was not used.
fn described(request: &CdsRequest, cards: usize) -> Value {
    let mut metadata = json!({
        "hook": request.hook,
        "hookInstance": request.hook_instance,
        "cards": cards,
    });
    let mut add = |more: Value| {
        if let (Value::Object(metadata), Value::Object(more)) = (&mut metadata, more) {
            metadata.extend(more);
        }
    };
    if let Some(encounter) = request.context("encounterId") {
        add(json!({ "encounterId": readable(encounter) }));
    }
    if let Some(server) = &request.offered_fhir_server {
        add(json!({ "offeredFhirServer": readable(server), "followed": false }));
    }
    if request.prefetch_offered {
        add(json!({ "prefetchOffered": true, "used": false }));
    }
    metadata
}

/// One card. It says whose advice it is and what was looked for.
fn card(indicator: Indicator, summary: &str, detail: &str) -> Card {
    let source = Source {
        label: "openrunic clinical safety".to_owned(),
        url: Some("https://github.com/YosemiteCrew/openrunic".to_owned()),
        icon: None,
        topic: None,
    };
    let detail = format!("{detail}{}", checked());
    Card::new(indicator, source, summary).detail(detail)
}

/// The dangerous allergies in one card, or none. Nobody is ordering anything yet, so one to latex or to peanuts is among
/// them.
async fn dangerous_allergies(caller: &mut Caller, patient: Uuid) -> Result<Vec<Card>, Problem> {
    let mut allergies = active_allergies(caller, patient).await?;
    allergies.retain(|allergy| allergy.criticality == AllergyCriticality::High);
    if allergies.is_empty() {
        return Ok(Vec::new());
    }
    let names: Vec<_> = allergies
        .iter()
        .map(|allergy| allergy.substance_display.as_str())
        .collect();
    let summary = format!("High-criticality allergy recorded: {}", names.join(", "));
    let lines: Vec<_> = allergies
        .iter()
        .map(|allergy| {
            // What happened the last time is what decides about the next time.
            let reaction = allergy.reaction_text.as_ref();
            let reaction = reaction.map(|reaction| format!(" - {reaction}"));
            let reaction = reaction.unwrap_or_default();
            format!("- **{}**{reaction}", allergy.substance_display)
        })
        .collect();
    Ok(vec![card(Indicator::Warning, &summary, &lines.join("\n"))])
}

/// How many drafts one question can have. Each of them is compared with the whole list of allergies and
/// medicines.
const MOST_DRAFTS: usize = 200;

/// What speaks against the medicines that somebody is about to order, in the order of the drafts.
///
/// There is a card for each finding and not one for each order. Somebody who signs three medicines has to
/// see which of them it is.
async fn screened(
    caller: &mut Caller,
    patient: Uuid,
    request: &CdsRequest,
) -> Result<Vec<Card>, Problem> {
    if request.draft_orders().nth(MOST_DRAFTS).is_some() {
        let detail = format!("A request can have {MOST_DRAFTS} draft orders at most.");
        return Err(Problem::malformed(detail));
    }
    let medicines: Vec<_> = request.draft_orders().filter_map(medicine).collect();
    if medicines.is_empty() {
        return Ok(Vec::new());
    }
    let allergies = medicine_allergies(caller, patient).await?;
    // A program that reads the prescriptions of this practice can have one of them in its draft.
    let drafts = request.draft_orders();
    let drafts = drafts.filter_map(|order| order.get("id")?.as_str()?.parse().ok());
    let current = current_medicines(caller, patient, &drafts.collect::<Vec<Uuid>>()).await?;

    let mut cards = Vec::new();
    for medicine in medicines {
        let screened = BuiltInSafety.screen(ScreenRequest {
            medication: &medicine,
            allergies: &allergies,
            current_medications: &current,
        });
        cards.extend(screened.await.findings.into_iter().map(|finding| {
            let indicator = match finding.action {
                SafetyAction::Acknowledge => Indicator::Critical,
                // Were everything critical, people would learn to close it without reading.
                SafetyAction::Inform => Indicator::Info,
            };
            card(indicator, &finding.message, &finding.message)
        }));
    }
    Ok(cards)
}

/// The medicine that a draft order is for, when the order says it in a way that can be read here.
///
/// One that has only a code is called by that, because the code alone is enough to find it in the chart. One without
/// either is left out. An empty name is part of every other name, so it would be found in every allergy there is.
fn medicine(order: &Map<String, Value>) -> Option<ProposedMedication> {
    if order.get("resourceType")? != "MedicationRequest" {
        return None;
    }
    let concept = order.get("medicationCodeableConcept")?;
    let said = |from: &Value, key: &str| {
        let text = from.get(key)?.as_str()?;
        (!text.trim().is_empty()).then(|| text.to_owned())
    };
    let codings = concept.get("coding").and_then(Value::as_array);
    // One that names another system is no RxNorm code. The same digits are some other medicine there.
    let coding = codings.into_iter().flatten().find(|coding| {
        coding
            .get("system")
            .is_none_or(|system| system == system::RXNORM)
    });
    let rxnorm_code = coding.and_then(|coding| said(coding, "code"));
    let display = coding
        .and_then(|coding| said(coding, "display"))
        .or_else(|| said(concept, "text"))
        .or_else(|| {
            let mut codings = codings.into_iter().flatten();
            codings.find_map(|coding| said(coding, "display"))
        })
        // The code alone could be part of a name that has nothing to do with it.
        .or_else(|| rxnorm_code.as_ref().map(|code| format!("RxNorm {code}")))?;
    Some(ProposedMedication {
        rxnorm_code,
        display,
    })
}

/// The sentence at the end of every card, which says what was looked for and what was not.
fn checked() -> String {
    let names = |checks: &[SafetyCapability]| {
        let names: Vec<_> = checks.iter().map(|check| check.name()).collect();
        names.join(", ")
    };
    let checked = names(BuiltInSafety.capabilities());
    let missing = names(&BuiltInSafety.missing_capabilities());
    format!("\n\nChecked: {checked}. **Not checked: {missing}.**")
}
