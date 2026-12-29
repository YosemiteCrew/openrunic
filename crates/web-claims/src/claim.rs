//! One claim beside the queue: what was billed and paid, what stands against it, its way so far, and its lines.
//!
//! What a payer or a clearinghouse has written is shown as it came. The practice argues its case in these words.

use maud::{Html, html};
use openrunic_api_claims::charges::{ChargeAnswer, ChargeQuery};
use openrunic_api_claims::claims::{
    ClaimAnswer, ClaimFields, ClaimHistoryAnswer, ClaimLineAnswer, ClaimOutcome, ClaimQuery,
    ClaimSource, NewClaim, NewClaimLine,
};
use openrunic_api_claims::path;
use openrunic_api_core::Page as Rows;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_platform::path::USERS;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::format::{self, Money};
use openrunic_app_core::{
    Answer, Change, Failure, FailureKind, Form, Message, Mistakes, PostForm, Reply, Visit, field,
};
use openrunic_database::tables::financial::ClaimStatus;
use openrunic_i18n::{Language, say};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Column, Control, Drawer, DrawerWidth,
    HeadingLevel, Icon, Press, Size, Table, Tag,
};
use uuid::Uuid;

use crate::charges::correction;
use crate::names::Names;
use crate::queue::{self, CLAIMS, Queue, Step, step};
use crate::shared::{dollars, totals, units};
use crate::stage::{Finding, findings, frequency_after, scrub_errors, stage, way};

/// The id of the form around the drawer.
const CLAIM: &str = "claim";

/// The number that a claim was sent under.
pub(crate) fn number(claim: &ClaimAnswer) -> Option<&str> {
    let numbers = claim.control_numbers.as_ref()?;
    numbers.get("patientControlNumber")?.as_str()
}

/// What the pages call a claim. One without a number goes by whose it is and by the day.
pub(crate) fn called(t: Language, claim: &ClaimAnswer, patient: Option<&PatientAnswer>) -> String {
    if let Some(number) = number(claim) {
        return number.to_owned();
    }
    let name = patient.map(|patient| patient.name.full());
    let name = name.unwrap_or_else(|| say!(t, "billing.patient.notShown").to_owned());
    let date = format::date(t, claim.service_date);
    say!(t, "billing.claim.unnumbered", name = name, date = date)
}

/// A claim with everything that the drawer says about it.
pub(crate) struct Record {
    claim: ClaimAnswer,
    /// The claims for the same visit. What it replaces is among them, and what replaces it.
    family: Vec<ClaimAnswer>,
    names: Names,
    lines: Answer<Rows<ClaimLineAnswer>>,
    /// They know what each code is called. A claim has the codes alone, because nothing else is sent to a payer.
    charges: Vec<ChargeAnswer>,
    history: Answer<Rows<ClaimHistoryAnswer>>,
    staff: Vec<UserAnswer>,
}

impl Record {
    pub(crate) async fn of(visit: &Visit, id: Uuid) -> Answer<Self> {
        let subject = say!(visit.t, "billing.claim.subject");
        let claim: Answer<ClaimAnswer> = visit.get(&path::claim(id)).await;
        let claim = claim.map_err(|failure| failure.about(subject))?;
        let history: Answer<Rows<ClaimHistoryAnswer>> = visit.get(&path::claim_history(id)).await;
        let is_by_staff = |history: &Rows<ClaimHistoryAnswer>| {
            let mut entries = history.data.iter();
            entries.any(|entry| entry.by_user_id.is_some())
        };
        // Names are worth less than the claim, so the drawer opens without those that did not come.
        let staff = if history.as_ref().is_ok_and(is_by_staff) {
            visit.all(USERS, &UserQuery::default()).await
        } else {
            Ok(Vec::new())
        };
        let same_visit = ChargeQuery {
            encounter_id: Some(claim.encounter_id),
            ..ChargeQuery::default()
        };
        let charges = visit.all(path::CHARGES, &same_visit).await;
        Ok(Self {
            family: family(visit, &claim).await?,
            names: Names::of(visit, [claim.patient_id], [claim.payer_id]).await,
            lines: visit.get(&path::claim_lines(id)).await,
            charges: charges.unwrap_or_default(),
            history,
            staff: staff.unwrap_or_default(),
            claim,
        })
    }

