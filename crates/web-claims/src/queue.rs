//! The queue of claims: how old they are, a chip for each state, a search, and one step for many of them at once.

use std::collections::BTreeSet;

use jiff::Timestamp;
use maud::{Html, html};
use openrunic_api_claims::claims::{ClaimAnswer, ClaimQuery};
use openrunic_api_claims::path;
use openrunic_api_core::{Direction, Flag, Page as Rows, Paging};
use openrunic_app_core::{
    Answer, Asked, Change, Closed, Command, Failure, FailureKind, Form, Message as Told, Mistakes,
    Page, PostForm, Reply, Tone, Visit, address, closed, field, format,
};
use openrunic_database::tables::financial::ClaimStatus;
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_ui::{
    Align, Badge, BadgeTone, Button, ButtonVariant, Card, Checkbox, Column, EmptyState, Icon,
    Input, InputKind, Press, Size, Table, VitalStat,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::charges::CHARGES;
use crate::claim::{self, Record};
use crate::names::Names;
use crate::shared::{Chip, action, called, chips, dollars, enter, strip, waiting, who};
use crate::stage::{AGES, STATES, TURNED_DOWN, age, days_in_state, is_over, scrub_errors, stage};

/// The address of the queue.
pub(crate) const CLAIMS: &str = "/billing/claims";

/// As many rows as somebody can work through, and as many as the API gives at once. Those that have waited longest come
/// first.
const ROWS: u32 = 100;

/// The id of the form with the search, and the beginning of the ids in it.
const SEARCH: &str = "search";

/// The id of the form with the chips.
const STATE: &str = "state";

/// The id of the form with the table.
const QUEUE: &str = "queue";

/// What the address of the queue says.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// The state whose claims are listed.
    pub(crate) state: Option<ClaimStatus>,
    /// The claim that is open beside them.
    pub(crate) claim: Option<Uuid>,
    /// [`Step::Ask`], when the open claim is about to be replaced.
    pub(crate) step: Option<Step>,
}

/// What somebody does with the queue. It is sent like a form as soon as there are words in it, because they are most often
/// the name of a patient, which no address may hold.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Queue {
    pub(crate) state: Option<ClaimStatus>,
    pub(crate) q: String,
    /// The claims that are ticked.
    pub(crate) claims: Vec<String>,
    pub(crate) claim: Option<Uuid>,
    pub(crate) step: Step,
}

impl Queue {
    pub(crate) fn words(&self) -> &str {
        self.q.trim()
    }

    /// Whether an address can say all of it. Otherwise whoever goes on takes the words and the ticks along in a form.
    pub(crate) fn fits_address(&self) -> bool {
        self.words().is_empty() && self.claims.is_empty()
    }

    /// The address of this queue with a claim open beside it, or with none. The words are never in it.
    pub(crate) fn address(&self, claim: Option<Uuid>, step: Option<Step>) -> String {
        let state = self.state;
        address(CLAIMS, &Shown { state, claim, step })
    }

    /// The hidden fields that take the ticks along.
    pub(crate) fn ticks(&self) -> Html {
        html! { @for claim in &self.claims { input type="hidden" name="claims" value=(claim); } }
    }

    fn has_ticked(&self, claim: &ClaimAnswer) -> bool {
        let id = claim.id.to_string();
        self.claims.contains(&id)
    }
}

/// Which button it was.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// Show what the words, the state and the ticks say.
    #[default]
    Look,
    /// Close the claim that is open.
    Close,
    /// Tick everything that is listed.
    All,
    /// Mark the ticked claims as checked.
    Scrub,
    /// Submit the ticked claims.
    Submit,
    /// Replace the ticked claims.
    Rebill,
    /// Ask whether to replace the open claim.
    Ask,
    /// Replace the open claim.
    Replace,
    /// Make a draft again of the open claim, which was checked.
    Reopen,
}

/// A step that many claims take at once.
struct Bulk {
    step: Step,
    value: &'static str,
    label: Message,
    /// The states it leads out of.
    from: &'static [ClaimStatus],
    to: ClaimStatus,
}

