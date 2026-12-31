//! Finding a free time: a sentence, the fields that it fills in, and the first times that fit.
//!
//! The panel stands above the day. It is one form, and the buttons of the page send it, so that the sentence and what
//! somebody has put right in the fields are still there on the next day. What is typed is sent like a form and never
//! stands in an address, because it can have the name of a patient in it. The fields can stand in one. Whoever hides the
//! panel has them in the address of the day, and finds them as they were when they open it again.

use jiff::civil::Time;
use jiff::{SignedDuration, Timestamp};
use maud::{Html, html};
use openrunic_app_core::{
    Answer, Asked, Change, Form, Mistakes, PostForm, Reply, Visit, address, field, format, name,
};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use openrunic_ui::{
    Alert, AlertTone, Button, ButtonVariant, Card, Icon, Input, InputKind, Press, Tag,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::booking::{self, Slot};
use crate::clock::{self, later};
use crate::day::{ClinicDay, Shown, name};
use crate::request::{self, Edge, LENGTHS, Question, Reading};
use crate::schedule::{self, Beside, SCHEDULE};
use crate::{check_in, refused, step};

/// The address of the panel.
pub(crate) const FIND: &str = "/schedule/find";

/// The id of its form, and the beginning of the ids in it.
pub(crate) const FORM: &str = "find";

/// How long a visit is when nobody says anything else.
const LENGTH: u32 = 20;

/// The lengths to choose from.
const USUAL: [u32; 7] = [10, 15, 20, 30, 45, 60, 90];

/// Every ten minutes somebody can begin.
const EVERY: i64 = 10;

/// How many free times are shown.
const SHOWN: usize = 5;

/// What an address says about the time that somebody looks for: that of the panel, and that of the day while the panel is
/// hidden.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Limits {
    pub with: Option<Uuid>,
    pub length: Option<u32>,
    pub not_before: Option<String>,
    pub not_after: Option<String>,
    /// The day of [`Wanted::asked`]. The sentence stands in no address, and without this the times of the wrong day would
    /// be offered once it is gone.
    pub asked: Option<Day>,
}

impl Limits {
    /// The same in a form that leads to an address, as with [`Shown::hidden`].
    pub fn hidden(&self) -> Html {
        let form = Form::new(self);
        html! {
            @if self.with.is_some() { (field!(form.with).hidden()) }
            @if self.length.is_some() { (field!(form.length).hidden()) }
            @if self.not_before.is_some() { (field!(form.not_before).hidden()) }
            @if self.not_after.is_some() { (field!(form.not_after).hidden()) }
            @if self.asked.is_some() { (field!(form.asked).hidden()) }
        }
    }
}

/// What stands in the form.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Wanted {
    pub text: String,
    /// The sentence that was read last. A name or an hour that it leaves open is found in it again on every page.
    pub heard: String,
    /// The clinician that was chosen when it was read. Whoever has chosen another one since has answered the question.
    pub heard_with: Option<Uuid>,
    /// The day that it named while another one was shown, until somebody has said which of them is meant.
    pub asked: Option<Day>,
    pub with: Option<Uuid>,
    pub length: u32,
    pub not_before: String,
    pub not_after: String,
    /// The filters in the top bar belong to this form as well.
    facility: Option<Uuid>,
    provider: Option<Uuid>,
    /// What was pressed: another day, a visit, a free time, or one of the buttons.
    day: Option<Day>,
    visit: Option<Uuid>,
    slot: Option<String>,
    step: Step,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    /// Nothing in particular, or somebody is still typing.
    #[default]
    Look,
    /// Enter, wherever the cursor is.
    Enter,
    Read,
    Keep,
    WalkIn,
    CheckIn,
}

impl Default for Wanted {
    fn default() -> Self {
        Self {
            text: String::new(),
            heard: String::new(),
            heard_with: None,
            asked: None,
            with: None,
            length: LENGTH,
            not_before: String::new(),
            not_after: String::new(),
            facility: None,
            provider: None,
            day: None,
            visit: None,
            slot: None,
            step: Step::Look,
        }
    }
}

impl From<Limits> for Wanted {
    fn from(limits: Limits) -> Self {
        Self {
            with: limits.with,
            // Nobody comes for no time at all, whatever somebody has mistyped in an address.
            length: limits
                .length
                .filter(|minutes| LENGTHS.contains(minutes))
                .unwrap_or(LENGTH),
            not_before: limits.not_before.unwrap_or_default(),
            not_after: limits.not_after.unwrap_or_default(),
            asked: limits.asked,
            ..Self::default()
        }
    }
}

