//! Booking somebody into a free time.
//!
//! The question names the patient on its button, and books only the patient that was named there. So nobody is booked
//! whom somebody has not read twice.

use std::fmt;

use jiff::{SignedDuration, Timestamp};
use maud::{Html, html};
use openrunic_api_core::{Page as Rows, Paging};
use openrunic_api_patients::appointments::{AppointmentAnswer, NewAppointment};
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_app_core::{
    Answer, Asked, Change, Failure, Form, Message, Mistakes, PostForm, Reply, Visit, address,
    field, format,
};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;
use openrunic_ui::{Button, ButtonVariant, Control, Input, Modal, ModalWidth, Press, Select};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::clock::{self, later};
use crate::day::{ClinicDay, Shown};
use crate::finding::{self, FIND, Limits, Wanted, enter, free, kept};
use crate::request::LENGTHS;
use crate::{refused, step};

/// The address of the question.
pub(crate) const BOOK: &str = "/schedule/book";

/// The id of its form, and the beginning of the ids in it.
const FORM: &str = "booking";

/// As many as the API gives at once.
const PATIENTS_SHOWN: u32 = 100;

/// A time with a clinician. How long it is goes with it from the button to the API, because somebody without an
/// appointment gets the usual length, whatever length is looked for in the panel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Slot {
    pub with: Uuid,
    pub start: Timestamp,
    pub minutes: u32,
}

impl Slot {
    pub fn new(with: Uuid, start: Timestamp, minutes: u32) -> Self {
        Self {
            with,
            start,
            minutes,
        }
    }

    /// The one that a button has sent, or nothing when it was not a button of ours.
    pub fn sent(text: &str) -> Option<Self> {
        let mut parts = text.split('@');
        let with = parts.next()?.parse().ok()?;
        let start: Instant = parts.next()?.parse().ok()?;
        let minutes = parts.next()?.parse().ok()?;
        LENGTHS
            .contains(&minutes)
            .then(|| Self::new(with, *start, minutes))
    }

    pub fn end(&self) -> Timestamp {
        let minutes = SignedDuration::from_mins(i64::from(self.minutes));
        later(self.start, minutes)
    }

    /// Whether this clinician can be booked on this day and has nobody else then.
    pub fn is_free(&self, day: &ClinicDay) -> bool {
        let is_known = day.bookable().any(|known| known.id == self.with);
        let is_on_it = clock::hours_of(day.day).contains(&self.start);
        let is_taken = day.live().any(|visit| {
            visit.provider_id == self.with && *visit.start < self.end() && *visit.end > self.start
        });
        is_known && is_on_it && !is_taken
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let start = Instant::from(self.start);
        write!(to, "{}@{start}@{}", self.with, self.minutes)
    }
}

/// The next time at which a visit of the usual length can begin, for somebody who is standing at the desk.
pub(crate) fn first_free(day: &ClinicDay) -> Option<Slot> {
    free(day, &Wanted::default()).into_iter().next()
}

/// Which time the address of the question names.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Place {
    slot: Option<String>,
}

/// A kind of visit that can be booked here.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum Kind {
    #[default]
    Followup,
    Acute,
    Chronic,
    Physical,
    Telehealth,
}

/// Each with its code and its name. Both are written into the appointment, where everybody reads the same, so the name
/// is not one of the texts that are translated.
const KINDS: [(Kind, &str, &str); 5] = [
    (Kind::Followup, "FOLLOWUP", "Follow-up"),
    (Kind::Acute, "ACUTE", "Acute visit"),
    (Kind::Chronic, "CHRONIC", "Chronic care"),
    (Kind::Physical, "PHYSICAL", "Annual physical"),
    (Kind::Telehealth, "TELEHEALTH", "Telehealth"),
];