const SCRUB: Bulk = Bulk {
    step: Step::Scrub,
    value: "scrub",
    label: message!("billing.bulkAction.scrub"),
    from: &[ClaimStatus::Draft],
    to: ClaimStatus::Scrubbed,
};

const SUBMIT: Bulk = Bulk {
    step: Step::Submit,
    value: "submit",
    label: message!("billing.bulkAction.submit"),
    from: &[ClaimStatus::Scrubbed],
    to: ClaimStatus::Submitted,
};

const REBILL: Bulk = Bulk {
    step: Step::Rebill,
    value: "rebill",
    label: message!("billing.bulkAction.rebill"),
    from: &TURNED_DOWN,
    to: ClaimStatus::Rebilled,
};

const BULK: [Bulk; 3] = [SCRUB, SUBMIT, REBILL];

pub(crate) const fn step(value: &str) -> Press<'_> {
    let name = "step";
    Press::SubmitAs { name, value }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let queue = Queue {
        state: shown.state,
        claim: shown.claim,
        step: shown.step.unwrap_or_default(),
        ..Queue::default()
    };
    page(&visit, &queue, &Mistakes::default()).await
}

pub(crate) async fn act(change: Change<Queue>) -> Answer<Reply> {
    let mut queue = change.values.clone();
    let none = Mistakes::default();
    if let Some(bulk) = BULK.iter().find(|bulk| bulk.step == queue.step) {
        return take(&change, bulk).await;
    }
    match queue.step {
        Step::Replace => return claim::rebill(&change).await,
        Step::Reopen => return claim::reopen(&change).await,
        Step::Close => queue.claim = None,
        Step::All => {
            let list = List::of(&change, &queue).await?;
            let free = list.shown.iter().filter(|claim| is_free(claim));
            queue.claims = free.map(|claim| claim.id.to_string()).collect();
        }
        _ => {}
    }
    change.ask(page(&change, &queue, &none).await?)
}

/// Whether nothing stands against a claim. One with errors cannot be ticked, because no step would take it.
fn is_free(claim: &ClaimAnswer) -> bool {
    scrub_errors(claim).is_empty()
}

/// The claims of the practice, and those of them that somebody has asked for.
struct List {
    /// Every claim that still waits for something, and of those that are over the latest.
    claims: Vec<ClaimAnswer>,
    /// How many there are in each state.
    counts: Vec<(ClaimStatus, usize)>,
    /// Those that the words of the search mean, whatever state they are in.
    meant: Vec<ClaimAnswer>,
    /// Those that are listed: first what still waits, longest first, and then what is over, latest first.
    shown: Vec<ClaimAnswer>,
    /// How many there are of these, listed or not.
    matching: usize,
    /// How many more claims there are, in accounts that are closed to whoever is looking.
    closed: u64,
    names: Names,
}