impl Wanted {
    /// What of it can stand in an address. What was typed in place of a time cannot, because it can be anything.
    pub fn limits(&self) -> Limits {
        Limits {
            with: self.with,
            length: (self.length != LENGTH).then_some(self.length),
            not_before: time(&self.not_before).map(written),
            not_after: time(&self.not_after).map(written),
            asked: self.asked,
        }
    }

    /// What is shown now that something was pressed.
    fn shown(&self, before: &Shown) -> Shown {
        Shown {
            day: self.day.or(before.day),
            facility: self.facility.or(before.facility),
            provider: self.provider,
            visit: self.visit.or(before.visit),
        }
    }

    /// Reads the sentence and fills in the fields. What it does not mention stays as it is there, unless that would leave
    /// no time at all.
    fn read(&mut self, t: Language, day: &ClinicDay) {
        self.heard.clone_from(&self.text);
        let reading = self.reading(t, day);
        let edge = |edge, before: &mut String| match edge {
            Edge::Unsaid => {}
            Edge::Open => before.clear(),
            Edge::At(time) => *before = written(time),
        };
        edge(reading.not_before, &mut self.not_before);
        edge(reading.not_after, &mut self.not_after);
        // "After 2 pm" is no correction of "in the morning". It asks for another time, and the noon that was read before
        // would leave none.
        if time(&self.not_after).is_some_and(|end| time(&self.not_before) >= Some(end)) {
            match (reading.not_before, reading.not_after) {
                (Edge::At(_), Edge::Unsaid) => self.not_after.clear(),
                (Edge::Unsaid, Edge::At(_)) => self.not_before.clear(),
                _ => {}
            }
        }
        self.with = reading.with.or(self.with);
        self.length = reading.minutes.unwrap_or(self.length);
        self.heard_with = self.with;
        // Which day is meant stays open until somebody says it, whatever else is corrected meanwhile.
        if let Some(asked) = reading.day {
            self.asked = (asked != day.day).then_some(asked);
        }
    }

    /// What the sentence said that was read last.
    fn reading(&self, t: Language, day: &ClinicDay) -> Reading {
        let clinicians = day.bookable().map(|known| (known.id, name(t, Some(known))));
        let clinicians: Vec<(Uuid, String)> = clinicians.collect();
        let clinicians = clinicians.iter().map(|(id, name)| (*id, name.as_str()));
        request::read(t, &self.heard, day.today, clinicians)
    }

    fn check(&self, t: Language) -> Mistakes {
        let mut mistakes = Mistakes::default();
        let is_wrong = |text: &str| !text.is_empty() && time(text).is_none();
        let unreadable = say!(t, "schedule.findAvailable.field.timeUnreadable");
        if is_wrong(&self.not_before) {
            mistakes.at(name!(self.not_before), unreadable);
        }
        if is_wrong(&self.not_after) {
            mistakes.at(name!(self.not_after), unreadable);
        }
        mistakes
    }
}

/// A time as a field for a time has it, which is the same in every language.
fn written(time: Time) -> String {
    time.strftime("%H:%M").to_string()
}

fn time(text: &str) -> Option<Time> {
    Time::strptime("%H:%M", text).ok()
}

/// The first times at which somebody can come.
pub(crate) fn free(day: &ClinicDay, wanted: &Wanted) -> Vec<Slot> {
    if day.day < day.today {
        return Vec::new();
    }
    let open = day.open();
    let at = |text: &str| time(text).map(|time| clock::moment(day.day, time));
    let now = day.is_today().then_some(day.now);
    let earliest = at(&wanted.not_before).max(now).unwrap_or(open.start);
    let latest = at(&wanted.not_after).unwrap_or(open.end).min(open.end);
    let minutes = SignedDuration::from_mins(i64::from(wanted.length));
    let starts: Vec<Timestamp> = (0..)
        .map(|step| later(open.start, SignedDuration::from_mins(EVERY * step)))
        .take_while(|start| later(*start, minutes) <= latest)
        .filter(|start| *start >= earliest)
        .collect();
    // Whoever cannot be chosen in the field is not looked for. It says that anybody will do, and so do the times.
    let with = wanted
        .with
        .filter(|with| day.bookable().any(|known| known.id == *with));
    let is_meant = |id: Uuid| with.is_none_or(|with| with == id);
    let clinicians = day.bookable().filter(|known| is_meant(known.id));
    let mut free: Vec<Slot> = clinicians
        .flat_map(|known| {
            let slot = |start: &Timestamp| Slot::new(known.id, *start, wanted.length);
            starts.iter().map(slot)
        })
        .filter(|slot| slot.is_free(day))
        .collect();
    free.sort_by_key(|slot| (slot.start, slot.with));
    free.truncate(SHOWN);
    free
}