/// What stands in the question.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Booking {
    /// The panel behind it, for the way back.
    wanted: Wanted,
    patient_id: Option<Uuid>,
    kind: Kind,
    reason_text: String,
    /// The patient whose name was on the button that was pressed.
    named: Option<Uuid>,
    step: Step,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    /// Somebody has chosen another patient.
    #[default]
    Look,
    Back,
}

pub(crate) async fn open(
    visit: Visit,
    Asked(shown): Asked<Shown>,
    Asked(limits): Asked<Limits>,
    Asked(place): Asked<Place>,
) -> Answer {
    let day = ClinicDay::read(&visit, &shown).await;
    let wanted = Wanted::from(limits);
    let slot = day.as_ref().ok().and_then(|day| match &place.slot {
        Some(slot) => Slot::sent(slot).filter(|slot| slot.is_free(day)),
        None => first_free(day),
    });
    if let Some(slot) = slot {
        return question(&visit, &shown, day, &wanted, slot).await;
    }
    // No time is free, or that one is not free any more. The panel says which it is, and which ones are free.
    let mistakes = if day.is_ok() && place.slot.is_some() {
        refused(say!(visit.t, "schedule.findAvailable.taken"))
    } else {
        Mistakes::default()
    };
    let form = Form::sent(&wanted, &mistakes).named(finding::FORM);
    finding::page(&visit, &shown, day, &form, None)
}

/// The question for the first time.
pub(crate) async fn question(
    visit: &Visit,
    shown: &Shown,
    day: Answer<ClinicDay>,
    wanted: &Wanted,
    slot: Slot,
) -> Answer {
    let patients = patients(visit).await;
    let booking = Booking {
        wanted: wanted.clone(),
        patient_id: first(&patients),
        ..Booking::default()
    };
    let asked = Asks {
        shown,
        day,
        patients,
        slot,
        is_refused: false,
    };
    page(visit, &Form::new(&booking).named(FORM), asked)
}

/// What the question is about, and what there is to choose from.
struct Asks<'a> {
    shown: &'a Shown,
    day: Answer<ClinicDay>,
    patients: Answer<Rows<PatientAnswer>>,
    slot: Slot,
    /// Whether it was answered, and could not be done.
    is_refused: bool,
}

/// The patients that can be chosen.
async fn patients(visit: &Visit) -> Answer<Rows<PatientAnswer>> {
    let first = PatientQuery {
        paging: Paging {
            page: 1,
            page_size: PATIENTS_SHOWN,
        },
        ..PatientQuery::default()
    };
    visit.find(PATIENTS, &first).await
}

fn first(patients: &Answer<Rows<PatientAnswer>>) -> Option<Uuid> {
    Some(patients.as_ref().ok()?.first()?.id)
}

pub(crate) async fn book(
    Asked(shown): Asked<Shown>,
    Asked(place): Asked<Place>,
    mut change: Change<Booking>,
) -> Answer<Reply> {
    let day = ClinicDay::read(&change, &shown).await;
    let slot = place.slot.as_deref().and_then(Slot::sent);
    let Some(slot) = slot.filter(|_| change.values.step == Step::Look) else {
        let wanted = &change.values.wanted;
        return change.ask(finding::still_open(&change, &shown, day, wanted, None)?);
    };
    let patients = patients(&change).await;
    let chosen = change.values.patient_id.or(first(&patients));
    change.values.patient_id = chosen;

    let mut asks = Asks {
        shown: &shown,
        day,
        patients,
        slot,
        is_refused: false,
    };

    let (Ok(day), Some(patient), true) = (&asks.day, chosen, change.values.named == chosen) else {
        let none = Mistakes::default();
        let form = change.form_so_far(&none).named(FORM);
        return change.ask(page(&change, &form, asks)?);
    };
    let new = day.site.as_ref();
    let new = new.map(|site| change.values.appointment(site.id, patient, slot));
    let is_there = |visit: &&AppointmentAnswer| new.as_ref().is_some_and(|new| is_same(visit, new));
    let booked = match (day.live().find(is_there), &new) {
        // The button was pressed twice, or the answer to the first press got lost. Nobody comes twice at the same time.
        (Some(visit), _) => Ok(visit.clone()),
        (None, Some(new)) if slot.is_free(day) => {
            change.post::<AppointmentAnswer>(APPOINTMENTS, new).await
        }
        _ => Err(refused(say!(change.t, "schedule.booking.taken"))),
    };
    match booked {
        Ok(visit) => {
            let limits = change.values.wanted.limits();
            let message = says(change.t, &visit, &asks.patients);
            change.done(address(&address(FIND, &shown), &limits), message)
        }
        Err(mistakes) => {
            asks.is_refused = true;
            let form = change.form(&mistakes).named(FORM);
            change.again(&mistakes, page(&change, &form, asks)?)
        }
    }
}