impl List {
    async fn of(visit: &Visit, queue: &Queue) -> Answer<Self> {
        let words = queue.words();
        let (mut claims, mut counts, mut closed) = (Vec::new(), Vec::new(), 0);
        for state in STATES {
            let query = ClaimQuery {
                status: Some(state),
                ..ClaimQuery::default()
            };
            // After a year or two nearly every claim is over, and only a search has to go through all of them.
            let (some, count) = if is_over(state) && words.is_empty() {
                let latest = ClaimQuery {
                    paging: Paging {
                        page_size: ROWS,
                        leave_out_closed: Some(Flag::True),
                        ..Paging::default()
                    },
                    order: Direction::Desc,
                    ..query
                };
                let latest: Rows<ClaimAnswer> = visit.find(path::CLAIMS, &latest).await?;
                let count = usize::try_from(latest.page.total);
                closed += latest.left_out.unwrap_or_default();
                (latest.data, count.unwrap_or(usize::MAX))
            } else {
                let (all, more): (Vec<ClaimAnswer>, _) =
                    visit.all_open(path::CLAIMS, &query).await?;
                closed += more;
                let count = all.len();
                (all, count)
            };
            claims.extend(some);
            counts.push((state, count));
        }
        claims.sort_by_key(|claim| {
            let (is_over, since) = (is_over(claim.status), claim.status_since.as_millisecond());
            (is_over, if is_over { -since } else { since })
        });

        let mut people = BTreeSet::new();
        if !words.is_empty() {
            let patients = claims.iter().map(|claim| claim.patient_id);
            let patients = called(visit, patients, words).await?;
            people.extend(patients.into_iter().map(|patient| patient.id));
        }
        let number = words.to_uppercase();
        let is_meant = |claim: &&ClaimAnswer| {
            words.is_empty()
                || people.contains(&claim.patient_id)
                || claim::number(claim).is_some_and(|its| its.to_uppercase().contains(&number))
        };
        let meant: Vec<_> = claims.iter().filter(is_meant).cloned().collect();
        let is_there = |claim: &&ClaimAnswer| queue.state.is_none_or(|state| claim.status == state);
        let matching = if words.is_empty() {
            let asked = |state| queue.state.is_none_or(|one| one == state);
            let counts = counts.iter().filter(|(state, _)| asked(*state));
            counts.map(|(_, count)| count).sum()
        } else {
            meant.iter().filter(is_there).count()
        };
        let shown: Vec<_> = meant
            .iter()
            .filter(is_there)
            .take(ROWS as usize)
            .cloned()
            .collect();
        let names = Names::of(
            visit,
            shown.iter().map(|claim| claim.patient_id),
            shown.iter().map(|claim| claim.payer_id),
        )
        .await;
        Ok(Self {
            claims,
            counts,
            meant,
            shown,
            matching,
            closed,
            names,
        })
    }
}

pub(crate) async fn page(visit: &Visit, queue: &Queue, mistakes: &Mistakes) -> Answer {
    let t = visit.t;
    // An unknown claim has no page. Whether the list came is another question, so this is asked first.
    let open = match queue.claim {
        Some(id) => Some(Record::of(visit, id).await?),
        None => None,
    };
    // What went wrong with the claim that is open is said there, and not behind it.
    let none = Mistakes::default();
    let about_queue = if open.is_some() { &none } else { mistakes };
    let form = Form::sent(queue, about_queue).named(QUEUE);
    let list = List::of(visit, queue).await;
    let (has_list, chosen) = match &list {
        Ok(list) => {
            let ticked = |claim: &&ClaimAnswer| is_free(claim) && queue.has_ticked(claim);
            (true, list.shown.iter().filter(ticked).count())
        }
        Err(_) => (false, 0),
    };
    let above = list.as_ref().ok().map(|list| {
        html! {
            (bands(visit, &list.claims))
            @if list.claims.iter().any(|claim| claim.totals.open_is_worked_out) {
                p class="or-caption" { (say!(t, "billing.claims.workedOut")) }
            }
            // The sums and the counts are without them as well.
            (closed(t, Closed::Accounts, list.closed))
            (Card {
                overline: say!(t, "billing.claims.states"),
                title: say!(t, "billing.claims.filterTitle"),
                body: states(t, queue, &list.counts),
                ..Card::default()
            })
        }
    });
    let subject = say!(t, "billing.claims.subject");
    let list = form.part(visit, subject, list, |list| table(visit, queue, &list))?;
    let list = html! {
        @if let Some(above) = above { (above) }
        (PostForm {
            live: CLAIMS,
            heading: say!(t, "billing.claims.toast.nothingSelected"),
            ..PostForm::new(t, &form, CLAIMS, html! {
                (field!(form.state).hidden())
                (field!(form.q).hidden())
                (list)
            })
        })
    };
    let drawer = open.map(|record| claim::drawer(visit, queue, record, mistakes));
    let body = html! {
        (list)
        @if let Some(drawer) = drawer.transpose()? { (drawer) }
    };
    Ok(Page {
        description: say!(t, "billing.claims.description").to_owned(),
        controls: Some(search(t, queue)),
        actions: steps(t, queue, chosen).filter(|_| has_list),
        commands: has_list.then(|| commands(t)),
        ..Page::new(say!(t, "billing.claims.title"), body)
    })
}

