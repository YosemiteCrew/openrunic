//! The insurance of a patient: which payer is asked first, and whether a policy covers today.

use maud::{Html, html};
use openrunic_api_claims::coverage::{
    CoverageAnswer, CoverageChange, CoverageDetails, CoverageQuery, EligibilityAnswer,
    EligibilityQuestion,
};
use openrunic_api_claims::path;
use openrunic_api_patients::path::patient;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_app_core::{
    Answer, Change, Command, Form, Id, Message as Told, Mistakes, Page, PostForm, Reply, Tone,
    Visit, format,
};
use openrunic_database::tables::registration::{CoverageRank, CoverageStatus};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, EmptyState, Icon, IconButton, Press, Size,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::names::Names;
use crate::shared::dollars;

/// The address, with the patient in it.
pub(crate) const INSURANCE: &str = "/patients/{patient}/insurance";

/// The id of the form around the policies.
const FORM: &str = "insurance";

/// The order in which payers are asked.
const RANKS: [CoverageRank; 3] = [
    CoverageRank::Primary,
    CoverageRank::Secondary,
    CoverageRank::Tertiary,
];

/// The rank of the policy in this place. There are three, and whatever comes after the third has the last one.
fn rank(place: usize) -> CoverageRank {
    let rank = RANKS.get(place).copied();
    rank.unwrap_or(CoverageRank::Tertiary)
}

/// The place of a policy among those that pay.
pub(crate) fn place(rank: CoverageRank) -> usize {
    let places = RANKS.iter().position(|one| *one == rank);
    places.unwrap_or(RANKS.len())
}

/// What the page sends.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Question {
    /// The policies that were asked about before. No answer is kept anywhere, so they are asked about again.
    asked: Vec<Uuid>,
    step: Step,
}

/// Which button it was, and which policy it stands for.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(try_from = "String")]
enum Step {
    #[default]
    Look,
    Verify(Uuid),
    VerifyAll,
    Up(Uuid),
    Down(Uuid),
}

impl TryFrom<String> for Step {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let (step, policy) = text.split_once(' ').unwrap_or((&text, ""));
        let policy = policy.parse().ok();
        let read = match step {
            "look" => Some(Self::Look),
            "verify" => policy.map(Self::Verify),
            "verify-all" => Some(Self::VerifyAll),
            "up" => policy.map(Self::Up),
            "down" => policy.map(Self::Down),
            _ => None,
        };
        read.ok_or_else(|| format!("there is no step {text}"))
    }
}

const fn step(value: &str) -> Press<'_> {
    let name = "step";
    Press::SubmitAs { name, value }
}

/// What is known about one policy, and what came back when it was asked about.
struct Policy {
    coverage: CoverageAnswer,
    /// Whether it is over, so that no claim goes to it any more.
    is_over: bool,
    asked: Option<Answer<EligibilityAnswer>>,
}

/// The policies of a patient, those that pay first in the order in which they are asked.
fn in_order(coverages: Vec<CoverageAnswer>, today: Day) -> Vec<Policy> {
    let policy = |coverage: CoverageAnswer| Policy {
        is_over: coverage.status == CoverageStatus::Cancelled
            || coverage.effective_to.is_some_and(|to| to < today),
        coverage,
        asked: None,
    };
    let mut policies: Vec<_> = coverages
        .into_iter()
        .filter(|coverage| coverage.status != CoverageStatus::EnteredInError)
        .map(policy)
        .collect();
    policies.sort_by_key(|policy| {
        let coverage = &policy.coverage;
        (policy.is_over, place(coverage.rank), coverage.created_at)
    });
    policies
}

async fn policies(visit: &Visit, patient: Uuid) -> Answer<Vec<Policy>> {
    let query = CoverageQuery {
        patient_id: Some(patient),
        ..CoverageQuery::default()
    };
    let coverages = visit.all(path::COVERAGE, &query).await?;
    Ok(in_order(coverages, Instant::from(visit.now).day()))
}

/// A policy that changes places with the one next to it.
struct Move<'a> {
    coverage: &'a CoverageAnswer,
    /// The rank that it gets.
    to: CoverageRank,
    /// The policies that pay, in the order that comes of it.
    order: Vec<&'a CoverageAnswer>,
}