impl Booking {
    fn appointment(&self, site: Uuid, patient: Uuid, slot: Slot) -> NewAppointment {
        let named = KINDS.iter().find(|(kind, ..)| *kind == self.kind);
        let (code, display) = named.map_or(("", ""), |(_, code, display)| (code, display));
        let reason = self.reason_text.trim();
        NewAppointment {
            facility_id: site,
            patient_id: Some(patient),
            provider_id: slot.with,
            type_code: code.to_owned(),
            type_display: display.to_owned(),
            status: None,
            start: slot.start.into(),
            end: slot.end().into(),
            duration_minutes: i32::try_from(slot.minutes).unwrap_or(i32::MAX),
            room: None,
            reason_text: (!reason.is_empty()).then(|| reason.to_owned()),
            recurrence_group_id: None,
            recurrence_rule: None,
            created_via: None,
        }
    }
}

/// Whether this visit is the one that is about to be booked, with all that was chosen and typed for it.
fn is_same(visit: &AppointmentAnswer, new: &NewAppointment) -> bool {
    visit.patient_id == new.patient_id
        && visit.provider_id == new.provider_id
        && (visit.start, visit.end) == (new.start, new.end)
        && visit.kind.code == new.type_code
        && visit.reason_text == new.reason_text
}

/// What the next page says. It is what the API has recorded, and not what was chosen.
fn says(t: Language, visit: &AppointmentAnswer, patients: &Answer<Rows<PatientAnswer>>) -> Message {
    let time = clock::written(t, *visit.start);
    let kind = visit.kind.display.to_lowercase();
    let patients = patients.as_ref().ok();
    let patient = patients.and_then(|patients| find(patients, visit.patient_id));
    let text = match patient {
        Some(patient) => say!(
            t,
            "schedule.booking.toast.message",
            name = patient.name.full(),
            time = time,
            visitType = kind
        ),
        None => say!(
            t,
            "schedule.booking.toast.messageUnassigned",
            time = time,
            visitType = kind
        ),
    };
    Message::done(say!(t, "schedule.booking.toast.title"), text)
}

fn find(patients: &Rows<PatientAnswer>, id: Option<Uuid>) -> Option<&PatientAnswer> {
    patients.iter().find(|patient| Some(patient.id) == id)
}

/// The day, the panel, and the question over both.
fn page(visit: &Visit, form: &Form<'_, Booking>, asks: Asks<'_>) -> Answer {
    let wanted = &form.values.wanted;
    let limits = wanted.limits();
    let place = Place {
        slot: Some(asks.slot.to_string()),
    };
    let here = address(&address(&address(BOOK, asks.shown), &limits), &place);
    let panel = address(&address(FIND, asks.shown), &limits);
    // The sentence is in no address, so the way back sends it again.
    let back = if wanted.text.is_empty() && wanted.heard.is_empty() {
        Press::Open(&panel)
    } else {
        step("back")
    };
    let question = dialog(visit, form, &asks, back)?;
    let question = html! {
        (PostForm { live: &here, ..PostForm::new(visit.t, form, &here, question) })
    };
    finding::still_open(visit, asks.shown, asks.day, wanted, Some(question))
}

