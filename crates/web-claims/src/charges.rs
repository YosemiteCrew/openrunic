//! The fee sheet of a visit: what was done, which diagnosis pays for it, and handing it over as a claim.
//!
//! Everything on it is stored as soon as a button is pressed. What is typed is in the form until then, and every button
//! saves it first.

use jiff::SignedDuration;
use jiff::tz::Offset;
use maud::{Html, html};
use openrunic_api_claims::charges::{
    ChargeAnswer, ChargeChange, ChargeDetails, ChargeVoid, NewCharge,
};
use openrunic_api_claims::claims::{
    ClaimAnswer, ClaimFields, ClaimOutcome, ClaimSource, NewClaim, NewClaimLine,
};
use openrunic_api_claims::path;
use openrunic_api_clinical::encounters::{EncounterAnswer, EncounterQuery};
use openrunic_api_clinical::path::{ENCOUNTERS, encounter};
use openrunic_app_core::format::{self, Money};
use openrunic_app_core::{
    Answer, Asked, Change, Command, FailureKind, Form, Message as Told, Mistakes, Page, PostForm,
    Reply, Tone, Visit, address, field, rows,
};
use openrunic_database::tables::clinical::EncounterStatus;
use openrunic_database::tables::financial::{ClaimFrequency, ClaimStatus};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Choice, Column, Control, EmptyState, Icon,
    IconButton, Input, InputKind, Modal, ModalWidth, Press, Select, Size, Table, Tag,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::fee_sheet::{FeeSheet, Finding, Line, POINTERS, is_removed, pointer};
use crate::names::Names;
use crate::picker::{self, Code};
use crate::shared::{action, cents, dollars, enter, totals};

/// The address of the fee sheets.
pub(crate) const CHARGES: &str = "/billing/charges";

/// The id of the form around the sheet, and the beginning of the ids in it.
const SHEET: &str = "sheet";

/// What is stored with a charge that somebody took off the sheet.
const REMOVED: &str = "Removed on the fee sheet";

/// The modifiers that an office needs. The codes are the payers', and so are the words for them.
const MODIFIERS: [(&str, &str); 4] = [
    ("25", "25 significant, separate service"),
    ("59", "59 distinct procedure"),
    ("76", "76 repeat by same provider"),
    ("95", "95 telehealth"),
];

/// What the address of a fee sheet says.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// The visit whose charges it has. Without one it is the first visit of today.
    visit: Option<Uuid>,
    /// Whether the claim that was made from it is being corrected.
    correct: Option<bool>,
    /// Whether it asks about marking the visit ready.
    confirm: Option<bool>,
}

/// The address of the fee sheet of a visit, open for a correction although there is a claim for it.
pub(crate) fn correction(visit: Uuid) -> String {
    let shown = Shown {
        visit: Some(visit),
        correct: Some(true),
        confirm: None,
    };
    address(CHARGES, &shown)
}

/// What the page sends.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Sheet {
    visit: Option<Uuid>,
    correct: Option<bool>,
    lines: Vec<Line>,
    /// What a code is looked for with.
    pub(crate) q: String,
    pub(crate) code: String,
    pub(crate) display: String,
    pub(crate) price: String,
    step: Step,
}

impl Sheet {
    fn is_correction(&self) -> bool {
        self.correct == Some(true)
    }
}

/// Which button it was, and which charge or diagnosis it stands for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(try_from = "String")]
enum Step {
    /// Show what was typed, with what it comes to.
    #[default]
    Look,
    Save,
    /// Ask whether to mark the visit ready.
    Ask,
    /// Mark it ready.
    Ready,
    /// Capture a charge with one of the codes that are offered.
    Add(String),
    /// Capture one with the code that was typed.
    Write,
    /// Let the diagnosis at this place pay for this charge.
    Link(Uuid, i32),
    Unlink(Uuid, i32),
    Remove(Uuid),
    Restore(Uuid),
}

impl TryFrom<String> for Step {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let (step, what) = text.split_once(' ').unwrap_or((&text, ""));
        let charge = || what.parse().ok();
        let link = || {
            let (charge, place) = what.split_once(' ')?;
            Some((charge.parse().ok()?, place.parse().ok()?))
        };
        let read = match step {
            "look" => Some(Self::Look),
            "save" => Some(Self::Save),
            "ask" => Some(Self::Ask),
            "ready" => Some(Self::Ready),
            "add" => Some(Self::Add(what.to_owned())),
            "write" => Some(Self::Write),
            "link" => link().map(|(charge, place)| Self::Link(charge, place)),
            "unlink" => link().map(|(charge, place)| Self::Unlink(charge, place)),
            "remove" => charge().map(Self::Remove),
            "restore" => charge().map(Self::Restore),
            _ => None,
        };
        read.ok_or_else(|| format!("there is no step {text}"))
    }
}

const fn step(value: &str) -> Press<'_> {
    let name = "step";
    Press::SubmitAs { name, value }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let asks = shown.confirm == Some(true);
    let sheet = Sheet {
        visit: shown.visit,
        correct: shown.correct,
        step: if asks { Step::Ask } else { Step::Look },
        ..Sheet::default()
    };
    page(&visit, &sheet, &Mistakes::default()).await
}