    /// Whether somebody marked the claim as rebilled and never got to the claim that replaces it.
    fn is_unreplaced(&self) -> bool {
        self.claim.status == ClaimStatus::Rebilled
            && replacement(&self.claim, &self.family).is_none()
    }

    fn name(&self, t: Language, claim: &ClaimAnswer) -> String {
        called(t, claim, self.names.patient(claim.patient_id))
    }
}

async fn family(visit: &Visit, claim: &ClaimAnswer) -> Answer<Vec<ClaimAnswer>> {
    let same_visit = ClaimQuery {
        encounter_id: Some(claim.encounter_id),
        ..ClaimQuery::default()
    };
    visit.all(path::CLAIMS, &same_visit).await
}

/// Whether another claim stands in the place of this one.
pub(crate) async fn is_replaced(visit: &Visit, claim: &ClaimAnswer) -> Answer<bool> {
    let family = family(visit, claim).await?;
    Ok(replacement(claim, &family).is_some())
}

fn replacement<'a>(claim: &ClaimAnswer, family: &'a [ClaimAnswer]) -> Option<&'a ClaimAnswer> {
    family
        .iter()
        .find(|other| other.prior_claim_id == Some(claim.id) && other.status != ClaimStatus::Void)
}

pub(crate) fn drawer(
    visit: &Visit,
    queue: &Queue,
    record: Record,
    mistakes: &Mistakes,
) -> Answer<Html> {
    let t = visit.t;
    let form = Form::sent(queue, mistakes).named(CLAIM);
    let claim = &record.claim;
    let title = say!(
        t,
        "billing.claimDrawer.title",
        number = record.name(t, claim)
    );
    let description = about(t, &record);
    let footer = footer(t, queue, &record);
    let above = html! {
        (form.summary(t))
        (summary(t, claim))
        (relatives(t, &record))
        (reasons(t, claim))
        (scrub(t, claim))
        (lifecycle(t, claim))
    };
    let events = visit.part(
        say!(t, "billing.claimDrawer.events.subject"),
        record.history,
        |history| events(t, &history.data, &record.staff),
    )?;
    let lines = visit.part(
        say!(t, "billing.claimDrawer.serviceLines.subject"),
        record.lines,
        |lines| service_lines(t, &lines.data, &record.charges),
    )?;
    let back = queue.address(None, None);
    let close = if queue.fits_address() {
        Press::Open(&back)
    } else {
        step("close")
    };
    let drawer = Drawer {
        title: &title,
        description: Some(description),
        width: DrawerWidth::Record,
        close: Some(Control {
            label: say!(t, "common.close"),
            press: close,
        }),
        footer,
        body: html! {
            div class="or-claim-detail" {
                (above)
                section aria-labelledby="claim-events" {
                    h3 id="claim-events" class="or-h3" { (say!(t, "billing.claimDrawer.events")) }
                    (events)
                }
                // No part of the page of its own: the table is one already, and is called the same.
                div {
                    h3 class="or-h3" { (say!(t, "billing.claimDrawer.serviceLines")) }
                    (lines)
                }
            }
        },
        ..Drawer::default()
    };
    Ok(html! {
        (PostForm::new(t, &form, CLAIMS, html! {
            (field!(form.state).hidden())
            (field!(form.q).hidden())
            (field!(form.claim).hidden())
            (queue.ticks())
            (drawer)
        }))
    })
}

fn about(t: Language, record: &Record) -> Html {
    let claim = &record.claim;
    let patient = record.names.patient(claim.patient_id);
    let seen = say!(
        t,
        "billing.claimDrawer.payerSeen",
        payer = record.names.payer(t, claim.payer_id),
        date = format::date(t, claim.service_date),
    );
    html! {
        @if let Some(patient) = patient {
            (patient.name.full()) " " span class="or-mono" { (format::mrn(&patient.mrn)) } ", "
        }
        (seen)
    }
}

