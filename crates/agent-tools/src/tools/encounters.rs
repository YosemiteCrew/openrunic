//! `encounters.prepareBrief`: what is on record about a patient, before a visit.
//!
//! The model says which encounter and nothing else. What comes back is the patient's current
//! problems, medicines and allergies and their latest vaccinations, observations and visits, each
//! as a card that names the row and the field it was read from, so that a clinician can look. It
//! only reads, and draws no conclusion.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::try_join;
use uuid::Uuid;

use super::shared::{Card, Nullable, Owned, Page, Terms};
use crate::{Context, Definition, Error, Request, Surface, Tier, Tool};

const ID: &str = "encounters.prepareBrief";

/// Prepares a brief for one encounter of the patient whose chart is open.
#[must_use]
pub fn encounters_prepare_brief() -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["encounter.read"],
        summary: "Prepares a source-linked brief of the patient's existing records for an upcoming encounter.",
        activity: "Preparing the encounter brief",
        most_rows: 1,
        open_chart_only: true,
    };
    Tool::new(definition, prepare)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EncounterReference {
    encounter_id: Uuid,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Brief {
    query_ran: String,
    encounter_id: String,
    patient_id: String,
    /// When the encounter last changed. It is the same before and after everything else was read.
    source_version: String,
    #[schemars(length(max = 32))]
    encounter_status: String,
    #[schemars(length(max = 32))]
    encounter_class: String,
    #[schemars(length(max = 256))]
    encounter_reason: Nullable<String>,
    started_at: String,
    /// The encounter itself. For a patient who is there for the first time nothing else is on record, and an
    /// answer that names no record is not shown.
    encounter: Card,
    sections: [Section; 6],
}

/// One part of a brief: `present` with its records, or `empty` and why.
#[derive(Deserialize, JsonSchema, Serialize)]
struct Section {
    section: String,
    state: String,
    count: usize,
    reason: Nullable<String>,
    #[schemars(length(max = 50))]
    items: Vec<Card>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Encounter {
    id: String,
    status: String,
    class: String,
    reason_code: Nullable<String>,
    reason_text: Nullable<String>,
    started_at: String,
    updated_at: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Problem {
    id: String,
    code: String,
    code_system: String,
    display: String,
    verification_status: String,
    onset_date: Nullable<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Medicine {
    id: String,
    display: String,
    sig_text: Nullable<String>,
    source: String,
    effective_start: Nullable<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Allergy {
    id: String,
    substance_display: String,
    criticality: String,
    severity: Nullable<String>,
    reaction_text: Nullable<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Immunisation {
    id: String,
    display: String,
    status: String,
    administered_at: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Observation {
    id: String,
    display: String,
    value_number: Nullable<f64>,
    value_text: Nullable<String>,
    value_code: Nullable<String>,
    unit: Nullable<String>,
    interpretation_code: Nullable<String>,
    effective_at: String,
}

async fn prepare(asked: EncounterReference, context: Context) -> Result<Brief, Error> {
    let Owned {
        patient_id: patient,
        row: encounter,
    } = read(asked.encounter_id, &context).await?;

    let list = Lists {
        patient: &patient,
        context: &context,
    };
    let (problems, medicines, allergies, immunisations, observations, encounters) = try_join!(
        list.active(
            "problems",
            "/bff/v0/problems",
            "clinicalStatus",
            "recordedAt"
        ),
        list.active(
            "medications",
            "/bff/v0/medications/statements",
            "status",
            "reportedAt"
        ),
        list.active(
            "allergies",
            "/bff/v0/allergies",
            "clinicalStatus",
            "recordedAt"
        ),
        list.latest(
            "immunisations",
            "/bff/v0/immunisations",
            20,
            "administeredAt"
        ),
        list.latest("observations", "/bff/v0/observations", 20, "effectiveAt"),
        list.latest("encounters", "/bff/v0/encounters", 10, "startedAt"),
    )?;

    // An encounter that changed in the meantime is not described from two versions of itself.
    let now: Owned<Encounter> = read(asked.encounter_id, &context).await?;
    if now.row.updated_at != encounter.updated_at {
        return Err(Error::Failed(
            "The encounter changed while it was being read. Ask again for its current state."
                .to_owned(),
        ));
    }

    let reason = encounter.reason_text.0.as_ref();
    let reason = reason.or(encounter.reason_code.0.as_ref());
    let others = encounters
        .into_iter()
        .filter(|other: &Encounter| other.id != encounter.id);
    Ok(Brief {
        sections: [
            section("active-problems", problems.into_iter().map(problem)),
            section("current-medications", medicines.into_iter().map(medicine)),
            section("active-allergies", allergies.into_iter().map(allergy)),
            section(
                "recent-immunisations",
                immunisations.into_iter().map(immunisation),
            ),
            section(
                "recent-observations",
                observations.into_iter().map(observation),
            ),
            section("recent-encounters", others.map(card)),
        ],
        query_ran: format!("encounter brief for {}", encounter.id),
        encounter_id: encounter.id.clone(),
        patient_id: patient,
        source_version: encounter.updated_at.clone(),
        encounter_status: encounter.status.clone(),
        encounter_class: encounter.class.clone(),
        encounter_reason: Nullable(reason.cloned()),
        started_at: encounter.started_at.clone(),
        encounter: card(encounter),
    })
}

async fn read(encounter: Uuid, context: &Context) -> Result<Owned<Encounter>, Error> {
    let request = Request::get(format!("/bff/v0/encounters/{encounter}"), Vec::new());
    context.read(ID, "an encounter", request).await
}

/// The lists of one patient.
struct Lists<'a> {
    patient: &'a str,
    context: &'a Context,
}

impl Lists<'_> {
    /// What is going on now, as the field `status` says.
    async fn active<Row: DeserializeOwned + JsonSchema>(
        &self,
        what: &'static str,
        path: &str,
        status: &'static str,
        newest_by: &str,
    ) -> Result<Vec<Row>, Error> {
        let is_active = (status, "ACTIVE".to_owned());
        self.read(what, path, vec![is_active], 50, newest_by).await
    }

    /// The last few there were.
    async fn latest<Row: DeserializeOwned + JsonSchema>(
        &self,
        what: &'static str,
        path: &str,
        most: u8,
        newest_by: &str,
    ) -> Result<Vec<Row>, Error> {
        self.read(what, path, Vec::new(), most, newest_by).await
    }

    /// Every row has to be about the patient of the encounter. One from another chart ends the turn
    /// and is not shown.
    async fn read<Row: DeserializeOwned + JsonSchema>(
        &self,
        what: &'static str,
        path: &str,
        which: Terms,
        most: u8,
        newest_by: &str,
    ) -> Result<Vec<Row>, Error> {
        let mut query = vec![("patientId", self.patient.to_owned())];
        query.extend(which);
        query.extend([
            ("pageSize", most.to_string()),
            ("sort", newest_by.to_owned()),
            ("order", "desc".to_owned()),
        ]);
        let page: Page<Owned<Row>> = self
            .context
            .read(ID, what, Request::get(path, query))
            .await?;
        let theirs = |owned: Owned<Row>| (owned.patient_id == self.patient).then_some(owned.row);
        let rows: Option<_> = page.data.into_iter().map(theirs).collect();
        rows.ok_or(Error::OtherEncounterChart { tool: ID, what })
    }
}

fn section(name: &str, items: impl Iterator<Item = Card>) -> Section {
    let items: Vec<_> = items.collect();
    let is_empty = items.is_empty();
    Section {
        section: name.to_owned(),
        state: if is_empty { "empty" } else { "present" }.to_owned(),
        count: items.len(),
        reason: Nullable(is_empty.then(|| format!("No {} recorded.", name.replace('-', " ")))),
        items,
    }
}

fn problem(row: Problem) -> Card {
    Card::new("Problem", row.id, "display", &row.display)
        .with("code", format!("{} {}", row.code_system, row.code))
        .with("verificationStatus", row.verification_status)
        .with_known("onsetDate", row.onset_date.0)
}

fn medicine(row: Medicine) -> Card {
    Card::new("MedicationStatement", row.id, "display", &row.display)
        .with_known("sigText", row.sig_text.0)
        .with("source", row.source)
        .with_known("effectiveStart", row.effective_start.0)
}

fn allergy(row: Allergy) -> Card {
    Card::new(
        "Allergy",
        row.id,
        "substanceDisplay",
        &row.substance_display,
    )
    .with("criticality", row.criticality)
    .with_known("severity", row.severity.0)
    .with_known("reactionText", row.reaction_text.0)
}

fn immunisation(row: Immunisation) -> Card {
    Card::new("Immunisation", row.id, "display", &row.display)
        .with("status", row.status)
        .with("administeredAt", row.administered_at)
}

fn observation(row: Observation) -> Card {
    let number = row.value_number.0.map(|number| number.to_string());
    let value = number.or(row.value_text.0).or(row.value_code.0);
    let value = value.map(|value| match row.unit.0 {
        Some(unit) => format!("{value} {unit}"),
        None => value,
    });
    Card::new("Observation", row.id, "display", &row.display)
        .with_known("value", value)
        .with_known("interpretationCode", row.interpretation_code.0)
        .with("effectiveAt", row.effective_at)
}

/// An encounter goes by its reason, and by its class when nobody wrote one down.
fn card(row: Encounter) -> Card {
    let (field, label) = match (&row.reason_text.0, &row.reason_code.0) {
        (Some(text), _) => ("reasonText", text),
        (None, Some(code)) => ("reasonCode", code),
        (None, None) => ("class", &row.class),
    };
    Card::new("Encounter", row.id, field, label)
        .with("status", row.status)
        .with("class", &row.class)
        .with("startedAt", row.started_at)
}