impl<'a> Move<'a> {
    /// One that is over has no place, and the first and the last have a neighbour on one side only.
    fn of(policies: &'a [Policy], id: Uuid, up: bool) -> Option<Self> {
        let current = policies.iter().filter(|policy| !policy.is_over);
        let mut order: Vec<_> = current.map(|policy| &policy.coverage).collect();
        let from = order.iter().position(|coverage| coverage.id == id)?;
        let place = if up { from.checked_sub(1)? } else { from + 1 };
        if place >= order.len() || rank(place) == rank(from) {
            return None;
        }
        order.swap(from, place);
        Some(Self {
            coverage: order.get(place)?,
            to: rank(place),
            order,
        })
    }
}

pub(crate) async fn show(visit: Visit, Id(id): Id) -> Answer {
    let patient: PatientAnswer = visit.get(&patient(id)).await?;
    let policies = policies(&visit, id).await;
    let (question, none) = (Question::default(), Mistakes::default());
    page(&visit, &patient, policies, &question, &none).await
}

pub(crate) async fn act(Id(id): Id, change: Change<Question>) -> Answer<Reply> {
    let patient: PatientAnswer = change.get(&patient(id)).await?;
    let sent = &change.values;
    let none = Mistakes::default();
    let mut found = policies(&change, id).await;
    if let Step::Up(policy) | Step::Down(policy) = sent.step {
        let up = matches!(sent.step, Step::Up(_));
        return match swap(&change, &found?, policy, up).await {
            Ok(told) => change.done(there(id), told),
            Err(mistakes) => {
                let policies = policies(&change, id).await;
                let page = page(&change, &patient, policies, sent, &mistakes).await?;
                change.again(&mistakes, page)
            }
        };
    }
    if let Ok(policies) = &mut found {
        let question = EligibilityQuestion {
            service_date: Instant::from(change.now).day(),
        };
        for policy in policies {
            let id = policy.coverage.id;
            let is_asked = match sent.step {
                Step::VerifyAll => true,
                Step::Verify(asked) => asked == id || sent.asked.contains(&id),
                _ => sent.asked.contains(&id),
            };
            if is_asked {
                policy.asked = Some(change.check(&path::eligibility(id), &question).await);
            }
        }
    }
    change.ask(page(&change, &patient, found, sent, &none).await?)
}

/// Lets a policy and the one next to it change places.
///
/// Every policy gets the rank of its place, and not the one its neighbour had. Two can have the same: they were entered
/// like that, or only the first of two changes was saved. Moving one of them puts that right.
async fn swap(
    change: &Change<Question>,
    policies: &[Policy],
    id: Uuid,
    up: bool,
) -> Result<Told, Mistakes> {
    let t = change.t;
    let Some(Move {
        coverage,
        to,
        order,
    }) = Move::of(policies, id, up)
    else {
        let mut mistakes = Mistakes::default();
        mistakes.at("step", say!(t, "insurance.priority.cannotMove"));
        return Err(mistakes);
    };
    for (place, one) in order.iter().enumerate() {
        let rank = rank(place);
        if one.rank == rank {
            continue;
        }
        let moved = CoverageChange {
            details: CoverageDetails {
                rank: Some(rank),
                ..CoverageDetails::default()
            },
            ..CoverageChange::default()
        };
        let _: CoverageAnswer = change.patch(&path::coverage(one.id), &moved).await?;
    }
    let names = Names::of(change, [], [coverage.payer_id]).await;
    let payer = names.payer(t, coverage.payer_id);
    // Whole sentences, because "secondary" changes with its noun in most languages.
    let text = match to {
        CoverageRank::Primary => say!(t, "insurance.priority.movedPrimary", payer = payer),
        CoverageRank::Secondary => say!(t, "insurance.priority.movedSecondary", payer = payer),
        CoverageRank::Tertiary => say!(t, "insurance.priority.movedTertiary", payer = payer),
    };
    Ok(Told {
        tone: Tone::Info,
        ..Told::done(say!(t, "insurance.priority.changed"), text)
    })
}

fn there(patient: Uuid) -> String {
    INSURANCE.replace("{patient}", &patient.to_string())
}