fn dialog(
    visit: &Visit,
    form: &Form<'_, Booking>,
    asks: &Asks<'_>,
    back: Press<'_>,
) -> Answer<Html> {
    let t = visit.t;
    let slot = asks.slot;
    let day = asks.day.as_ref().map_err(Failure::clone);
    let patients = asks.patients.as_ref().map_err(Failure::clone);
    let description = day.as_ref().map(|day| {
        let (start, end) = (clock::written(t, slot.start), clock::written(t, slot.end()));
        let with = day.with(t, slot.with);
        say!(
            t,
            "schedule.booking.description",
            start = start,
            end = end,
            provider = with
        )
    });
    let description = description.unwrap_or_default();
    let day = form.part(visit, say!(t, "schedule.day.subject"), day, |_| {
        Html::default()
    })?;
    let chosen = patients.as_ref().ok();
    let chosen = chosen.and_then(|patients| find(patients, form.values.patient_id));
    let label = chosen.map_or_else(
        || say!(t, "schedule.booking.title").to_owned(),
        |patient| {
            say!(
                t,
                "schedule.booking.submitNamed",
                name = patient.name.called()
            )
        },
    );
    let named = chosen.map(|patient| patient.id.to_string());
    let subject = say!(t, "patients.roster.subject");
    let is_missing = patients.is_err();
    let patient = form.part(visit, subject, patients, |patients| {
        choice(t, form, patients)
    })?;
    let fields = html! {
        (day)
        (kept(form, &form.values.wanted))
        @if is_missing { (field!(form.patient_id).hidden()) (patient) }
        div class="or-fd-form-grid" {
            @if !is_missing { (patient) }
            (Select {
                hint: say!(t, "schedule.booking.visitTypeHint"),
                ..field!(form.kind).select(
                    say!(t, "schedule.booking.visitType"),
                    KINDS.map(|(kind, _, display)| (kind, display)),
                )
            })
            (Input {
                hint: say!(t, "schedule.booking.reasonHint"),
                ..field!(form.reason_text).input(say!(t, "schedule.booking.reason"))
            })
        }
    };
    // It has to come after the fields, and stands above them.
    let mistakes = if asks.is_refused {
        form.summary(t)
    } else {
        Html::default()
    };
    Ok(html! {
        // Enter books nobody. It only draws the question again.
        (enter(FORM, "look"))
        (Modal {
            title: say!(t, "schedule.booking.title"),
            description: &description,
            width: ModalWidth::Form,
            close: Some(Control { label: say!(t, "common.close"), press: back }),
            body: Some(html! { (mistakes) (fields) }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "schedule.action.cancel"),
                    variant: ButtonVariant::Secondary,
                    press: back,
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: &label,
                    busy: say!(t, "schedule.booking.submitting"),
                    press: Press::SubmitAs { name: "named", value: named.as_deref().unwrap_or_default() },
                    disabled: named.is_none(),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    })
}

/// Who it is for. Only the first of them can be chosen, and when that is not everybody it is said.
fn choice(t: Language, form: &Form<'_, Booking>, patients: &Rows<PatientAnswer>) -> Html {
    let (shown, total) = (patients.len() as u64, patients.page.total);
    let hint = if shown < total {
        counted!(
            t,
            "patients.roster.windowOne",
            "patients.roster.windowOther",
            shown,
            total = t.number(total),
        )
    } else {
        String::new()
    };
    let options = patients.iter().map(|patient| {
        let mrn = format::mrn(&patient.mrn);
        (
            Some(patient.id),
            format!("{} ({mrn})", patient.name.listing()),
        )
    });
    html! {
        (Select {
            hint: &hint,
            ..field!(form.patient_id).select(say!(t, "schedule.booking.patient"), options)
        })
    }
}