pub(crate) async fn open(
    visit: Visit,
    Asked(shown): Asked<Shown>,
    Asked(limits): Asked<Limits>,
) -> Answer {
    let day = ClinicDay::read_to_book(&visit, &shown).await;
    still_open(&visit, &shown, day, &Wanted::from(limits), None)
}

pub(crate) async fn search(
    Asked(before): Asked<Shown>,
    mut change: Change<Wanted>,
) -> Answer<Reply> {
    let t = change.t;
    let shown = change.values.shown(&before);
    let day = ClinicDay::read_to_book(&change, &shown).await;
    let wanted = &mut change.values;
    let is_new = wanted.text != wanted.heard;
    match (wanted.step, &day) {
        (Step::Read, Ok(day)) => wanted.read(t, day),
        (Step::Enter, Ok(day)) if is_new => wanted.read(t, day),
        (Step::Keep, _) => wanted.asked = None,
        // Whoever turns to another day has seen which one is shown.
        _ if wanted.day.is_some() => wanted.asked = None,
        _ => {}
    }
    let wanted = &change.values;
    let slot = match (&day, &wanted.slot) {
        (Ok(day), Some(slot)) => Slot::sent(slot).filter(|slot| slot.is_free(day)),
        (Ok(day), None) if wanted.step == Step::WalkIn => booking::first_free(day),
        _ => None,
    };
    if let Some(slot) = slot {
        let page = booking::question(&change, &shown, day, wanted, slot).await?;
        return change.ask(page);
    }
    if wanted.step == Step::CheckIn {
        return change.ask(check_in::over(&change, &shown, day, wanted)?);
    }
    // The time that was pressed was free when the page was drawn.
    let is_taken = day.is_ok() && wanted.slot.is_some();
    let mistakes = if is_taken {
        refused(say!(t, "schedule.findAvailable.taken"))
    } else {
        wanted.check(t)
    };
    let is_looking =
        wanted.step == Step::Look && wanted.day.is_none() && wanted.visit.is_none() && !is_taken;
    if is_looking {
        let form = change.form_so_far(&mistakes).named(FORM);
        return change.ask(page(&change, &shown, day, &form, None)?);
    }
    let form = change.form(&mistakes).named(FORM);
    let page = page(&change, &shown, day, &form, None)?;
    if mistakes.is_empty() {
        change.ask(page)
    } else {
        change.again(&mistakes, page)
    }
}

/// The day with the search as somebody has left it, and with a question over both when there is one.
pub(crate) fn still_open(
    visit: &Visit,
    shown: &Shown,
    day: Answer<ClinicDay>,
    wanted: &Wanted,
    question: Option<Html>,
) -> Answer {
    // The program in the browser takes a form that nobody has sent yet for another one than the same form afterwards.
    let none = Mistakes::default();
    let form = Form::sent(wanted, &none).named(FORM);
    page(visit, shown, day, &form, question)
}

/// The day with the panel above it, and with a question over both when there is one.
pub(crate) fn page(
    visit: &Visit,
    shown: &Shown,
    day: Answer<ClinicDay>,
    form: &Form<'_, Wanted>,
    question: Option<Html>,
) -> Answer {
    let beside = Beside {
        search: Some(panel(visit.t, shown, day.as_ref().ok(), form)),
        question,
        ..Beside::default()
    };
    schedule::page(visit, shown, day, beside)
}