fn summary(t: Language, claim: &ClaimAnswer) -> Html {
    let shown = stage(claim.status);
    let amounts = &claim.totals;
    let billed = Money {
        is_total: true,
        ..dollars(t, amounts.charged_cents)
    };
    html! {
        div class="or-claim-detail__summary" {
            (Badge { label: t.text(shown.label), tone: shown.tone, ..Badge::default() })
            (totals(&[
                (say!(t, "billing.claimDrawer.totals.billed"), billed),
                (say!(t, "billing.claimDrawer.totals.paid"), dollars(t, amounts.paid_cents)),
                (
                    say!(t, "billing.claimDrawer.totals.responsibility"),
                    dollars(t, amounts.patient_responsibility_cents),
                ),
            ]))
        }
    }
}

/// The claim that this one replaces, and the one that replaces it.
fn relatives(t: Language, record: &Record) -> Html {
    let claim = &record.claim;
    let before = record
        .family
        .iter()
        .find(|other| Some(other.id) == claim.prior_claim_id);
    let after = replacement(claim, &record.family);
    let link = |other: &ClaimAnswer, words: String| {
        let queue = Queue::default();
        html! { p class="or-small" { a href=(queue.address(Some(other.id), None)) { (words) } } }
    };
    html! {
        @if let Some(before) = before {
            (link(before, say!(t, "billing.claimDrawer.replaces", number = record.name(t, before))))
        }
        @if let Some(after) = after {
            (link(after, say!(t, "billing.claimDrawer.replacedBy", number = record.name(t, after))))
        }
    }
}

/// Why a payer or a clearinghouse turned the claim down, with their code as the title.
fn reasons(t: Language, claim: &ClaimAnswer) -> Html {
    let (overline, untitled) = match claim.status {
        ClaimStatus::Draft => return Html::default(),
        ClaimStatus::Rejected => (
            say!(t, "billing.claimDrawer.rejection.overline"),
            say!(t, "billing.claimDrawer.rejection.untitled"),
        ),
        ClaimStatus::Denied => (
            say!(t, "billing.claimDrawer.denial.overline"),
            say!(t, "billing.claimDrawer.denial.untitled"),
        ),
        status => {
            let label = t.text(stage(status).label);
            (label, label)
        }
    };
    let found = claim.status_reason.as_deref().map(findings);
    html! {
        @for finding in found.unwrap_or_default() {
            (Card {
                tone: CardTone::Cream,
                level: HeadingLevel::H3,
                overline,
                title: finding.code.as_deref().unwrap_or(untitled),
                body: html! { p class="or-body" { (finding.text) } },
                ..Card::default()
            })
        }
    }
}

/// What keeps a draft from being submitted, each with the way to where it is put right.
fn scrub(t: Language, claim: &ClaimAnswer) -> Html {
    let errors = scrub_errors(claim);
    let there = correction(claim.encounter_id);
    html! {
        @if !errors.is_empty() {
            (Card {
                tone: CardTone::Cream,
                level: HeadingLevel::H3,
                overline: say!(t, "billing.claimDrawer.scrub.overline"),
                title: say!(t, "billing.claimDrawer.scrub.title"),
                body: html! {
                    ul class="or-scrub-list" {
                        @for Finding { code, text } in &errors {
                            li class="or-scrub-list__item" {
                                @if let Some(code) = code {
                                    (Badge { label: code, tone: BadgeTone::Danger, ..Badge::default() })
                                }
                                span class="or-small" { (text) }
                                (Button {
                                    label: say!(t, "billing.claimDrawer.scrub.fix"),
                                    variant: ButtonVariant::Ghost,
                                    size: Size::Small,
                                    press: Press::Open(&there),
                                    ..Button::default()
                                })
                            }
                        }
                    }
                },
                ..Card::default()
            })
        }
    }
}

