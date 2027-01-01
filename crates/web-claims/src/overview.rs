//! The first page of billing: where the money is today, and the workbench that moves it.

use std::collections::BTreeSet;

use maud::{Html, html};
use openrunic_api_claims::claims::{ClaimAnswer, ClaimQuery};
use openrunic_api_claims::path::CLAIMS;
use openrunic_api_claims::remittances::RemittanceAnswer;
use openrunic_api_core::Flag;
use openrunic_api_payments::path::WORKLIST;
use openrunic_api_payments::worklist::{
    AgeingBucket, NextAction, Worklist, WorklistEntry, WorklistQuery,
};
use openrunic_app_core::format::{Money, beside, sums};
use openrunic_app_core::{Answer, Closed, Page, Visit, closed};
use openrunic_database::tables::financial::{ClaimStatus, RemittanceStatus};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Icon, Press, Size, StatusTone, VitalStat,
};

use crate::shared::{dollars, known, strip, sum};
use crate::stage::TURNED_DOWN;
use crate::{charges, queue, remittances};

/// A page of billing, with what it is called and what it is for.
struct Area {
    address: &'static str,
    title: Message,
    description: Message,
}

/// The pages, in the order in which the money passes through them.
const AREAS: [Area; 5] = [
    Area {
        address: charges::CHARGES,
        title: message!("billing.home.area.charges.title"),
        description: message!("billing.home.area.charges.description"),
    },
    Area {
        address: queue::CLAIMS,
        title: message!("billing.home.area.claims.title"),
        description: message!("billing.home.area.claims.description"),
    },
    Area {
        address: remittances::REMITTANCES,
        title: message!("billing.home.area.remittance.title"),
        description: message!("billing.home.area.remittance.description"),
    },
    Area {
        address: "/billing/statements",
        title: message!("billing.home.area.statements.title"),
        description: message!("billing.home.area.statements.description"),
    },
    Area {
        address: "/billing/payments",
        title: message!("billing.home.area.payments.title"),
        description: message!("billing.home.area.payments.description"),
    },
];

/// What the readouts count. Whatever somebody may not see is missing.
struct Today {
    /// The claims that only have to be sent.
    ready: Option<Vec<ClaimAnswer>>,
    /// The claims that somebody has to correct and bill again.
    denied: Option<Vec<ClaimAnswer>>,
    /// The remittances that the page behind this number lists.
    remittances: Option<Vec<RemittanceAnswer>>,
    /// What patients owe.
    owed: Option<Vec<WorklistEntry>>,
    /// How much there is of each in accounts that are closed to whoever is looking.
    closed: ClosedAccounts,
}

/// How much the readouts are without.
#[derive(Clone, Copy, Default)]
struct ClosedAccounts {
    ready: u64,
    denied: u64,
    owed: u64,
}

impl Today {
    async fn of(visit: &Visit) -> Answer<Self> {
        let claims = async |states: &[ClaimStatus]| {
            let (mut all, mut closed): (Vec<ClaimAnswer>, _) = (Vec::new(), 0);
            for status in states {
                let query = ClaimQuery {
                    status: Some(*status),
                    ..ClaimQuery::default()
                };
                let (some, more) = visit.all_open(CLAIMS, &query).await?;
                all.extend(some);
                closed += more;
            }
            Ok((all, closed))
        };
        let open = WorklistQuery {
            leave_out_closed: Some(Flag::True),
            ..WorklistQuery::default()
        };
        let worklist: Option<Worklist> = known(visit.find(WORKLIST, &open).await)?;
        let listed = known(remittances::listed(visit).await)?;
        let (ready, not_ready) = known(claims(&[ClaimStatus::Scrubbed]).await)?.unzip();
        let (denied, not_denied) = known(claims(&TURNED_DOWN).await)?.unzip();
        let not_owed = worklist.as_ref().and_then(|worklist| worklist.left_out);
        Ok(Self {
            ready,
            denied,
            remittances: listed.map(|(remittances, _)| remittances),
            owed: worklist.map(|worklist| still_owed(worklist.items)),
            closed: ClosedAccounts {
                ready: not_ready.unwrap_or_default(),
                denied: not_denied.unwrap_or_default(),
                owed: not_owed.unwrap_or_default(),
            },
        })
    }
}

/// Without the statements that are paid. They stay in the list of the API, and the older they are the more they look like
/// something to chase.
fn still_owed(mut entries: Vec<WorklistEntry>) -> Vec<WorklistEntry> {
    entries.retain(|entry| entry.action != NextAction::Settled);
    entries
}

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let subject = say!(t, "billing.home.subject");
    let today = Today::of(&visit).await;
    let owed = today.as_ref().ok().and_then(|today| {
        let owed = today.owed.as_deref()?;
        Some((owed, today.closed.owed))
    });
    let oldest = owed.map(|(owed, closed)| aged(t, owed, closed));
    let money = visit.part(subject, today, |today| readouts(t, &today))?;
    let body = html! {
        (money)
        // The way to the work is there whether or not the sums came.
        (areas(t))
        @if let Some(oldest) = oldest { (oldest) }
    };
    Ok(Page {
        description: say!(t, "billing.home.description").to_owned(),
        ..Page::new(say!(t, "billing.home.title"), body)
    })
}