fn chart(patient: Uuid) -> String {
    format!("/patients/{patient}")
}

async fn page(
    visit: &Visit,
    patient: &PatientAnswer,
    policies: Answer<Vec<Policy>>,
    question: &Question,
    mistakes: &Mistakes,
) -> Answer {
    let (t, chart) = (visit.t, chart(patient.id));
    let known = policies.as_deref().unwrap_or_default();
    let has_policies = !known.is_empty();
    let payers = known.iter().map(|policy| policy.coverage.payer_id);
    let names = Names::of(visit, [], payers).await;
    let form = Form::sent(question, mistakes).named(FORM);
    let to = there(patient.id);
    let rail = about(visit, patient, known, &names);
    let cards = known
        .iter()
        .map(|policy| card(visit, patient, known, policy, &names));
    let cards: Vec<_> = cards.collect::<Answer<_>>()?;
    let asked = known.iter().filter(|policy| policy.asked.is_some());
    let asked: Vec<_> = asked.map(|policy| policy.coverage.id).collect();
    let outcome = outcome(t, known);
    let subject = say!(t, "insurance.screen.coverageSubject");
    let list = form.part(visit, subject, policies, |_| {
        html! {
            @if cards.is_empty() {
                (none(t, &chart))
            } @else {
                div class="or-coverages" { @for card in &cards { (card) } }
            }
        }
    })?;
    let body = html! {
        (PostForm::new(t, &form, &to, html! {
            @for id in &asked { input type="hidden" name="asked" value=(id); }
            // It is there before there is anything to say, or nobody would hear what comes into it.
            div role="status" {
                @if let Some(outcome) = &outcome {
                    p class="or-small or-billing__hint" { (outcome) }
                }
            }
            (list)
        }))
    };
    Ok(Page {
        tab: say!(t, "insurance.page.title").to_owned(),
        description: say!(t, "insurance.screen.description").to_owned(),
        actions: Some(html! {
            (Button {
                label: say!(t, "insurance.screen.verifyAll"),
                icon: Some(Icon::ShieldCheck),
                disabled: !has_policies,
                press: step("verify-all"),
                form: FORM,
                ..Button::default()
            })
        }),
        rail: Some(rail),
        commands: Some(commands(t, &chart, has_policies)),
        ..Page::new(say!(t, "insurance.screen.title"), body)
    })
}

fn commands(t: Language, chart: &str, has_policies: bool) -> Html {
    html! {
        @if has_policies {
            (Command {
                words: say!(t, "insurance.command.verifyAll.keywords"),
                form: FORM,
                ..Command::new(
                    "verify-all",
                    Icon::ShieldCheck,
                    say!(t, "insurance.command.verifyAll"),
                    step("verify-all"),
                )
            })
        }
        (Command {
            words: say!(t, "insurance.command.openChart.keywords"),
            ..Command::new(
                "open-chart",
                Icon::FolderOpen,
                say!(t, "insurance.command.openChart"),
                Press::Open(chart),
            )
        })
    }
}

fn none(t: Language, chart: &str) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "insurance.screen.emptyTitle"),
            message: say!(t, "insurance.screen.emptyMessage"),
            icon: Some(Icon::Shield),
            action: Some(html! {
                (Button {
                    label: say!(t, "insurance.screen.openChart"),
                    icon: Some(Icon::FolderOpen),
                    press: Press::Open(chart),
                    ..Button::default()
                })
            }),
        })
    }
}