fn lifecycle(t: Language, claim: &ClaimAnswer) -> Html {
    html! {
        section aria-labelledby="claim-lifecycle" {
            h3 id="claim-lifecycle" class="or-h3" { (say!(t, "billing.claimDrawer.lifecycle")) }
            ol class="or-stepper" {
                @for (status, is_done) in way(claim) {
                    li class={ "or-stepper__step" @if is_done { " or-stepper__step--done" } } {
                        span class="or-stepper__label" { (t.text(stage(status).label)) } " "
                        span class="or-caption or-stepper__state" {
                            @if is_done { (say!(t, "billing.claimDrawer.step.done")) }
                            @else { (say!(t, "billing.claimDrawer.step.pending")) }
                        }
                    }
                }
            }
        }
    }
}

fn events(t: Language, history: &[ClaimHistoryAnswer], staff: &[UserAnswer]) -> Html {
    let note = |entry: &'_ ClaimHistoryAnswer| {
        let detail = entry.detail.as_ref()?;
        Some(detail.get("note")?.as_str()?.to_owned())
    };
    html! {
        @if history.is_empty() { p class="or-small" { (say!(t, "common.notRecorded")) } }
        ol class="or-timeline" {
            @for entry in history {
                li class="or-timeline__item" {
                    p class="or-timeline__head" {
                        span class="or-timeline__label" { (t.text(stage(entry.status).event)) }
                        span class="or-caption" { (format::moment(t, *entry.occurred_at)) }
                    }
                    @if let Some(note) = note(entry) { p class="or-small" { (note) } }
                    p class="or-caption or-timeline__actor" { (actor(t, entry, staff)) }
                }
            }
        }
    }
}

/// Who took a step: somebody of the practice by name, and otherwise the kind of message that it came with.
fn actor(t: Language, entry: &ClaimHistoryAnswer, staff: &[UserAnswer]) -> String {
    let mut people = staff.iter();
    if let Some(person) = people.find(|person| Some(person.id) == entry.by_user_id) {
        let name = format!("{} {}", person.given_name, person.family_name);
        return format::with_credential(&name, person.credential.as_deref());
    }
    let source = match entry.source.as_str() {
        "277" | "835" => say!(t, "billing.claimSource.payer"),
        "999" => say!(t, "billing.claimSource.clearinghouse"),
        "system" => say!(t, "billing.claimSource.openrunic"),
        _ => say!(t, "billing.claimSource.unknown"),
    };
    source.to_owned()
}