fn readouts(t: Language, today: &Today) -> Html {
    let ready = today.ready.as_ref().map(|claims| {
        let (state, words) = if claims.is_empty() && today.closed.ready > 0 {
            // Nobody can say here that nothing is waiting.
            (StatusTone::Neutral, String::new())
        } else if claims.is_empty() {
            (
                StatusTone::Success,
                say!(t, "billing.home.nothingWaiting").to_owned(),
            )
        } else {
            let waiting = say!(t, "billing.home.waitingOnSubmit").to_owned();
            (StatusTone::Neutral, waiting)
        };
        let label = say!(t, "billing.home.readyToSubmit");
        (label, t.number(claims.len()).to_string(), state, words)
    });
    let denied = today.denied.as_ref().map(|claims| {
        let amount = sum(claims.iter().map(|claim| claim.totals.charged_cents));
        let words = counted!(
            t,
            "billing.home.deniedClaims.one",
            "billing.home.deniedClaims.other",
            claims.len(),
        );
        let state = match (claims.is_empty(), today.closed.denied) {
            (true, 1..) => StatusTone::Neutral,
            (none, _) => red_if(!none),
        };
        let label = say!(t, "billing.home.denied");
        (label, dollars(t, amount).text(), state, words)
    });
    let exceptions = today.remittances.as_ref().map(|remittances| {
        let count = sum(remittances.iter().map(|one| one.exception_count));
        let waits = |one: &&RemittanceAnswer| one.status != RemittanceStatus::Posted;
        let words = match (count, remittances.iter().filter(waits).count()) {
            (0, 0) => say!(t, "billing.home.allPosted").to_owned(),
            (0, waiting) => counted!(
                t,
                "billing.home.toPost.one",
                "billing.home.toPost.other",
                waiting,
            ),
            _ => say!(t, "billing.home.needsDecision").to_owned(),
        };
        let label = say!(t, "billing.home.exceptions");
        (label, t.number(count).to_string(), red_if(count > 0), words)
    });
    let owed = today.owed.as_ref().map(|owed| {
        let (state, words) = if over_90(owed).next().is_some() {
            (
                StatusTone::Danger,
                say!(t, "billing.home.someOver90").to_owned(),
            )
        } else {
            let words = counted!(
                t,
                "billing.home.accountCount.one",
                "billing.home.accountCount.other",
                accounts(owed),
            );
            (StatusTone::Neutral, words)
        };
        let label = say!(t, "billing.home.patientAr");
        (label, beside(&come_to(t, owed)), state, words)
    });
    let known: Vec<_> = [ready, denied, exceptions, owed]
        .into_iter()
        .flatten()
        .collect();
    let readouts: Vec<_> = known
        .iter()
        .map(|(label, value, state, words)| VitalStat {
            label,
            value: html! { (value) },
            state: *state,
            state_label: words,
            ..VitalStat::default()
        })
        .collect();
    html! {
        @if !readouts.is_empty() { (strip(say!(t, "billing.home.strip"), &readouts)) }
        (closed(t, Closed::Accounts, today.closed.ready + today.closed.denied + today.closed.owed))
    }
}

const fn red_if(is_bad: bool) -> StatusTone {
    if is_bad {
        StatusTone::Danger
    } else {
        StatusTone::Success
    }
}

/// What these balances come to, with one amount for each currency. What two of them ask for is in it once.
fn come_to<'a>(t: Language, owed: impl IntoIterator<Item = &'a WorklistEntry>) -> Vec<Money<'a>> {
    let owed = owed.into_iter();
    sums(t, owed.map(|entry| (&*entry.currency, entry.adds_cents())))
}

fn over_90<'a>(
    owed: impl IntoIterator<Item = &'a WorklistEntry>,
) -> impl Iterator<Item = &'a WorklistEntry> {
    let entries = owed.into_iter();
    entries.filter(|entry| entry.bucket == AgeingBucket::Over90)
}

/// How many patients they are. One can owe for more than one statement.
fn accounts<'a>(owed: impl IntoIterator<Item = &'a WorklistEntry>) -> usize {
    let patients: BTreeSet<_> = owed.into_iter().map(|entry| entry.patient_id).collect();
    patients.len()
}

fn areas(t: Language) -> Html {
    html! {
        (Card {
            overline: say!(t, "billing.home.workbenches"),
            title: say!(t, "billing.home.whereToGo"),
            body: html! {
                ul class="or-area-list" {
                    @for area in &AREAS {
                        li class="or-area-list__item" {
                            div class="or-area-list__body" {
                                p class="or-area-list__title" { (t.text(area.title)) }
                                p class="or-small" { (t.text(area.description)) }
                            }
                            (Button {
                                label: say!(t, "billing.home.open"),
                                // Five links called "Open" say nothing to somebody who hears only the links.
                                name: &say!(t, "billing.home.openArea", area = t.text(area.title)),
                                icon_after: Some(Icon::ArrowRight),
                                variant: ButtonVariant::Ghost,
                                size: Size::Small,
                                press: Press::Open(area.address),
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

/// The money that has waited longest, because the chance to get it falls with every month. With `closed` balances that
/// are not among these nobody can say that nothing is so old.
fn aged(t: Language, owed: &[WorklistEntry], closed: u64) -> Html {
    let accounts = accounts(over_90(owed));
    let sentence = counted!(
        t,
        "billing.home.agedSentence.one",
        "billing.home.agedSentence.other",
        accounts,
    );
    let (label, tone) = if accounts > 0 {
        (say!(t, "billing.home.workTheseFirst"), BadgeTone::Danger)
    } else {
        (say!(t, "billing.home.nothingAged"), BadgeTone::Success)
    };
    html! {
        (Card {
            overline: say!(t, "billing.home.oldestMoney"),
            title: say!(t, "billing.home.agedBalances"),
            body: html! {
                p class="or-body" {
                    @for amount in come_to(t, over_90(owed)) {
                        (Money { is_total: true, ..amount }) " "
                    }
                    (sentence) " "
                    @if accounts > 0 || closed == 0 { (Badge { label, tone, ..Badge::default() }) }
                }
                (Button {
                    label: say!(t, "billing.home.openStatements"),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open("/billing/statements"),
                    ..Button::default()
                })
            },
            ..Card::default()
        })
    }
}