/// The patient, with what every policy came to in one line.
fn about(visit: &Visit, patient: &PatientAnswer, policies: &[Policy], names: &Names) -> Html {
    let t = visit.t;
    let today = Instant::from(visit.now).day();
    let born = format::date(t, patient.birth_date);
    html! {
        (Card {
            overline: say!(t, "insurance.screen.patientOverline"),
            title: &patient.name.full(),
            body: html! {
                p class="or-small" {
                    span class="or-mono" { (format::mrn(&patient.mrn)) }
                    " · " (format::age(t, patient.birth_date, today))
                    " · " (say!(t, "insurance.screen.born", date = born))
                }
                @if let Some(pronouns) = &patient.pronouns { p class="or-small" { (pronouns) } }
                div class="or-coverage__summary" {
                    @if policies.is_empty() {
                        (Badge {
                            label: say!(t, "insurance.screen.noCoverageBadge"),
                            ..Badge::default()
                        })
                    }
                    @for policy in policies {
                        p class="or-small or-coverage__summary-line" {
                            (verdict(t, policy)) " " (names.payer(t, policy.coverage.payer_id))
                        }
                    }
                }
                (Button {
                    label: say!(t, "insurance.screen.openChart"),
                    icon: Some(Icon::FolderOpen),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open(&chart(patient.id)),
                    ..Button::default()
                })
            },
            ..Card::default()
        })
    }
}

/// What the answers come to, as soon as every policy was asked about.
fn outcome(t: Language, policies: &[Policy]) -> Option<String> {
    let answers: Vec<_> = policies
        .iter()
        .map(|policy| policy.asked.as_ref())
        .collect::<Option<_>>()?;
    if answers.is_empty() {
        return None;
    }
    let active = answers
        .iter()
        .filter(|answer| matches!(answer, Ok(answer) if answer.eligible))
        .count();
    let missing = answers.iter().filter(|answer| answer.is_err()).count();
    let problems = answers.len() - active - missing;
    let title = counted!(
        t,
        "insurance.verifyAll.titleOne",
        "insurance.verifyAll.titleOther",
        answers.len(),
    );
    let (active, bad, none) = (t.number(active), t.number(problems), t.number(missing));
    let summary = match (problems, missing) {
        (0, 0) => say!(t, "insurance.verifyAll.summaryClean", active = active),
        (_, 0) => say!(
            t,
            "insurance.verifyAll.summaryProblems",
            active = active,
            problems = bad,
        ),
        (0, _) => say!(
            t,
            "insurance.verifyAll.summaryQueued",
            active = active,
            unavailable = none,
        ),
        (_, _) => say!(
            t,
            "insurance.verifyAll.summaryBoth",
            active = active,
            problems = bad,
            unavailable = none,
        ),
    };
    Some(format!("{title}. {summary}"))
}

/// Whether a policy covers today, in a word. Without an answer it says that nobody has asked.
fn verdict(t: Language, policy: &Policy) -> Html {
    let answer = policy
        .asked
        .as_ref()
        .and_then(|answer| answer.as_ref().ok());
    let (label, tone) = match answer {
        None => (
            say!(t, "insurance.eligibility.notVerified"),
            BadgeTone::Neutral,
        ),
        Some(answer) if answer.eligible => {
            (say!(t, "insurance.eligibility.active"), BadgeTone::Success)
        }
        Some(_) if policy.is_over => (
            say!(t, "insurance.eligibility.terminated"),
            BadgeTone::Danger,
        ),
        Some(_) => (say!(t, "insurance.eligibility.notToday"), BadgeTone::Danger),
    };
    html! { (Badge { label, tone, ..Badge::default() }) }
}

/// One policy: everything a claim needs, and whether it covers today.
fn card(
    visit: &Visit,
    patient: &PatientAnswer,
    policies: &[Policy],
    policy: &Policy,
    names: &Names,
) -> Answer<Html> {
    let t = visit.t;
    let coverage = &policy.coverage;
    let (id, payer) = (coverage.id, names.payer(t, coverage.payer_id));
    let overline = match coverage.rank {
        CoverageRank::Primary => say!(t, "insurance.coverage.overlinePrimary"),
        CoverageRank::Secondary => say!(t, "insurance.coverage.overlineSecondary"),
        CoverageRank::Tertiary => say!(t, "insurance.coverage.overlineTertiary"),
    };
    let to = |up: bool| {
        let (icon, value) = if up {
            (Icon::ArrowUp, "up")
        } else {
            (Icon::ArrowDown, "down")
        };
        let label = if up {
            say!(t, "insurance.coverage.moveUp", payer = payer)
        } else {
            say!(t, "insurance.coverage.moveDown", payer = payer)
        };
        html! {
            (IconButton {
                size: Size::Small,
                disabled: Move::of(policies, id, up).is_none(),
                press: step(&format!("{value} {id}")),
                ..IconButton::new(icon, &label)
            })
        }
    };
    let status = status(visit, policy)?;
    Ok(html! {
        (Card {
            overline,
            title: payer,
            class: "or-coverage",
            id: &format!("policy-{id}"),
            body: html! {
                div class="or-coverage__head" {
                    p class="or-body" { (coverage.plan_name.as_deref().unwrap_or_default()) }
                    div class="or-coverage__reorder" { (to(true)) (to(false)) }
                }
                (facts(t, patient, coverage))
                div class="or-coverage__status" id={ "answer-" (id) } role="status" { (status) }
                div class="or-coverage__actions" {
                    (Button {
                        label: say!(t, "insurance.coverage.verify"),
                        name: &say!(t, "insurance.coverage.verifyWith", payer = payer),
                        icon: Some(Icon::ShieldCheck),
                        press: step(&format!("verify {id}")),
                        ..Button::default()
                    })
                }
            },
            ..Card::default()
        })
    })
}