fn panel(t: Language, shown: &Shown, day: Option<&ClinicDay>, form: &Form<'_, Wanted>) -> Html {
    let wanted = form.values;
    let ask = html! {
        div class="or-slot-request__ask" {
            (Input {
                hint: say!(t, "schedule.findAvailable.ask.hint"),
                ..field!(form.text).input(say!(t, "schedule.findAvailable.ask.label"))
            })
            (Button {
                label: say!(t, "schedule.findAvailable.ask.read"),
                icon: Some(Icon::TextSearch),
                variant: ButtonVariant::Secondary,
                press: step("read"),
                ..Button::default()
            })
        }
        (dictation(t))
        // The program in the browser takes a form for another one when a field of the type `hidden` in it has changed,
        // or its address. It would give the sentence back with the cursor in front of it, and without what somebody has
        // typed in the meantime.
        @for (name, value) in [
            ("heard", wanted.heard.clone()),
            ("heardWith", wanted.heard_with.map(|id| id.to_string()).unwrap_or_default()),
            ("asked", wanted.asked.map(|day| day.to_string()).unwrap_or_default()),
        ] {
            input name=(name) value=(value) hidden;
        }
    };
    let body = match day {
        Some(day) => html! {
            (ask)
            (fields(t, day, form))
            (questions(t, day, wanted))
        },
        // Without the day there is nothing to choose from and no time to show, and what was chosen is kept.
        None => html! {
            (ask)
            (field!(form.with).hidden())
            (field!(form.length).hidden())
            (field!(form.not_before).hidden())
            (field!(form.not_after).hidden())
            (field!(form.provider).hidden())
        },
    };
    let site = day.and_then(|day| day.site.as_ref());
    let facility = site.map(|site| site.id).or(shown.facility);
    let here = address(FIND, &Shown { facility, ..*shown });
    let minutes = t.number(wanted.length);
    html! {
        (Card {
            overline: say!(t, "schedule.findAvailable.overline"),
            title: &say!(t, "schedule.findAvailable.title", minutes = minutes),
            id: "find-available-panel",
            body: html! {
                (PostForm { live: &here, class: "or-slot-request", ..PostForm::new(t, form, &here, body) })
            },
            footer: Some(html! {
                (Button {
                    label: say!(t, "schedule.findAvailable.hide"),
                    icon: Some(Icon::X),
                    variant: ButtonVariant::Ghost,
                    press: Press::Open(&address(&address(SCHEDULE, shown), &wanted.limits())),
                    ..Button::default()
                })
            }),
            ..Card::default()
        })
    }
}

/// The panel behind a question, which is on its way with it. The form of the question calls it `wanted`.
pub(crate) fn kept<'a, V>(form: &Form<'a, V>, wanted: &'a Wanted) -> Html {
    html! {
        (form.field("wanted.text", &wanted.text).hidden())
        (form.field("wanted.heard", &wanted.heard).hidden())
        (form.field("wanted.heardWith", &wanted.heard_with).hidden())
        (form.field("wanted.asked", &wanted.asked).hidden())
        (form.field("wanted.with", &wanted.with).hidden())
        (form.field("wanted.length", &wanted.length).hidden())
        (form.field("wanted.notBefore", &wanted.not_before).hidden())
        (form.field("wanted.notAfter", &wanted.not_after).hidden())
    }
}

/// The button that Enter presses, which is the first one of a form wherever it stands on the page. It is for the key
/// alone: nobody sees it, and the Tab key does not stop there.
pub(crate) fn enter(form: &str, value: &str) -> Html {
    html! {
        button class="or-visually-hidden" type="submit" form=(form) name="step" value=(value) tabindex="-1"
            aria-hidden="true" {}
    }
}

fn fields(t: Language, day: &ClinicDay, form: &Form<'_, Wanted>) -> Html {
    let any = (
        None,
        say!(t, "schedule.findAvailable.field.anyProvider").to_owned(),
    );
    let clinicians = day
        .bookable()
        .map(|known| (Some(known.id), name(t, Some(known))));
    let mut lengths = USUAL.to_vec();
    if !lengths.contains(&form.values.length) {
        lengths.push(form.values.length);
        lengths.sort_unstable();
    }
    let lengths = lengths.into_iter().map(|minutes| {
        let written = t.number(minutes);
        (
            minutes,
            say!(t, "schedule.findAvailable.field.minutes", minutes = written),
        )
    });
    let zone = say!(t, "schedule.findAvailable.clinicTime", zone = clock::ZONE);
    html! {
        div class="or-fd-form-grid" {
            (field!(form.with).select(
                say!(t, "schedule.findAvailable.field.provider"),
                [any].into_iter().chain(clinicians),
            ))
            (field!(form.length).select(say!(t, "schedule.findAvailable.field.duration"), lengths))
            (Input {
                kind: InputKind::Time,
                hint: &zone,
                ..field!(form.not_before).input(say!(t, "schedule.findAvailable.field.notBefore"))
            })
            (Input {
                kind: InputKind::Time,
                hint: &zone,
                ..field!(form.not_after).input(say!(t, "schedule.findAvailable.field.notAfter"))
            })
        }
    }
}