pub(crate) async fn act(change: Change<Sheet>) -> Answer<Reply> {
    let sent = &change.values;
    let none = Mistakes::default();
    let Some(id) = sent.visit.filter(|_| sent.step != Step::Look) else {
        return change.ask(page(&change, sent, &none).await?);
    };
    let sheet = FeeSheet::of(&change, visited(&change, id).await?).await?;
    match carry_out(&change, &sheet).await {
        Ok(Some(told)) => {
            let shown = Shown {
                visit: Some(id),
                correct: sent.correct.filter(|_| sent.step != Step::Ready),
                confirm: None,
            };
            change.done(address(CHARGES, &shown), told)
        }
        // Linking a diagnosis is seen where it was done, so nothing else says it. It can be sent twice without harm.
        Ok(None) => change.ask(page(&change, sent, &none).await?),
        Err(mistakes) => change.again(&mistakes, page(&change, sent, &mistakes).await?),
    }
}

/// Does what the button says, after everything that was typed is saved.
async fn carry_out(change: &Change<Sheet>, sheet: &FeeSheet) -> Result<Option<Told>, Mistakes> {
    let (t, sent) = (change.t, &change.values);
    if sheet.is_locked(sent.is_correction()) {
        return Err(whole(say!(t, "billing.charges.mistake.locked")));
    }
    keep(change, sheet).await?;
    let find = |id: Uuid, removed: bool| {
        let mut charges = sheet.charges.iter();
        let found = charges.find(|charge| charge.id == id && is_removed(charge) == removed);
        found.ok_or_else(|| whole(say!(t, "billing.charges.mistake.gone")))
    };
    let info = |title: String, text: &str| Told {
        tone: Tone::Info,
        ..Told::done(title, text)
    };
    let told = match &sent.step {
        Step::Look => return Ok(None),
        Step::Save => Told::done(say!(t, "billing.charges.toast.saved"), ""),
        Step::Ask => {
            let sheet = FeeSheet::of(change, sheet.encounter.clone()).await?;
            blocked(t, &sheet)?;
            return Ok(None);
        }
        Step::Ready => bill(change, sheet).await?,
        Step::Add(code) => {
            let codes = picker::codes(change).await?;
            let code = codes.into_iter().find(|one| one.code == *code);
            let code = code.ok_or_else(|| whole(say!(t, "billing.charges.mistake.code")))?;
            let title = say!(t, "billing.charges.toast.added", code = code.code);
            capture(change, sheet, code).await?;
            info(title, say!(t, "billing.charges.toast.addedMessage"))
        }
        Step::Write => {
            let code = written(t, sent)?;
            let title = say!(t, "billing.charges.toast.added", code = code.code);
            capture(change, sheet, code).await?;
            info(title, say!(t, "billing.charges.toast.addedMessage"))
        }
        Step::Link(id, place) | Step::Unlink(id, place) => {
            let charge = find(*id, false)?;
            let mut pointers = sheet.justified_by(charge);
            pointers.retain(|one| one != place);
            if matches!(sent.step, Step::Link(..)) {
                if pointers.len() >= POINTERS {
                    let code = &charge.code;
                    return Err(whole(&say!(
                        t,
                        "billing.charges.mistake.pointers",
                        code = code
                    )));
                }
                pointers.push(*place);
            }
            let linked = ChargeChange {
                details: ChargeDetails {
                    diagnosis_pointers: Some(pointers),
                    ..ChargeDetails::default()
                },
                ..ChargeChange::default()
            };
            let _: ChargeAnswer = change.patch(&path::charge(id), &linked).await?;
            return Ok(None);
        }
        Step::Remove(id) => {
            let void = ChargeVoid {
                void_reason: REMOVED.to_owned(),
            };
            let there = path::void_charge(find(*id, false)?.id);
            let _: ChargeAnswer = change.post(&there, &void).await?;
            info(
                say!(t, "billing.charges.toast.removed").to_owned(),
                say!(t, "billing.charges.toast.removedMessage"),
            )
        }
        Step::Restore(id) => {
            let _: ChargeAnswer = change
                .post(path::CHARGES, &once_more(find(*id, true)?))
                .await?;
            info(say!(t, "billing.charges.toast.restored").to_owned(), "")
        }
    };
    Ok(Some(told))
}

/// Something that is wrong with the sheet and not with one of its fields.
fn whole(what: &str) -> Mistakes {
    let mut mistakes = Mistakes::default();
    mistakes.at("step", what);
    mistakes
}

/// Saves the units and the modifiers that were typed, so that no button loses them.
async fn keep(change: &Change<Sheet>, sheet: &FeeSheet) -> Result<(), Mistakes> {
    let t = change.t;
    let mut mistakes = Mistakes::default();
    let mut changes = Vec::new();
    let lines = lines(sheet, &change.values);
    for (place, (charge, line)) in sheet.kept().zip(&lines).enumerate() {
        // Whoever takes a line off the sheet does not have to put its units right before.
        if change.values.step == Step::Remove(charge.id) {
            continue;
        }
        match line.change(charge) {
            Ok(Some(_)) if line.is_outdated(charge) => {
                let (units, modifier) = (units_of(t, charge), modifiers_of(t, charge));
                mistakes.at(
                    format!("lines.{place}.units"),
                    say!(
                        t,
                        "billing.charges.mistake.changed",
                        units = units,
                        modifier = modifier,
                    ),
                );
            }
            Ok(what) => changes.extend(what.map(|what| (charge.id, what))),
            Err(message) => mistakes.at(format!("lines.{place}.units"), t.text(message)),
        }
    }
    // A code that nobody has added yet is not saved by any other button. It would be gone from the page that follows, and
    // a claim would go out without it.
    let sent = &change.values;
    let typed = [&sent.code, &sent.display, &sent.price];
    let is_typed = typed.iter().any(|text| !text.trim().is_empty());
    if is_typed && sent.step != Step::Write {
        mistakes.at("code", say!(t, "billing.charges.mistake.notAdded"));
    }
    if !mistakes.is_empty() {
        return Err(mistakes);
    }
    for (id, what) in changes {
        let _: ChargeAnswer = change.patch(&path::charge(id), &what).await?;
    }
    Ok(())
}