/// An amount, or that nobody has entered one, which is not the same as nothing to pay.
fn amount(t: Language, cents: Option<i32>) -> String {
    cents.map_or_else(
        || say!(t, "common.notRecorded").to_owned(),
        |cents| dollars(t, cents).text(),
    )
}

fn facts(t: Language, patient: &PatientAnswer, coverage: &CoverageAnswer) -> Html {
    let missing = say!(t, "common.notRecorded");
    let subscriber = &coverage.subscriber;
    let is_patient = subscriber.relationship_code == "self";
    let name = match (&subscriber.given_name, &subscriber.family_name) {
        (Some(given), Some(family)) => format!("{given} {family}"),
        (Some(name), None) | (None, Some(name)) => name.clone(),
        (None, None) if is_patient => patient.name.full(),
        (None, None) => missing.to_owned(),
    };
    let covered = say!(
        t,
        "insurance.coverage.effectiveRange",
        from = format::date(t, coverage.effective_from),
        to = coverage.effective_to.map_or_else(
            || say!(t, "insurance.coverage.noEndDate").to_owned(),
            |to| format::date(t, to),
        ),
    );
    let assigned = if coverage.accept_assignment {
        say!(t, "insurance.coverage.accepted")
    } else {
        say!(t, "insurance.coverage.notAccepted")
    };
    html! {
        dl class="or-coverage__facts" {
            div {
                dt class="or-caption" { (say!(t, "insurance.coverage.memberId")) }
                dd class="or-mono" { (coverage.member_id) }
            }
            div {
                dt class="or-caption" { (say!(t, "insurance.coverage.group")) }
                dd class="or-mono" { (coverage.group_number.as_deref().unwrap_or(missing)) }
            }
            div {
                dt class="or-caption" { (say!(t, "insurance.coverage.subscriber")) }
                dd { (name) " (" (subscriber.relationship_code) ")" }
            }
            div {
                dt class="or-caption" { (say!(t, "insurance.coverage.effective")) }
                dd { (covered) }
            }
            div {
                dt class="or-caption" { (say!(t, "insurance.coverage.copay")) }
                dd class="or-mono" { (amount(t, coverage.copay_cents)) }
            }
            div {
                dt class="or-caption" { (say!(t, "insurance.coverage.assignment")) }
                dd { (assigned) }
            }
        }
    }
}