fn search(t: Language, queue: &Queue) -> Html {
    let form = Form::new(queue).named(SEARCH);
    html! {
        (PostForm {
            live: CLAIMS,
            ..PostForm::new(t, &form, CLAIMS, html! {
                (field!(form.state).hidden())
                (queue.ticks())
                (Input {
                    kind: InputKind::Search,
                    label_hidden: true,
                    placeholder: say!(t, "billing.claims.searchPlaceholder"),
                    icon: Some(Icon::Search),
                    class: "or-billing__search",
                    ..field!(form.q).input(say!(t, "billing.claims.search"))
                })
            })
        })
    }
}

/// How many claims have waited as long as each of [`AGES`] says, and what is still open of them. Nobody waits for one that
/// is over.
fn by_age(claims: &[ClaimAnswer], now: Timestamp) -> Vec<(usize, i64)> {
    let of = |place: usize| {
        let old = claims
            .iter()
            .filter(|claim| !is_over(claim.status) && age(days_in_state(claim, now)) == place);
        let open = old.clone().map(|claim| claim.totals.open());
        (old.count(), open.sum())
    };
    (0..AGES.len()).map(of).collect()
}

/// How much money is where, by how long it has been there.
fn bands(visit: &Visit, claims: &[ClaimAnswer]) -> Html {
    let t = visit.t;
    let owed: Vec<_> = AGES
        .iter()
        .zip(by_age(claims, visit.now))
        .map(|(words, (count, open))| {
            let state = counted!(
                t,
                "billing.claims.bandState.one",
                "billing.claims.bandState.other",
                count,
                advice = t.text(words.advice),
            );
            (words, dollars(t, open).text(), state)
        })
        .collect();
    let readouts: Vec<_> = owed
        .iter()
        .map(|(words, amount, state)| VitalStat {
            label: t.text(words.days),
            value: html! { (amount) },
            state: words.tone,
            state_label: state,
            ..VitalStat::default()
        })
        .collect();
    strip(say!(t, "billing.claims.strip"), &readouts)
}

/// The chips for the states. A state that only the API knows, such as "part paid", has one when a claim is in it.
fn states(t: Language, queue: &Queue, counts: &[(ClaimStatus, usize)]) -> Html {
    const RARE: [ClaimStatus; 3] = [
        ClaimStatus::Rejected,
        ClaimStatus::Partial,
        ClaimStatus::Void,
    ];
    let everything = Chip {
        value: "",
        label: say!(t, "billing.claims.all"),
        amount: t.number(counts.iter().map(|(_, count)| count).sum::<usize>()),
        is_on: queue.state.is_none(),
    };
    let one_each = counts.iter().filter_map(|&(state, count)| {
        let is_on = queue.state == Some(state);
        let is_worth_it = count > 0 || is_on || !RARE.contains(&state);
        is_worth_it.then(|| Chip {
            value: stage(state).word,
            label: t.text(stage(state).label),
            amount: t.number(count),
            is_on,
        })
    });
    let shown: Vec<_> = std::iter::once(everything).chain(one_each).collect();
    let buttons = chips("state", say!(t, "billing.claims.stateLegend"), &shown);
    let form = Form::new(queue).named(STATE);
    html! {
        // The address says which state it is, until there are words that it must not say.
        @if queue.words().is_empty() {
            form id=(STATE) method="get" action=(CLAIMS) { (buttons) }
        } @else {
            (PostForm::new(t, &form, CLAIMS, html! { (field!(form.q).hidden()) (buttons) }))
        }
    }
}

/// The buttons for the claims that are ticked: only what a claim in this state can do.
fn steps(t: Language, queue: &Queue, chosen: usize) -> Option<Html> {
    let state = queue.state?;
    let bulk = BULK.iter().find(|bulk| bulk.from.contains(&state))?;
    let button = html! {
        (enter(QUEUE))
        (Button {
            label: t.text(bulk.label),
            icon: Some(Icon::Check),
            press: step(bulk.value),
            form: QUEUE,
            ..Button::default()
        })
    };
    let hint = match chosen {
        0 => say!(t, "billing.claims.selectPrompt").to_owned(),
        count => say!(t, "billing.claims.selectedCount", count = t.number(count)),
    };
    Some(action(&button, &hint))
}