/// The lines as they stand in the form. One that nobody has typed into is as the API has it by now, and so is one that the
/// form does not have yet, because somebody else has added it.
fn lines(sheet: &FeeSheet, sent: &Sheet) -> Vec<Line> {
    let is_locked = sheet.is_locked(sent.is_correction());
    let typed = |charge: &ChargeAnswer| {
        let mut lines = sent.lines.iter().filter(|_| !is_locked);
        let line = lines.find(|line| line.charge == Some(charge.id))?;
        line.is_typed().then(|| line.clone())
    };
    let kept = sheet.kept();
    kept.map(|charge| typed(charge).unwrap_or_else(|| Line::of(charge)))
        .collect()
}

/// The code that somebody typed, or what is wrong with it.
fn written(t: Language, sent: &Sheet) -> Result<Code, Mistakes> {
    let mut mistakes = Mistakes::default();
    let (code, display) = (sent.code.trim(), sent.display.trim());
    if code.is_empty() {
        mistakes.at("code", say!(t, "billing.charges.mistake.code"));
    }
    if display.is_empty() {
        mistakes.at("display", say!(t, "billing.charges.mistake.display"));
    }
    match cents(&sent.price).and_then(|cents| i32::try_from(cents).ok()) {
        Some(cents) if mistakes.is_empty() => Ok(Code {
            code: code.to_owned(),
            system: String::new(),
            display: display.to_owned(),
            cents,
        }),
        Some(_) => Err(mistakes),
        None => {
            mistakes.at("price", say!(t, "billing.charges.mistake.price"));
            Err(mistakes)
        }
    }
}

/// Puts one unit of something on the sheet.
async fn capture(change: &Change<Sheet>, sheet: &FeeSheet, code: Code) -> Result<(), Mistakes> {
    let visit = &sheet.encounter;
    let charge = NewCharge {
        facility_id: visit.facility_id,
        encounter_id: visit.id,
        patient_id: visit.patient_id,
        code: code.code,
        display: code.display,
        unit_price_cents: code.cents,
        total_price_cents: code.cents,
        rendering_provider_id: visit.provider_id,
        service_date: visit.started_at.day(),
        status: None,
        void_reason: None,
        details: ChargeDetails {
            code_system: Some(code.system).filter(|system| !system.is_empty()),
            ..ChargeDetails::default()
        },
    };
    let _: ChargeAnswer = change.post(path::CHARGES, &charge).await?;
    Ok(())
}

/// The same charge as one that was removed.
fn once_more(charge: &ChargeAnswer) -> NewCharge {
    NewCharge {
        facility_id: charge.facility_id,
        encounter_id: charge.encounter_id,
        patient_id: charge.patient_id,
        code: charge.code.clone(),
        display: charge.display.clone(),
        unit_price_cents: charge.unit_price_cents,
        total_price_cents: charge.total_price_cents,
        rendering_provider_id: charge.rendering_provider_id,
        service_date: charge.service_date,
        status: None,
        void_reason: None,
        details: ChargeDetails {
            code_system: Some(charge.code_system.clone()),
            modifiers: Some(charge.modifiers.clone()),
            units: Some(charge.units),
            diagnosis_pointers: Some(charge.diagnosis_pointers.clone()),
            supervising_provider_id: charge.supervising_provider_id,
            place_of_service_code: charge.place_of_service_code.clone(),
        },
    }
}

/// Refuses a sheet that no payer would take.
fn blocked(t: Language, sheet: &FeeSheet) -> Result<(), Mistakes> {
    let findings = sheet.findings(t, &[]);
    let blocking = findings.iter().filter(|finding| finding.blocks).count();
    if blocking == 0 {
        return Ok(());
    }
    Err(whole(&counted!(
        t,
        "billing.charges.hint.blocking.one",
        "billing.charges.hint.blocking.other",
        blocking,
    )))
}