/// The answer, or that nobody has asked. "Not verified" is something else than "verified, and it does not cover today".
fn status(visit: &Visit, policy: &Policy) -> Answer<Html> {
    let t = visit.t;
    let badge = html! { div class="or-coverage__chips" { (verdict(t, policy)) } };
    let answer = match &policy.asked {
        None => {
            return Ok(html! {
                (badge)
                p class="or-small" { (say!(t, "insurance.eligibility.notVerifiedGuidance")) }
            });
        }
        Some(Err(failure)) => {
            let subject = say!(t, "insurance.screen.answerSubject");
            return visit.part(subject, Err(failure.clone()), |()| badge);
        }
        Some(Ok(answer)) => answer,
    };
    let day = format::date(t, answer.service_date);
    Ok(html! {
        (badge)
        p class="or-body" {
            @if answer.eligible {
                (say!(t, "insurance.eligibility.covered", date = day))
            } @else {
                (answer.reasons.join(" "))
            }
        }
        // It looks like the answer of a payer, and it is none. A patient must not be told that the payer said so.
        p class="or-small" { (say!(t, "insurance.eligibility.ownRecord")) }
        @if answer.eligible {
            dl class="or-coverage__benefits" {
                div {
                    dt class="or-caption" { (say!(t, "insurance.coverage.copayToday")) }
                    dd class="or-mono" { (amount(t, answer.copay_cents)) }
                }
                div {
                    dt class="or-caption" { (say!(t, "insurance.coverage.deductible")) }
                    dd class="or-mono" { (amount(t, answer.deductible_cents)) }
                }
            }
        } @else {
            p class="or-small" { (say!(t, "insurance.eligibility.terminatedGuidance")) }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Step, in_order, place, verdict};
    use openrunic_api_claims::coverage::{CoverageAnswer, EligibilityAnswer};
    use openrunic_database::tables::registration::CoverageRank;
    use openrunic_i18n::Language;
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn an_answer_is_a_word_with_its_colour() {
        let coverage = json!({
            "id": Uuid::from_u128(1), "patientId": Uuid::from_u128(2), "payerId": Uuid::from_u128(3),
            "rank": "PRIMARY", "status": "ACTIVE", "memberId": "M-1", "acceptAssignment": true,
            "subscriber": { "relationshipCode": "self" },
            "createdAt": "2026-01-02T03:04:05.000Z", "updatedAt": "2026-01-02T03:04:05.000Z",
        });
        let ended = json!({ "effectiveTo": "2026-08-11" });
        let answer = |eligible: bool| {
            let answer = json!({
                "coverageId": Uuid::from_u128(1), "patientId": Uuid::from_u128(2),
                "payerId": Uuid::from_u128(3), "serviceDate": "2026-08-12", "eligible": eligible,
                "rank": "PRIMARY", "status": "ACTIVE", "memberId": "M-1", "reasons": [],
                "determination": "local", "determinedAt": "2026-08-12T10:20:00.000Z",
            });
            Some(Ok(
                serde_json::from_value::<EligibilityAnswer>(answer).unwrap()
            ))
        };
        for (is_over, answer, word, colour) in [
            (false, None, "Not verified", "neutral"),
            (false, answer(true), "Coverage active", "success"),
            (false, answer(false), "Not covered today", "danger"),
            (true, answer(false), "Coverage terminated", "danger"),
        ] {
            let mut coverage = coverage.clone();
            if is_over {
                coverage["effectiveTo"] = ended["effectiveTo"].clone();
            }
            let coverage: CoverageAnswer = serde_json::from_value(coverage).unwrap();
            let mut policies = in_order(vec![coverage], "2026-08-12".parse().unwrap());
            policies[0].asked = answer;
            let badge = verdict(Language::En, &policies[0]).into_string();
            assert!(badge.contains(word), "{badge}");
            assert!(badge.contains(colour), "{badge}");
        }
    }

    #[test]
    fn payers_are_asked_in_the_order_of_their_ranks() {
        let mut ranks = [
            CoverageRank::Tertiary,
            CoverageRank::Primary,
            CoverageRank::Secondary,
        ];
        ranks.sort_by_key(|rank| place(*rank));
        assert_eq!(
            ranks,
            [
                CoverageRank::Primary,
                CoverageRank::Secondary,
                CoverageRank::Tertiary
            ]
        );
    }

    #[test]
    fn a_step_names_its_policy_and_nothing_else_is_one() {
        let id = Uuid::from_u128(7);
        let read = |text: String| Step::try_from(text).ok();
        assert_eq!(read(format!("verify {id}")), Some(Step::Verify(id)));
        assert_eq!(read(format!("up {id}")), Some(Step::Up(id)));
        assert_eq!(read(format!("down {id}")), Some(Step::Down(id)));
        assert_eq!(read("verify-all".to_owned()), Some(Step::VerifyAll));
        for wrong in ["verify", "up 7", "delete", ""] {
            assert_eq!(read(wrong.to_owned()), None, "{wrong}");
        }
    }
}