fn commands(t: Language) -> Html {
    let on_ticked = |id, icon, label: Message, words, value| Command {
        words,
        form: QUEUE,
        ..Command::new(id, icon, t.text(label), step(value))
    };
    html! {
        (on_ticked(
            "scrub",
            Icon::ShieldCheck,
            SCRUB.label,
            say!(t, "billing.claims.command.scrub.keywords"),
            SCRUB.value,
        ))
        (on_ticked(
            "submit",
            Icon::Send,
            SUBMIT.label,
            say!(t, "billing.claims.command.submit.keywords"),
            SUBMIT.value,
        ))
        (on_ticked(
            "select-all",
            Icon::CheckCheck,
            message!("billing.claims.command.selectAll"),
            say!(t, "billing.claims.command.selectAll.keywords"),
            "all",
        ))
        (Command {
            words: say!(t, "billing.claims.command.denied.keywords"),
            form: STATE,
            ..Command::new(
                "denied",
                Icon::TriangleAlert,
                say!(t, "billing.claims.command.denied"),
                Press::SubmitAs { name: "state", value: stage(ClaimStatus::Denied).word },
            )
        })
    }
}

fn table(visit: &Visit, queue: &Queue, list: &List) -> Html {
    let t = visit.t;
    if list.shown.is_empty() {
        // With all of them in closed accounts nobody can say that there are no claims.
        let are_closed = list.claims.is_empty() && list.closed > 0;
        return html! { @if !are_closed { (nothing(t, queue)) } };
    }
    let is_listed = |tick: &&String| {
        let mut ids = list.shown.iter().map(|claim| claim.id.to_string());
        ids.any(|id| id == **tick)
    };
    let name = |claim: &ClaimAnswer| claim::called(t, claim, list.names.patient(claim.patient_id));
    html! {
        // What is ticked stays so while a search leaves it out, and no step takes it until it is listed again.
        @for tick in queue.claims.iter().filter(|tick| !is_listed(tick)) {
            input type="hidden" name="claims" value=(tick);
        }
        (Table {
            caption: say!(t, "billing.claimTable.caption"),
            id: "claims",
            rows: &list.shown,
            row_id: &|claim| format!("claim-{}", claim.id),
            columns: &[
                Column {
                    header: say!(t, "billing.claimTable.column.select"),
                    cell: &|claim| html! {
                        (Checkbox {
                            label: &say!(t, "billing.claimTable.select", number = name(claim)),
                            label_hidden: true,
                            name: "claims",
                            value: &claim.id.to_string(),
                            checked: is_free(claim) && queue.has_ticked(claim),
                            disabled: !is_free(claim),
                            ..Checkbox::default()
                        })
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.claim"),
                    mono: true,
                    cell: &|claim| html! {
                        @if let Some(number) = claim::number(claim) { (number) } @else {
                            span class="or-small" { (say!(t, "billing.claim.noNumber")) }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.patient"),
                    cell: &|claim| who(t, list.names.patient(claim.patient_id)),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.serviceDate"),
                    cell: &|claim| html! { (format::date(t, claim.service_date)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.payer"),
                    cell: &|claim| html! { (list.names.payer(t, claim.payer_id)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.billed"),
                    numeric: true,
                    cell: &|claim| html! { (dollars(t, claim.totals.charged_cents)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.status"),
                    cell: &|claim| state(t, claim),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.age"),
                    cell: &|claim| {
                        let days = days_in_state(claim, visit.now);
                        let verdict = AGES.get(age(days)).map_or("", |age| t.text(age.verdict));
                        waiting(t, days, verdict)
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.claimTable.column.actions"),
                    align: Some(Align::Right),
                    cell: &|claim| open(t, queue, claim, &name(claim)),
                    ..Column::default()
                },
            ],
        })
        @if list.shown.len() < list.matching {
            p class="or-caption or-billing__hint" {
                (say!(
                    t,
                    "billing.claims.shownOf",
                    shown = t.number(list.shown.len()),
                    total = t.number(list.matching),
                ))
            }
        }
    }
}

/// The state of a claim, with how many errors keep it there.
fn state(t: Language, claim: &ClaimAnswer) -> Html {
    let shown = stage(claim.status);
    let errors = scrub_errors(claim).len();
    html! {
        span class="or-claim-state" {
            (Badge { label: t.text(shown.label), tone: shown.tone, ..Badge::default() })
            @if errors > 0 {
                (Badge {
                    label: &counted!(
                        t,
                        "billing.claimTable.scrubErrors.one",
                        "billing.claimTable.scrubErrors.other",
                        errors,
                    ),
                    tone: BadgeTone::Danger,
                    ..Badge::default()
                })
            }
        }
    }
}

fn open(t: Language, queue: &Queue, claim: &ClaimAnswer, name: &str) -> Html {
    let (id, there) = (claim.id.to_string(), queue.address(Some(claim.id), None));
    let press = if queue.fits_address() {
        Press::Open(&there)
    } else {
        Press::SubmitAs {
            name: "claim",
            value: &id,
        }
    };
    html! {
        (Button {
            label: say!(t, "billing.claimTable.open"),
            name: &say!(t, "billing.claimTable.openClaim", number = name),
            icon_after: Some(Icon::ArrowRight),
            variant: ButtonVariant::Ghost,
            size: Size::Small,
            press,
            ..Button::default()
        })
    }
}

fn nothing(t: Language, queue: &Queue) -> Html {
    let state = queue.state.map(|state| in_a_sentence(t, state));
    let title = match state {
        Some(state) => say!(t, "billing.claims.empty.filtered", state = state),
        None => say!(t, "billing.claims.empty.title").to_owned(),
    };
    let message = match queue.words() {
        "" => say!(t, "billing.claims.empty.message").to_owned(),
        words => say!(t, "billing.claims.empty.search", query = words),
    };
    html! {
        (EmptyState {
            title: &title,
            message: &message,
            icon: Some(Icon::FileCheck),
            action: Some(html! {
                (Button {
                    label: say!(t, "billing.claims.empty.action"),
                    press: Press::Open(CHARGES),
                    ..Button::default()
                })
            }),
        })
    }
}

fn in_a_sentence(t: Language, state: ClaimStatus) -> String {
    t.text(stage(state).label).to_lowercase()
}

/// What became of the claims that somebody wanted to move.
#[derive(Default)]
struct Outcome {
    moved: usize,
    /// They have errors.
    blocked: usize,
    /// There is no such step from where they are.
    left: usize,
    /// They are still where they were, although the step was sent.
    refused: usize,
    /// No answer came, neither about the step nor about the claim.
    unknown: usize,
    /// They are marked as rebilled, and nothing replaces them yet.
    unreplaced: usize,
}

/// Takes the claims that are ticked and listed one step further, each by itself.
///
/// One that cannot take the step does not hold up the others, and afterwards the page says of every one what became of it.
async fn take(change: &Change<Queue>, bulk: &Bulk) -> Answer<Reply> {
    let (t, queue) = (change.t, &change.values);
    let list = List::of(change, queue).await?;
    // One that has moved on since it was ticked is not listed any more, and whoever ticked it has to be told.
    let ticked: Vec<_> = list
        .meant
        .iter()
        .filter(|claim| queue.has_ticked(claim))
        .collect();
    // One that is over by now may not even be among those that were read.
    let gone = if queue.words().is_empty() {
        queue.claims.len().saturating_sub(ticked.len())
    } else {
        0
    };
    if ticked.is_empty() && gone == 0 {
        let mut mistakes = Mistakes::default();
        let message = say!(t, "billing.claims.toast.nothingSelectedMessage");
        mistakes.at("claims", message);
        return change.again(&mistakes, page(change, queue, &mistakes).await?);
    }
    let mut outcome = Outcome {
        left: gone,
        ..Outcome::default()
    };
    for claim in ticked {
        if !is_free(claim) {
            outcome.blocked += 1;
        } else if !bulk.from.contains(&claim.status) {
            outcome.left += 1;
        } else {
            move_one(change, bulk, claim, &mut outcome).await?;
        }
    }
    change.done(queue.address(None, None), outcome.told(t, bulk))
}

async fn move_one(
    change: &Change<Queue>,
    bulk: &Bulk,
    claim: &ClaimAnswer,
    outcome: &mut Outcome,
) -> Answer<()> {
    let nothing = serde_json::json!({});
    let id = claim.id;
    let moved = match bulk.step {
        Step::Scrub => change
            .post(&path::scrub_claim(id), &nothing)
            .await
            .map(|_: ClaimAnswer| ()),
        Step::Submit => change
            .post(&path::submit_claim(id), &nothing)
            .await
            .map(|_: ClaimAnswer| ()),
        _ => claim::replace(change, claim).await.map(|_| ()),
    };
    if moved.is_ok() {
        outcome.moved += 1;
        return Ok(());
    }
    // The claim itself knows better than an answer that did not come.
    let count = match change.get::<ClaimAnswer>(&path::claim(id)).await {
        Ok(now) if now.status == bulk.to && bulk.step == Step::Rebill => {
            match claim::is_replaced(change, &now).await {
                Ok(true) => &mut outcome.moved,
                Ok(false) => &mut outcome.unreplaced,
                Err(_) => &mut outcome.unknown,
            }
        }
        Ok(now) if now.status == bulk.to => &mut outcome.moved,
        Ok(_) => &mut outcome.refused,
        Err(failure) if failure.kind == FailureKind::SignedOut => return Err(failure),
        Err(Failure { .. }) => &mut outcome.unknown,
    };
    *count += 1;
    Ok(())
}

impl Outcome {
    fn told(&self, t: Language, bulk: &Bulk) -> Told {
        let state = in_a_sentence(t, bulk.to);
        let from = bulk.from.iter().map(|state| in_a_sentence(t, *state));
        let from = t.list(&from.collect::<Vec<_>>());
        let mut parts = Vec::new();
        if self.moved > 0 {
            parts.push(say!(t, "billing.claims.toast.movedTo", state = state));
        }
        if self.blocked > 0 {
            parts.push(counted!(
                t,
                "billing.claims.toast.blocked.one",
                "billing.claims.toast.blocked.other",
                self.blocked,
            ));
        }
        if self.left > 0 {
            parts.push(counted!(
                t,
                "billing.claims.toast.left.one",
                "billing.claims.toast.left.other",
                self.left,
                state = from,
            ));
        }
        if self.refused > 0 {
            parts.push(counted!(
                t,
                "billing.claims.toast.refused.one",
                "billing.claims.toast.refused.other",
                self.refused,
            ));
        }
        if self.unreplaced > 0 {
            parts.push(counted!(
                t,
                "billing.claims.toast.unreplaced.one",
                "billing.claims.toast.unreplaced.other",
                self.unreplaced,
            ));
        }
        if self.unknown > 0 {
            parts.push(counted!(
                t,
                "billing.claims.toast.unknown.one",
                "billing.claims.toast.unknown.other",
                self.unknown,
            ));
        }
        let title = if self.moved > 0 {
            counted!(
                t,
                "billing.claims.toast.bulkDone.one",
                "billing.claims.toast.bulkDone.other",
                self.moved,
                state = state,
            )
        } else {
            say!(t, "billing.claims.toast.noneMoved").to_owned()
        };
        let is_all = parts.len() == usize::from(self.moved > 0);
        if self.moved > 0 && bulk.to == ClaimStatus::Submitted {
            parts.push(say!(t, "billing.claims.toast.unsent").to_owned());
        }
        Told {
            tone: if is_all { Tone::Success } else { Tone::Danger },
            ..Told::done(title, parts.join(" "))
        }
    }
}

#[cfg(test)]
mod tests;