/// Makes a claim from the sheet as it is stored now.
///
/// When a draft is corrected, it is voided first, because a claim cannot be changed. Whoever comes second is refused
/// there, so one sheet never makes two claims that way. If the new one then fails, the sheet has no claim and can be
/// marked ready again.
///
/// The API takes a second claim for a visit. So of two people who mark it ready at the same moment, or one who presses
/// twice, the one whose claim came later finds the other and takes theirs back.
async fn bill(change: &Change<Sheet>, sheet: &FeeSheet) -> Result<Told, Mistakes> {
    let t = change.t;
    let sheet = FeeSheet::of(change, sheet.encounter.clone()).await?;
    if sheet.is_locked(change.values.is_correction()) {
        return Err(whole(say!(t, "billing.charges.mistake.locked")));
    }
    blocked(t, &sheet)?;
    let Some(coverage) = &sheet.coverage else {
        return Err(whole(say!(t, "billing.scrub.finding.noInsurance")));
    };
    let draft = sheet.draft();
    if let Some(draft) = draft {
        void(change, draft.id).await?;
    }
    // The payer has to be told which claim this one takes the place of.
    let replaced = draft.and_then(|draft| draft.prior_claim_id);
    let replaced = replaced.or_else(|| sheet.unreplaced().map(|claim| claim.id));
    // The claim has no gaps where a diagnosis turned out to be wrong, so a place on it can be another than on the sheet.
    let diagnoses: Vec<_> = sheet.diagnoses().collect();
    let on_claim = |place: i32| {
        let mut places = (1..).zip(&diagnoses);
        let found = places.find(|(_, (on_sheet, _))| *on_sheet == place)?;
        Some(found.0)
    };
    let claim = NewClaim {
        claim: ClaimFields {
            patient_id: sheet.encounter.patient_id,
            encounter_id: sheet.encounter.id,
            coverage_id: coverage.id,
            payer_id: coverage.payer_id,
            status: None,
            frequency: replaced.map(|_| ClaimFrequency::Replacement),
            diagnosis_codes: diagnoses.iter().map(|(_, one)| one.code.clone()).collect(),
            total_charged_cents: None,
            secondary_of_id: None,
            prior_claim_id: replaced,
            control_numbers: None,
            snapshot: None,
        },
        lines: (1..)
            .zip(sheet.kept())
            .map(|(sequence, charge)| {
                let places = sheet.justified_by(charge).into_iter();
                NewClaimLine {
                    diagnosis_pointers: Some(places.filter_map(on_claim).collect()),
                    ..billed(sequence, charge)
                }
            })
            .collect(),
    };
    let count = claim.lines.len();
    let made: ClaimAnswer = change.post(path::CLAIMS, &claim).await?;
    let now = FeeSheet::of(change, sheet.encounter.clone()).await?;
    if now.standing().any(|other| other.id < made.id) {
        void(change, made.id).await?;
        return Err(whole(say!(t, "billing.charges.mistake.locked")));
    }
    let text = counted!(
        t,
        "billing.charges.toast.markedReadyMessage.one",
        "billing.charges.toast.markedReadyMessage.other",
        count,
    );
    Ok(Told::done(
        say!(t, "billing.charges.toast.markedReady"),
        text,
    ))
}

async fn void(change: &Change<Sheet>, claim: Uuid) -> Result<(), Mistakes> {
    let void = ClaimOutcome {
        status: ClaimStatus::Void,
        occurred_at: None,
        source: ClaimSource::User,
        detail: None,
        status_reason: None,
    };
    let _: ClaimAnswer = change.post(&path::claim_status(claim), &void).await?;
    Ok(())
}

/// The line of a claim that asks for the money for a charge.
fn billed(sequence: i32, charge: &ChargeAnswer) -> NewClaimLine {
    NewClaimLine {
        charge_item_id: charge.id,
        sequence,
        code: charge.code.clone(),
        code_system: Some(charge.code_system.clone()),
        modifiers: Some(charge.modifiers.clone()),
        units: Some(charge.units),
        charged_cents: charge.total_price_cents,
        allowed_cents: None,
        paid_cents: None,
        adjusted_cents: None,
        diagnosis_pointers: None,
        service_date_from: charge.service_date,
        service_date_to: None,
        status_reason: None,
    }
}

/// The visits that can be chosen from: those of today, and the one that was asked for.
struct Day {
    visits: Vec<EncounterAnswer>,
    names: Names,
}

impl Day {
    async fn of(visit: &Visit, asked: Option<Uuid>) -> Answer<Self> {
        let today = Instant::from(visit.now).day().begins();
        let of_today = EncounterQuery {
            from: Some(today),
            to: Some(Instant::from(*today + SignedDuration::from_hours(24))),
            ..EncounterQuery::default()
        };
        let mut visits: Vec<EncounterAnswer> = visit.all(ENCOUNTERS, &of_today).await?;
        let did_not_happen = |status| {
            matches!(
                status,
                EncounterStatus::Cancelled | EncounterStatus::EnteredInError
            )
        };
        visits.retain(|visit| !did_not_happen(visit.status));
        visits.sort_by_key(|visit| visit.started_at);
        if let Some(id) = asked.filter(|id| visits.iter().all(|visit| visit.id != *id)) {
            visits.insert(0, visited(visit, id).await?);
        }
        let names = Names::of(visit, visits.iter().map(|visit| visit.patient_id), []).await;
        Ok(Self { visits, names })
    }

    /// "08:00 Patientsson, Testina", with the day as well when it is another one.
    fn name(&self, t: Language, visit: &EncounterAnswer, now: Instant) -> String {
        let at = Offset::UTC.to_datetime(*visit.started_at);
        let time = t.time(at.time());
        let patient = self.names.patient(visit.patient_id);
        let name = patient.map(|patient| patient.name.listing());
        let name = name.unwrap_or_else(|| say!(t, "billing.patient.notShown").to_owned());
        if visit.started_at.day() == now.day() {
            format!("{time} {name}")
        } else {
            format!("{} {time} {name}", format::date(t, visit.started_at.day()))
        }
    }

    /// The visit after this one, or the first when it is the last.
    fn next(&self, id: Uuid) -> Option<&EncounterAnswer> {
        let place = self.visits.iter().position(|visit| visit.id == id)?;
        let next = self.visits.get(place + 1).or_else(|| self.visits.first());
        next.filter(|next| next.id != id)
    }
}

async fn visited(visit: &Visit, id: Uuid) -> Answer<EncounterAnswer> {
    let found: Answer<EncounterAnswer> = visit.get(&encounter(id)).await;
    found.map_err(|failure| failure.about(say!(visit.t, "billing.charges.visitSubject")))
}