fn service_lines(t: Language, lines: &[ClaimLineAnswer], charges: &[ChargeAnswer]) -> Html {
    // Until the payer has decided there is no amount. A zero would say that nothing is allowed.
    let amount = |amount: Option<i32>| {
        html! {
            @if let Some(cents) = amount { (dollars(t, cents)) } @else {
                span class="or-small" { (say!(t, "common.notRecorded")) }
            }
        }
    };
    let decided = |line: &ClaimLineAnswer, cents: i32| line.allowed_cents.map(|_| cents);
    html! {
        (Table {
            caption: say!(t, "billing.claimDrawer.serviceLines"),
            id: "service-lines",
            rows: lines,
            row_id: &|line: &ClaimLineAnswer| format!("line-{}", line.id),
            columns: &[
                Column {
                    header: say!(t, "billing.claimDrawer.line.code"),
                    mono: true,
                    cell: &|line| html! { (line.code) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimDrawer.line.description"),
                    cell: &|line| {
                        let mut charges = charges.iter();
                        let charge = charges.find(|charge| charge.id == line.charge_item_id);
                        let display = charge.map(|charge| charge.display.as_str());
                        html! {
                            span class="or-claim-line" {
                                span { (display.unwrap_or(say!(t, "common.notRecorded"))) }
                                @if !line.modifiers.is_empty() {
                                    (Tag { label: &line.modifiers.join(", "), mono: true, ..Tag::default() })
                                }
                            }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimDrawer.line.units"),
                    numeric: true,
                    cell: &|line| html! { span class="or-mono" { (units(t, line.units)) } },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimDrawer.line.billed"),
                    numeric: true,
                    cell: &|line| html! { (dollars(t, line.charged_cents)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimDrawer.line.allowed"),
                    numeric: true,
                    cell: &|line| amount(line.allowed_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimDrawer.line.paid"),
                    numeric: true,
                    cell: &|line| amount(decided(line, line.paid_cents)),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimDrawer.line.responsibility"),
                    numeric: true,
                    // What was neither paid nor written off is left for the patient.
                    cell: &|line| {
                        let left = line.charged_cents - line.paid_cents - line.adjusted_cents;
                        amount(decided(line, left))
                    },
                    ..Column::default()
                },
            ],
        })
    }
}

/// What can be done with the claim. What it leads to is said before the button that does it.
fn footer(t: Language, queue: &Queue, record: &Record) -> Option<Html> {
    let claim = &record.claim;
    let to = |step| queue.address(Some(claim.id), step);
    let (back, ask) = (to(None), to(Some(Step::Ask)));
    let press = |address, value| {
        if queue.fits_address() {
            Press::Open(address)
        } else {
            step(value)
        }
    };
    let replace = Button {
        label: say!(t, "billing.claimDrawer.rebillAction"),
        press: step("replace"),
        ..Button::default()
    };
    if record.is_unreplaced() {
        return Some(html! {
            p class="or-small or-drawer__confirm" { (say!(t, "billing.claimDrawer.unreplaced")) }
            (replace)
        });
    }
    let there = correction(claim.encounter_id);
    match claim.status {
        ClaimStatus::Denied | ClaimStatus::Rejected if queue.step == Step::Ask => {
            let sentence = say!(
                t,
                "billing.claimDrawer.rebillConfirm",
                number = record.name(t, claim),
                payer = record.names.payer(t, claim.payer_id),
            );
            Some(html! {
                p class="or-small or-drawer__confirm" { (sentence) }
                (Button {
                    label: say!(t, "billing.claimDrawer.cancel"),
                    variant: ButtonVariant::Secondary,
                    press: press(&back, "look"),
                    ..Button::default()
                })
                (replace)
            })
        }
        ClaimStatus::Denied | ClaimStatus::Rejected => Some(html! {
            (Button {
                label: say!(t, "billing.claimDrawer.rebill"),
                icon: Some(Icon::RefreshCw),
                press: press(&ask, "ask"),
                ..Button::default()
            })
        }),
        // The errors have this button each. A draft without any can still be corrected before it goes out.
        ClaimStatus::Draft if scrub_errors(claim).is_empty() => Some(html! {
            (Button {
                label: say!(t, "billing.claimDrawer.scrub.fix"),
                variant: ButtonVariant::Secondary,
                press: Press::Open(&there),
                ..Button::default()
            })
        }),
        // It has not gone out yet, so what somebody finds now can still be put right: the fee sheet opens for a draft.
        ClaimStatus::Scrubbed => Some(html! {
            (Button {
                label: say!(t, "billing.claimDrawer.takeBack"),
                variant: ButtonVariant::Secondary,
                press: step("reopen"),
                ..Button::default()
            })
        }),
        _ => None,
    }
}

/// Makes a draft again of the claim that is open, and leads to the fee sheet that it was made from. The API refuses that for
/// one that has gone out in the meantime.
pub(crate) async fn reopen(change: &Change<Queue>) -> Answer<Reply> {
    let (t, queue) = (change.t, &change.values);
    let subject = say!(t, "billing.claim.subject");
    let unknown = || Failure::new(FailureKind::NotFound).about(subject);
    let id = queue.claim.ok_or_else(unknown)?;
    let back = ClaimOutcome {
        status: ClaimStatus::Draft,
        occurred_at: None,
        source: ClaimSource::User,
        detail: None,
        status_reason: None,
    };
    let claim: ClaimAnswer = match change.post(&path::claim_status(id), &back).await {
        Ok(claim) => claim,
        Err(mistakes) => {
            let mistakes = moved(t, mistakes);
            return change.again(&mistakes, queue::page(change, queue, &mistakes).await?);
        }
    };
    let title = number(&claim).map_or_else(
        || say!(t, "billing.claims.toast.takenBackUnnumbered").to_owned(),
        |number| say!(t, "billing.claims.toast.takenBack", number = number),
    );
    let text = say!(t, "billing.claims.toast.takenBackMessage");
    change.done(correction(claim.encounter_id), Message::done(title, text))
}

/// Says that somebody else was quicker with the claim. The API answers such a step with the names of the states that the
/// claim could go to instead, and nobody at the desk knows those.
fn moved(t: Language, mistakes: Mistakes) -> Mistakes {
    if mistakes.of("status").is_none() {
        return mistakes;
    }
    let mut moved = Mistakes::default();
    moved.at("step", say!(t, "billing.claims.mistake.moved"));
    moved
}

/// Replaces the claim that is open.
pub(crate) async fn rebill(change: &Change<Queue>) -> Answer<Reply> {
    let (t, queue) = (change.t, &change.values);
    let subject = say!(t, "billing.claim.subject");
    let unknown = || Failure::new(FailureKind::NotFound).about(subject);
    let id = queue.claim.ok_or_else(unknown)?;
    let claim: Answer<ClaimAnswer> = change.get(&path::claim(id)).await;
    let claim = claim.map_err(|failure| failure.about(subject))?;
    if let Err(mistakes) = replace(change, &claim).await {
        let mistakes = moved(t, mistakes);
        return change.again(&mistakes, queue::page(change, queue, &mistakes).await?);
    }
    let names = Names::of(change, [], [claim.payer_id]).await;
    let title = number(&claim).map_or_else(
        || say!(t, "billing.claims.toast.rebilledUnnumbered").to_owned(),
        |number| say!(t, "billing.claims.toast.rebilled", number = number),
    );
    let text = say!(
        t,
        "billing.claims.toast.rebilledMessage",
        payer = names.payer(t, claim.payer_id),
    );
    change.done(queue.address(None, None), Message::done(title, text))
}

/// Marks a claim that was turned down as rebilled, and captures another one with the same lines in its place.
///
/// The mark comes first, because the API gives it once and refuses it the second time. So two people who rebill the same
/// claim, or one who presses twice, make one replacement. When only the mark was made, the claim says so and offers the
/// rest again, and whoever comes back finds out first whether somebody else has done it.
pub(crate) async fn replace(change: &Change<Queue>, claim: &ClaimAnswer) -> Result<(), Mistakes> {
    if claim.status == ClaimStatus::Rebilled {
        let family = family(change, claim).await?;
        if replacement(claim, &family).is_some() {
            return Ok(());
        }
    } else {
        let mark = ClaimOutcome {
            status: ClaimStatus::Rebilled,
            occurred_at: None,
            source: ClaimSource::User,
            detail: None,
            // Why it was turned down stays on the original as it is.
            status_reason: None,
        };
        let _: ClaimAnswer = change.post(&path::claim_status(claim.id), &mark).await?;
    }
    let lines: Rows<ClaimLineAnswer> = change.get(&path::claim_lines(claim.id)).await?;
    let replacement = NewClaim {
        claim: ClaimFields {
            patient_id: claim.patient_id,
            encounter_id: claim.encounter_id,
            coverage_id: claim.coverage_id,
            payer_id: claim.payer_id,
            status: None,
            frequency: Some(frequency_after(claim)),
            diagnosis_codes: claim.diagnosis_codes.clone(),
            total_charged_cents: None,
            secondary_of_id: claim.secondary_of_id,
            prior_claim_id: Some(claim.id),
            control_numbers: None,
            snapshot: None,
        },
        lines: lines.data.into_iter().map(again).collect(),
    };
    let _: ClaimAnswer = change.post(path::CLAIMS, &replacement).await?;
    Ok(())
}

/// The same line as it was billed, without what the payer decided about it.
fn again(line: ClaimLineAnswer) -> NewClaimLine {
    NewClaimLine {
        charge_item_id: line.charge_item_id,
        sequence: line.sequence,
        code: line.code,
        code_system: Some(line.code_system),
        modifiers: Some(line.modifiers),
        units: Some(line.units),
        charged_cents: line.charged_cents,
        allowed_cents: None,
        paid_cents: None,
        adjusted_cents: None,
        diagnosis_pointers: Some(line.diagnosis_pointers),
        service_date_from: line.service_date_from,
        service_date_to: line.service_date_to,
        status_reason: None,
    }
}