/// What the sentence leaves open, and then the free times, or which day is meant.
fn questions(t: Language, day: &ClinicDay, wanted: &Wanted) -> Html {
    let reading = wanted.reading(t, day);
    let hour = |hour: u32, edge, now: &str| {
        // Another time in the field is the answer.
        let Edge::At(time) = edge else { return None };
        (written(time) == now).then(|| {
            let (hour, time) = (t.number(hour), t.time(time));
            say!(
                t,
                "schedule.findAvailable.ask.meridiem",
                hour = hour,
                time = time
            )
        })
    };
    let open = reading
        .questions
        .iter()
        .filter_map(|question| match question {
            Question::With(ids) => (wanted.with == wanted.heard_with).then(|| {
                let names: Vec<String> = ids.iter().map(|id| day.with(t, *id)).collect();
                say!(
                    t,
                    "schedule.findAvailable.ask.providerAmbiguous",
                    names = names.join(", ")
                )
            }),
            Question::NotBefore(said) => hour(*said, reading.not_before, &wanted.not_before),
            Question::NotAfter(said) => hour(*said, reading.not_after, &wanted.not_after),
        });
    let other = wanted.asked.filter(|asked| *asked != day.day);
    html! {
        @for question in open {
            (Alert {
                title: say!(t, "schedule.findAvailable.ask.checkTitle"),
                message: &question,
                ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
            })
        }
        @if let Some(asked) = other {
            (which_day(t, asked, day.day))
        } @else {
            (slots(t, day, wanted))
        }
    }
}

fn which_day(t: Language, asked: Day, shown: Day) -> Html {
    let (day, asked) = (asked.to_string(), format::date(t, asked));
    let shown = format::date(t, shown);
    html! {
        div class="or-slot-request__day" {
            p class="or-body" {
                (say!(t, "schedule.findAvailable.ask.otherDay", asked = &asked, shown = &shown))
            }
            (Button {
                label: &say!(t, "schedule.findAvailable.ask.showDay", date = &asked),
                icon: Some(Icon::Calendar),
                press: Press::SubmitAs { name: "day", value: &day },
                ..Button::default()
            })
            (Button {
                label: &say!(t, "schedule.findAvailable.ask.keepDay", date = &shown),
                variant: ButtonVariant::Ghost,
                press: step("keep"),
                ..Button::default()
            })
        }
    }
}

fn slots(t: Language, day: &ClinicDay, wanted: &Wanted) -> Html {
    let free = free(day, wanted);
    if free.is_empty() {
        let minutes = t.number(wanted.length);
        return html! {
            p class="or-body" { (say!(t, "schedule.findAvailable.none", minutes = minutes)) }
        };
    }
    html! {
        ul class="or-slots" {
            @for slot in &free {
                @let (time, with) = (clock::written(t, slot.start), day.with(t, slot.with));
                li class="or-slots__item" {
                    // Whoever backs out of the question goes on at the time that opened it, which is found by its `id`.
                    (Button {
                        id: &format!("slot-{slot}"),
                        name: &say!(t, "schedule.findAvailable.book", time = &time, provider = &with),
                        content: Some(html! { span class="or-mono" { (time) } }),
                        icon: Some(Icon::CalendarPlus),
                        variant: ButtonVariant::Secondary,
                        press: Press::SubmitAs { name: "slot", value: &slot.to_string() },
                        ..Button::default()
                    })
                    (Tag { label: &with, ..Tag::default() })
                }
            }
        }
    }
}

/// Says the sentence instead of typing it. The words land in the field, where somebody can put right a name that was
/// heard wrongly before the sentence is read. The browser program shows it where the device writes by itself.
fn dictation(t: Language) -> Html {
    html! {
        div class="or-dictation" data-dictate={ "#" (FORM) "-text" } hidden
            data-hint=(say!(t, "schedule.findAvailable.dictation.hint"))
            data-starting=(say!(t, "assistant.dictation.starting"))
            data-listening=(say!(t, "schedule.findAvailable.dictation.listening"))
            data-denied=(say!(t, "schedule.findAvailable.dictation.denied"))
            data-no-speech=(say!(t, "schedule.findAvailable.dictation.noSpeech"))
            data-no-audio=(say!(t, "schedule.findAvailable.dictation.noAudio"))
            data-off-device=(say!(t, "schedule.findAvailable.dictation.offDevice"))
            data-failed=(say!(t, "schedule.findAvailable.dictation.failed"))
            data-no-language=(say!(t, "assistant.dictation.noLanguage"))
            data-not-installed=(say!(t, "assistant.dictation.notInstalled")) {
            div class="or-dictation__live" {
                (Button {
                    label: say!(t, "schedule.findAvailable.dictation.speak"),
                    icon: Some(Icon::Mic),
                    variant: ButtonVariant::Secondary,
                    press: Press::Part("start"),
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "assistant.dictation.stop"),
                    icon: Some(Icon::Square),
                    variant: ButtonVariant::Secondary,
                    press: Press::Part("stop"),
                    ..Button::default()
                })
                output class="or-caption or-dictation__status" data-part="status" {}
            }
            p class="or-caption or-dictation__heard" data-part="heard" hidden {}
            p class="or-caption" data-part="note" {}
        }
    }
}