/// Everything that the page is about.
struct Desk {
    day: Day,
    sheet: Option<FeeSheet>,
    codes: Vec<Code>,
}

impl Desk {
    async fn of(visit: &Visit, asked: Option<Uuid>) -> Answer<Self> {
        let day = Day::of(visit, asked).await?;
        let mut visits = day.visits.iter();
        let chosen = match asked {
            Some(id) => visits.find(|visit| visit.id == id),
            None => visits.next(),
        };
        let (sheet, codes) = match chosen {
            Some(encounter) => (
                Some(FeeSheet::of(visit, encounter.clone()).await?),
                picker::codes(visit).await?,
            ),
            None => (None, Vec::new()),
        };
        Ok(Self { day, sheet, codes })
    }
}

async fn page(visit: &Visit, sent: &Sheet, mistakes: &Mistakes) -> Answer {
    let t = visit.t;
    let desk = match Desk::of(visit, sent.visit).await {
        // There is no page for a visit that nobody knows. Everything else has one that says what is missing.
        Err(failure) if failure.kind == FailureKind::NotFound => return Err(failure),
        desk => desk,
    };
    let mut frame = Page {
        description: say!(t, "billing.charges.description").to_owned(),
        ..Page::new(say!(t, "billing.charges.title"), Html::default())
    };
    let desk = match desk {
        Ok(desk) => desk,
        Err(failure) => {
            let subject = say!(t, "billing.charges.subject");
            frame.body = visit.part(subject, Err(failure), |()| Html::default())?;
            return Ok(frame);
        }
    };
    let Some(sheet) = &desk.sheet else {
        frame.body = no_visits(t);
        return Ok(frame);
    };
    let is_locked = sheet.is_locked(sent.is_correction());
    let mut lines = lines(sheet, sent);
    // Every button has saved what was typed, or the page says why not. After that, pressing it again is meant.
    if sent.step != Step::Look {
        for (line, charge) in lines.iter_mut().zip(sheet.kept()) {
            line.was = Line::of(charge).was;
        }
    }
    let values = Sheet {
        visit: Some(sheet.encounter.id),
        lines,
        ..sent.clone()
    };
    let findings = sheet.findings(t, &values.lines);
    let blocking = findings.iter().filter(|finding| finding.blocks).count();
    let can_bill = !is_locked && blocking == 0 && sheet.claims.is_some();
    let asks = sent.step == Step::Ask && can_bill && mistakes.is_empty();
    let form = Form::sent(&values, mistakes).named(SHEET);
    let ready = html! {
        (enter(SHEET))
        (Button {
            label: say!(t, "billing.charges.markReady"),
            icon: Some(Icon::Check),
            disabled: !can_bill,
            press: step("ask"),
            form: SHEET,
            id: "mark-ready",
            ..Button::default()
        })
    };
    frame.controls = Some(choose(visit, &desk.day, sheet.encounter.id));
    frame.actions = Some(action(
        &ready,
        &hint(t, sheet, sent.is_correction(), blocking),
    ));
    frame.rail = Some(html! { (diagnoses(t, sheet)) (scrub(t, &findings)) });
    frame.commands = Some(commands(t, is_locked, desk.day.next(sheet.encounter.id)));
    frame.body = html! {
        (PostForm {
            // Looking it over would take the question away.
            live: if asks { "" } else { CHARGES },
            class: "or-fee-sheet",
            ..PostForm::new(t, &form, CHARGES, html! {
                (field!(form.visit).hidden())
                (field!(form.correct).hidden())
                (charged(t, &form, sheet, is_locked))
                @if !is_locked { (picker::card(t, &form, &desk.codes)) }
                @if asks { (confirm(t, sheet)) }
            })
        })
    };
    Ok(frame)
}

fn no_visits(t: Language) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "billing.charges.empty.title"),
            message: say!(t, "billing.charges.empty.message"),
            icon: Some(Icon::ReceiptText),
            action: Some(html! {
                (Button {
                    label: say!(t, "billing.charges.empty.action"),
                    press: Press::Open("/schedule"),
                    ..Button::default()
                })
            }),
        })
    }
}

fn choose(visit: &Visit, day: &Day, chosen: Uuid) -> Html {
    let (t, now) = (visit.t, Instant::from(visit.now));
    let choice =
        |visit: &EncounterAnswer| Choice::new(visit.id.to_string(), day.name(t, visit, now));
    html! {
        form id="visit" method="get" action=(CHARGES) data-live {
            (Select {
                class: "or-billing__visit-select",
                label: say!(t, "billing.charges.visitSelect"),
                label_hidden: true,
                name: "visit",
                id: "visit-chosen",
                options: day.visits.iter().map(choice).collect(),
                value: &chosen.to_string(),
                ..Select::default()
            })
            (Button {
                label: say!(t, "billing.charges.showVisit"),
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                alone: true,
                ..Button::default()
            })
        }
    }
}

/// Why the button cannot be pressed, or that everything is done. A button without a reason beside it helps nobody.
fn hint(t: Language, sheet: &FeeSheet, is_correction: bool, blocking: usize) -> String {
    if sheet.claims.is_none() {
        return say!(t, "billing.charges.hint.notYours").to_owned();
    }
    if sheet.is_locked(is_correction) {
        return say!(t, "billing.charges.hint.ready").to_owned();
    }
    match blocking {
        0 if sheet.draft().is_some() => say!(t, "billing.charges.hint.correcting").to_owned(),
        0 => say!(t, "billing.charges.hint.clean").to_owned(),
        blocking => counted!(
            t,
            "billing.charges.hint.blocking.one",
            "billing.charges.hint.blocking.other",
            blocking,
        ),
    }
}

