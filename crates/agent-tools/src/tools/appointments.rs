//! `appointments.findSlots` and `appointments.propose`: when somebody can come, and the booking for
//! a person to confirm.

use std::sync::Arc;

use jiff::SignedDuration;
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{
    providers::{Provider, providers},
    shared::{Card, LONGEST_APPOINTMENT, Moment, Page, cut},
};
use crate::{
    Affected, Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Request,
    Surface, Tier, Tool,
};

const FIND: &str = "appointments.findSlots";
const PROPOSE: &str = "appointments.propose";

const MOST_SLOTS: usize = 12;

/// How far apart the starts that are looked at lie.
const STEP: SignedDuration = SignedDuration::from_mins(15);

const LONGEST_WINDOW: SignedDuration = SignedDuration::from_hours(24 * 14);

/// Finds times a provider is free.
///
/// The model says who, in which window and for how long. What is free follows from the appointments
/// there are, by counting. A model does not solve that kind of puzzle, and a time that looks right and
/// is not is worse than none. That is also why it says a name and no number: nobody has told it one, and
/// in the schedule of somebody who does not exist every time is free.
#[must_use]
pub fn appointments_find_slots() -> Tool {
    let definition = Definition {
        id: FIND,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["appointment.read", "user.read"],
        summary: "Finds free appointment slots for a provider inside a window.",
        activity: "Checking the schedule",
        most_rows: MOST_SLOTS,
        open_chart_only: false,
    };
    Tool::new(definition, find_slots)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Window {
    // As much of the name as somebody has said.
    #[schemars(length(min = 1, max = 128))]
    provider: String,
    from: Moment,
    to: Moment,
    #[schemars(range(min = 5, max = 240))]
    duration_minutes: u16,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Slots {
    #[schemars(length(max = 512))]
    query_ran: String,
    /// Whose schedule it is. When several people have this name, all of them, and nothing was looked for.
    #[schemars(length(max = 100))]
    providers: Vec<Card>,
    /// Why nothing was looked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// How many appointments the answer was worked out from.
    considered_count: usize,
    slots: Vec<Slot>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Slot {
    start: Instant,
    end: Instant,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Appointment {
    status: String,
    start: Instant,
    duration_minutes: u32,
}

impl Appointment {
    /// Whether any of it falls between two moments.
    fn touches(&self, start: Instant, end: Instant) -> bool {
        let duration = SignedDuration::from_mins(self.duration_minutes.into());
        // An end could lie behind the last day there is, and how long it still goes on does not.
        self.start < end && *start - *self.start < duration
    }

    /// Whether the provider is there for it.
    fn takes_place(&self) -> bool {
        !matches!(self.status.to_lowercase().as_str(), "cancelled" | "noshow")
    }
}

async fn find_slots(asked: Window, context: Context) -> Result<Slots, Error> {
    let (from, to) = (asked.from.at, asked.to.at);
    if to <= from || *to - *from > LONGEST_WINDOW {
        return Err(Error::Arguments(FIND));
    }
    let named = providers(FIND, &asked.provider, Provider::works_here, &context).await?;
    let found = Slots {
        query_ran: cut(
            &format!(
                "provider={} from={} to={} minutes={}",
                asked.provider, asked.from, asked.to, asked.duration_minutes
            ),
            512,
        ),
        providers: named.iter().map(Provider::card).collect(),
        reason: None,
        considered_count: 0,
        slots: Vec::new(),
    };
    let [provider] = named.as_slice() else {
        let several = "Several people have this name, so no times were looked for. Ask which of \
                       them is meant.";
        return Ok(Slots {
            reason: Some(several.to_owned()),
            ..found
        });
    };
    let mut schedule = schedule(provider.id, from, &asked.to, &context).await?;
    schedule.retain(|appointment| appointment.touches(from, to));

    let duration = SignedDuration::from_mins(asked.duration_minutes.into());
    let slots = (0..)
        .map_while(|step| {
            let start = from.checked_add(STEP * step).ok()?;
            let end = start.checked_add(duration).ok()?;
            let (start, end) = (start.into(), end.into());
            Some(Slot { start, end })
        })
        .take_while(|slot| slot.end <= to)
        .filter(|slot| {
            let clashes = |appointment: &Appointment| {
                appointment.takes_place() && appointment.touches(slot.start, slot.end)
            };
            !schedule.iter().any(clashes)
        })
        .take(MOST_SLOTS)
        .collect();
    Ok(Slots {
        considered_count: schedule.len(),
        slots,
        ..found
    })
}

/// Everything in a provider's schedule that could reach into a window.
///
/// The API finds appointments by when they begin and gives a hundred at a time, so this looks back
/// by the longest one there can be and reads on until it has them all. A time offered from half a
/// schedule would be somebody else's.
async fn schedule(
    provider: Uuid,
    from: Instant,
    to: &Moment,
    context: &Context,
) -> Result<Vec<Appointment>, Error> {
    let from = Instant::from(*from - LONGEST_APPOINTMENT);
    let mut schedule = Vec::new();
    let mut number = 1;
    loop {
        let query = vec![
            ("pageSize", "100".to_owned()),
            ("page", number.to_string()),
            ("providerId", provider.to_string()),
            ("from", from.to_string()),
            ("to", to.to_string()),
        ];
        let request = Request::get("/bff/v0/appointments", query);
        let page: Page<Appointment> = context.read(FIND, "a schedule", request).await?;
        let is_empty = page.data.is_empty();
        schedule.extend(page.data);
        if is_empty || schedule.len() >= page.page.total {
            return Ok(schedule);
        }
        number += 1;
    }
}

/// What the assistant may book and move. Everything else goes to the desk, where it would go
/// without an assistant, and is neither refused nor guessed at.
///
/// A practice can narrow this when it sets the assistant up. Nothing widens it afterwards.
#[derive(Clone, Debug)]
pub struct AppointmentRules {
    /// The types of appointment it may book, by code.
    pub types: Vec<String>,
    /// How many minutes ahead an appointment has to be.
    pub least_notice: u32,
    /// How many minutes an appointment may last.
    pub longest: u16,
    /// The statuses in which it may move an appointment. In every other one only a person does.
    pub movable: Vec<String>,
}

impl Default for AppointmentRules {
    fn default() -> Self {
        let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        Self {
            types: words(&["FOLLOWUP", "ROUTINE", "ANNUAL", "TELEHEALTH"]),
            least_notice: 60,
            longest: 120,
            movable: words(&["PROPOSED", "PENDING", "BOOKED"]),
        }
    }
}

/// Prepares a booking, or a new time for one, within `rules`. A person confirms it.
///
/// The patient is the one whose chart is open. For a booking the model cannot name another, because
/// there is nowhere to name one. An appointment that is to be moved is read first, and one of another
/// chart ends the turn.
#[must_use]
pub fn appointments_propose(rules: AppointmentRules, now: fn() -> Instant) -> Tool {
    let definition = Definition {
        id: PROPOSE,
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["appointment.read", "appointment.write"],
        summary: "Proposes booking or rescheduling an appointment for the open chart. A person confirms it.",
        activity: "Preparing an appointment change",
        most_rows: 1,
        open_chart_only: true,
    };
    let rules = Arc::new(rules);
    Tool::new(definition, move |change, context| {
        propose(change, context, Arc::clone(&rules), now())
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Change {
    Book {
        facility_id: Uuid,
        provider_id: Uuid,
        #[schemars(length(min = 1, max = 32))]
        type_code: String,
        // What the practice calls that type, which is stored with the appointment.
        #[schemars(length(min = 1, max = 120))]
        type_display: String,
        start: Moment,
        #[schemars(range(min = 5, max = 480))]
        duration_minutes: u16,
    },
    Reschedule {
        appointment_id: Uuid,
        start: Moment,
        #[schemars(range(min = 5, max = 480))]
        duration_minutes: u16,
    },
}

/// An appointment that is there already.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Booked {
    #[schemars(extend("x-null" = true))]
    patient_id: Option<Uuid>,
    #[serde(rename = "type")]
    kind: Kind,
    status: String,
    start: Instant,
}

#[derive(Deserialize, JsonSchema)]
struct Kind {
    display: String,
}

async fn propose(
    change: Change,
    context: Context,
    rules: Arc<AppointmentRules>,
    now: Instant,
) -> Result<Draft, Error> {
    let Some(patient) = context.principal().chart else {
        return Err(Error::NoChartOpen(PROPOSE));
    };
    let to_the_desk = |reason| Ok(Draft::Deferred { reason });
    let (Change::Book {
        start,
        duration_minutes: minutes,
        ..
    }
    | Change::Reschedule {
        start,
        duration_minutes: minutes,
        ..
    }) = &change;
    if *start.at - *now < SignedDuration::from_mins(rules.least_notice.into()) {
        return to_the_desk(format!(
            "Inside the {} minute lead time. Book this at the desk.",
            rules.least_notice
        ));
    }
    if *minutes > rules.longest {
        return to_the_desk(format!(
            "Longer than the {} minute maximum. Book this at the desk.",
            rules.longest
        ));
    }
    // The end is worked out here and not asked for. One that did not fit the start and the length
    // would make a booking that looks right on one screen and wrong on the next.
    let end = start
        .at
        .checked_add(SignedDuration::from_mins((*minutes).into()));
    let end = Instant::from(end.map_err(|_| Error::Arguments(PROPOSE))?);
    let proposal = match change {
        Change::Book {
            facility_id,
            provider_id,
            type_code,
            type_display,
            start,
            duration_minutes,
        } => {
            if !rules.types.contains(&type_code) {
                return to_the_desk(format!(
                    "{type_code} is not a type the assistant may book. Book this at the desk."
                ));
            }
            Proposal {
                kind: "appointment.book".to_owned(),
                effect: vec![
                    Effect::new("Type", &type_code),
                    Effect::new("Starts", &start),
                    Effect::new("Minutes", duration_minutes),
                ],
                affects: vec![Affected::new("Patient", patient)],
                commit: Commit {
                    method: Method::Post,
                    path: "/bff/v0/appointments".to_owned(),
                    body: json!({
                        "facilityId": facility_id,
                        "providerId": provider_id,
                        "patientId": patient,
                        "typeCode": type_code,
                        "typeDisplay": type_display,
                        "start": start.to_string(),
                        "end": end,
                        "durationMinutes": duration_minutes,
                        // Whoever confirms the booking made it. That the assistant prepared it is
                        // for the audit trail to say, and not for the field that says who booked.
                        "createdVia": "STAFF",
                    }),
                },
                derived_from_untrusted: false,
            }
        }
        Change::Reschedule {
            appointment_id,
            start,
            duration_minutes,
        } => {
            let path = format!("/bff/v0/appointments/{appointment_id}");
            let request = Request::get(&*path, Vec::new());
            let booked: Booked = context.read(PROPOSE, "an appointment", request).await?;
            if booked.patient_id != Some(patient) {
                return Err(Error::OtherChart(PROPOSE));
            }
            if !rules.movable.contains(&booked.status) {
                let status = booked.status.to_lowercase().replace('_', " ");
                return to_the_desk(format!(
                    "An appointment that is {status} is changed by a person, not here."
                ));
            }
            Proposal {
                kind: "appointment.reschedule".to_owned(),
                effect: vec![
                    Effect::new("Type", booked.kind.display),
                    Effect::new("Starts now", booked.start),
                    Effect::new("New start", &start),
                    Effect::new("Minutes", duration_minutes),
                ],
                affects: vec![
                    Affected::new("Patient", patient),
                    Affected::new("Appointment", appointment_id),
                ],
                commit: Commit {
                    method: Method::Patch,
                    path,
                    body: json!({
                        "start": start.to_string(),
                        "end": end,
                        "durationMinutes": duration_minutes,
                    }),
                },
                derived_from_untrusted: false,
            }
        }
    };
    Ok(proposal.into())
}