fn commands(t: Language, is_locked: bool, next: Option<&EncounterAnswer>) -> Html {
    let there = next.map(|next| {
        let shown = Shown {
            visit: Some(next.id),
            ..Shown::default()
        };
        address(CHARGES, &shown)
    });
    html! {
        @if !is_locked {
            (Command {
                words: say!(t, "billing.charges.command.add.keywords"),
                ..Command::new(
                    "add-charge",
                    Icon::Plus,
                    say!(t, "billing.charges.command.add"),
                    Press::Open("#sheet-q"),
                )
            })
        }
        (Command {
            words: say!(t, "billing.charges.command.markReady.keywords"),
            form: SHEET,
            ..Command::new(
                "mark-visit-ready",
                Icon::Check,
                say!(t, "billing.charges.command.markReady"),
                step("ask"),
            )
        })
        @if let Some(there) = &there {
            (Command {
                words: say!(t, "billing.charges.command.nextVisit.keywords"),
                ..Command::new(
                    "next-visit",
                    Icon::ArrowRight,
                    say!(t, "billing.charges.command.nextVisit"),
                    Press::Open(there),
                )
            })
        }
    }
}

/// The visit with its charges, and what they come to.
fn charged(t: Language, form: &Form<'_, Sheet>, sheet: &FeeSheet, is_locked: bool) -> Html {
    let visit = &sheet.encounter;
    let name = sheet.patient.as_ref().map(|patient| patient.name.full());
    let name = name.unwrap_or_else(|| say!(t, "billing.patient.notShown").to_owned());
    let provider = sheet.provider.as_ref().map(|person| {
        let name = format!("{} {}", person.given_name, person.family_name);
        format::with_credential(&name, person.credential.as_deref())
    });
    let kind = sheet
        .appointment
        .as_ref()
        .map(|booked| &booked.kind.display);
    html! {
        (Card {
            overline: say!(t, "billing.charges.visit"),
            title: &name,
            footer: Some(sums(t, form, sheet)),
            body: html! {
                div class="or-visit-header" {
                    @if let Some(patient) = &sheet.patient {
                        (Tag { label: &format::mrn(&patient.mrn), mono: true, ..Tag::default() })
                    }
                    @if let Some(kind) = kind { (Tag { label: kind, ..Tag::default() }) }
                    @if let Some(provider) = &provider {
                        (Tag { label: provider, ..Tag::default() })
                    }
                    span class="or-small" { (format::moment(t, *visit.started_at)) }
                    (copay(t, sheet))
                    @if is_locked {
                        (Badge {
                            label: say!(t, "billing.charges.readyBadge"),
                            tone: BadgeTone::Success,
                            ..Badge::default()
                        })
                    }
                }
                @if !sheet.charges.is_empty() { (charge_lines(t, form, sheet, is_locked)) }
                @if !is_locked && sheet.kept().next().is_some() {
                    div class="or-row-actions" {
                        (Button {
                            label: say!(t, "billing.charges.save"),
                            variant: ButtonVariant::Secondary,
                            size: Size::Small,
                            press: step("save"),
                            // The lines say something new after it was pressed, and the focus stays on it all the same.
                            id: "save-sheet",
                            ..Button::default()
                        })
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// Whether the copay was taken. Nobody is told that it was not when it only cannot be seen.
fn copay(t: Language, sheet: &FeeSheet) -> Html {
    let due = sheet.copay_due();
    let Some(collected) = sheet.collected else {
        return Html::default();
    };
    let (label, tone, icon) = if due == 0 {
        let label = say!(t, "billing.charges.copay.none").to_owned();
        (label, BadgeTone::Neutral, Some(Icon::Minus))
    } else if collected >= due {
        let amount = dollars(t, collected).text();
        let label = say!(t, "billing.charges.copay.collected", amount = amount);
        (label, BadgeTone::Success, None)
    } else {
        let amount = dollars(t, due - collected).text();
        let label = say!(t, "billing.charges.copay.outstanding", amount = amount);
        (label, BadgeTone::Danger, None)
    };
    html! { (Badge { label: &label, tone, icon, ..Badge::default() }) }
}

fn sums(t: Language, form: &Form<'_, Sheet>, sheet: &FeeSheet) -> Html {
    let lines = sheet.kept().zip(&form.values.lines);
    // While a number makes no sense, the line counts with what is stored.
    let line = |(charge, line): (&ChargeAnswer, &Line)| {
        i64::from(line.cents(charge).unwrap_or(charge.total_price_cents))
    };
    let charges: i64 = lines.map(line).sum();
    let mut sums = vec![(
        say!(t, "billing.charges.totals.charges"),
        Money {
            is_total: true,
            ..dollars(t, charges)
        },
    )];
    if let Some(collected) = sheet.collected {
        sums.push((
            say!(t, "billing.charges.totals.copayCollected"),
            dollars(t, collected),
        ));
        sums.push((
            say!(t, "billing.charges.totals.expectedFromPayer"),
            dollars(t, (charges - collected).max(0)),
        ));
    }
    totals(&sums)
}

fn charge_lines(t: Language, form: &Form<'_, Sheet>, sheet: &FeeSheet, is_locked: bool) -> Html {
    let lines: Vec<Form<'_, Line>> = rows!(form.lines).collect();
    let of = |charge: &ChargeAnswer| {
        let mut lines = lines.iter();
        lines.find(|line| line.values.charge == Some(charge.id))
    };
    let text = |charge: &ChargeAnswer, text: &str| {
        let class = is_removed(charge).then_some("or-charge-line--deleted");
        html! { span class=[class] { (text) } }
    };
    html! {
        (Table {
            caption: say!(t, "billing.chargeLines.caption"),
            id: "charge-lines",
            rows: &sheet.charges,
            row_id: &|charge| format!("charge-{}", charge.id),
            columns: &[
                Column {
                    header: say!(t, "billing.chargeLines.column.code"),
                    mono: true,
                    cell: &|charge| text(charge, &charge.code),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.chargeLines.column.description"),
                    cell: &|charge| text(charge, &charge.display),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.chargeLines.column.modifier"),
                    cell: &|charge| modifier(t, charge, of(charge), is_locked),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.chargeLines.column.units"),
                    numeric: true,
                    cell: &|charge| units(t, charge, of(charge), is_locked),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.chargeLines.column.fee"),
                    numeric: true,
                    cell: &|charge| {
                        let typed = of(charge).and_then(|line| line.values.cents(charge).ok());
                        // What was removed adds nothing to the amount below the table, and says so in its own row.
                        let cents = match is_removed(charge) {
                            true => 0,
                            false => typed.unwrap_or(charge.total_price_cents),
                        };
                        html! { (dollars(t, cents)) }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.chargeLines.column.justify"),
                    cell: &|charge| justify(t, sheet, charge, is_locked),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.chargeLines.column.actions"),
                    cell: &|charge| undo(t, charge, is_locked),
                    ..Column::default()
                },
            ],
        })
    }
}

/// The modifiers as the API has them, in words when there are none.
fn modifiers_of(t: Language, charge: &ChargeAnswer) -> String {
    match charge.modifiers.join(", ") {
        all if all.is_empty() => say!(t, "billing.chargeLines.noModifier").to_owned(),
        all => all,
    }
}

fn modifier(
    t: Language,
    charge: &ChargeAnswer,
    line: Option<&Form<'_, Line>>,
    is_locked: bool,
) -> Html {
    let none = say!(t, "billing.chargeLines.noModifier");
    let Some(line) = line else {
        return html! { span class="or-small" { (modifiers_of(t, charge)) } };
    };
    let first = charge.modifiers.first();
    let is_known = |code: &&String| MODIFIERS.iter().any(|(known, _)| known == code);
    // One that is not among the usual ones has to be in the list as well, or saving the sheet would take it away.
    let other = first.filter(|code| !is_known(code));
    let choices = std::iter::once((String::new(), none))
        .chain(MODIFIERS.map(|(code, words)| (code.to_owned(), words)))
        .chain(other.map(|code| (code.clone(), code.as_str())));
    let label = say!(t, "billing.chargeLines.modifierFor", code = charge.code);
    html! {
        (field!(line.charge).hidden())
        (field!(line.was).version())
        (Select {
            label_hidden: true,
            disabled: is_locked,
            ..field!(line.modifier).select(&label, choices)
        })
        @for more in charge.modifiers.iter().skip(1) {
            " " (Tag { label: more, mono: true, ..Tag::default() })
        }
    }
}

fn units_of(t: Language, charge: &ChargeAnswer) -> String {
    crate::shared::units(t, charge.units)
}

fn units(
    t: Language,
    charge: &ChargeAnswer,
    line: Option<&Form<'_, Line>>,
    is_locked: bool,
) -> Html {
    let Some(line) = line else {
        return html! { span class="or-mono" { (units_of(t, charge)) } };
    };
    let label = say!(t, "billing.chargeLines.unitsFor", code = charge.code);
    html! {
        (Input {
            kind: InputKind::Number,
            class: "or-charge-line__units",
            label_hidden: true,
            mono: true,
            disabled: is_locked,
            ..field!(line.units).input(&label)
        })
    }
}

/// The diagnoses of the visit, each as a letter that links it to this charge or takes the link away.
fn justify(t: Language, sheet: &FeeSheet, charge: &ChargeAnswer, is_locked: bool) -> Html {
    if is_removed(charge) {
        return html! { span class="or-small" { (say!(t, "billing.chargeLines.removed")) } };
    }
    let places = charge.diagnosis_pointers.iter();
    let codes: Vec<_> = places
        .filter_map(|linked| sheet.diagnoses().find(|(place, _)| place == linked))
        .map(|(_, diagnosis)| diagnosis.code.as_str())
        .collect();
    html! {
        div class="or-justify" {
            div class="or-justify__chips" {
                @for (place, diagnosis) in sheet.diagnoses() {
                    @let is_linked = charge.diagnosis_pointers.contains(&place);
                    @let (code, display) = (&diagnosis.code, &diagnosis.display);
                    @let name = if is_linked {
                        say!(
                            t,
                            "billing.chargeLines.unlink",
                            code = code,
                            display = display,
                            line = charge.code,
                        )
                    } else {
                        say!(
                            t,
                            "billing.chargeLines.link",
                            code = code,
                            display = display,
                            line = charge.code,
                        )
                    };
                    button type="submit" class="or-justify-chip" id={ "link-" (charge.id) "-" (place) }
                        name="step" value={ (if is_linked { "unlink" } else { "link" }) " " (charge.id) " " (place) }
                        aria-pressed=(is_linked) aria-label=(name) disabled[is_locked] {
                        span class="or-mono" { (letter(place)) }
                    }
                }
            }
            @if codes.is_empty() {
                (Badge {
                    label: say!(t, "billing.chargeLines.notJustified"),
                    tone: BadgeTone::Danger,
                    ..Badge::default()
                })
            } @else {
                span class="or-small or-justify__summary" { (codes.join(", ")) }
            }
        }
    }
}

fn letter(place: i32) -> String {
    usize::try_from(place - 1).map_or_else(|_| String::new(), pointer)
}

/// Taking a charge off the sheet, and putting it back.
fn undo(t: Language, charge: &ChargeAnswer, is_locked: bool) -> Html {
    let id = charge.id;
    if is_removed(charge) {
        return html! {
            (Button {
                label: say!(t, "billing.chargeLines.restore"),
                name: &say!(t, "billing.chargeLines.restoreCode", code = charge.code),
                icon: Some(Icon::RotateCcw),
                variant: ButtonVariant::Ghost,
                size: Size::Small,
                disabled: is_locked,
                press: step(&format!("restore {id}")),
                ..Button::default()
            })
        };
    }
    html! {
        (IconButton {
            size: Size::Small,
            disabled: is_locked,
            press: step(&format!("remove {id}")),
            ..IconButton::new(
                Icon::Trash2,
                &say!(t, "billing.chargeLines.removeCode", code = charge.code),
            )
        })
    }
}

/// The diagnoses of the visit, and how many charges each of them pays for.
fn diagnoses(t: Language, sheet: &FeeSheet) -> Html {
    let uses = |place: i32| {
        let points = |charge: &&ChargeAnswer| charge.diagnosis_pointers.contains(&place);
        sheet.kept().filter(points).count()
    };
    html! {
        (Card {
            overline: say!(t, "billing.diagnoses.overline"),
            title: say!(t, "billing.diagnoses.title"),
            body: html! {
                p class="or-small or-billing__hint" { (say!(t, "billing.diagnoses.hint")) }
                ul class="or-dx-list" {
                    @for (place, diagnosis) in sheet.diagnoses() {
                        li class="or-dx-list__item" {
                            span class="or-dx-list__pointer or-mono" aria-hidden="true" {
                                (letter(place))
                            }
                            span class="or-dx-list__body" {
                                span class="or-dx-list__code or-mono" { (diagnosis.code) }
                                span class="or-dx-list__display" { (diagnosis.display) }
                            }
                            @match uses(place) {
                                0 => (Badge {
                                    label: say!(t, "billing.diagnoses.notLinked"),
                                    icon: Some(Icon::Minus),
                                    ..Badge::default()
                                }),
                                count => (Badge {
                                    label: &counted!(
                                        t,
                                        "billing.diagnoses.chargeCount.one",
                                        "billing.diagnoses.chargeCount.other",
                                        count,
                                    ),
                                    tone: BadgeTone::Success,
                                    ..Badge::default()
                                }),
                            }
                        }
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// What the check of the sheet found, with what blocks it first.
fn scrub(t: Language, findings: &[Finding]) -> Html {
    let (blocking, advice): (Vec<_>, Vec<_>) = findings.iter().partition(|finding| finding.blocks);
    let state = if blocking.is_empty() {
        say!(t, "billing.scrub.clear").to_owned()
    } else {
        counted!(
            t,
            "billing.scrub.blocking.one",
            "billing.scrub.blocking.other",
            blocking.len(),
        )
    };
    let review = say!(t, "billing.scrub.advisory", count = t.number(advice.len()));
    html! {
        (Card {
            overline: say!(t, "billing.scrub.overline"),
            title: say!(t, "billing.scrub.title"),
            body: html! {
                // It changes while somebody types, so it waits for them to finish before it is read out.
                output class="or-small or-billing__hint" {
                    (state)
                    @if !advice.is_empty() { " " (review) }
                }
                @if !findings.is_empty() {
                    ul class="or-scrub-list" {
                        @for finding in blocking.iter().chain(&advice) {
                            li class="or-scrub-list__item" {
                                @if finding.blocks {
                                    (Badge {
                                        label: say!(t, "billing.scrub.severity.blocking"),
                                        tone: BadgeTone::Danger,
                                        ..Badge::default()
                                    })
                                } @else {
                                    (Badge {
                                        label: say!(t, "billing.scrub.severity.advisory"),
                                        ..Badge::default()
                                    })
                                }
                                span class="or-small" { (finding.text) }
                            }
                        }
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// What marking the visit ready leads to. It asks once, and does not make anybody type.
fn confirm(t: Language, sheet: &FeeSheet) -> Html {
    let name = sheet.patient.as_ref().map(|patient| patient.name.full());
    let name = name.unwrap_or_else(|| say!(t, "billing.patient.notShown").to_owned());
    let text = counted!(
        t,
        "billing.charges.confirm.description.one",
        "billing.charges.confirm.description.other",
        sheet.kept().count(),
        name = name,
    );
    html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "billing.charges.markReady"),
            description: &text,
            close: Some(Control {
                label: say!(t, "common.close"),
                press: step("look"),
            }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "billing.charges.confirm.cancel"),
                    variant: ButtonVariant::Secondary,
                    press: step("look"),
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "billing.charges.confirm.submit"),
                    press: step("ready"),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    }
}
