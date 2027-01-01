//! Who owes what since when: the balances by age, a search, and the ones that somebody ticks for a run.
//!
//! The page has one address, and everything on it is one struct: which balances are listed, the words somebody looks for,
//! what they have ticked, and what lies open beside it. So nothing of it gets lost, whichever button they press.

use std::num::NonZeroUsize;

use maud::{Html, html};
use openrunic_api_payments::worklist::{AgeingBucket, NextAction, WorklistEntry};
use openrunic_app_core::format::{self, Money, beside, sums};
use openrunic_app_core::{
    Answer, Asked, Change, Closed, Command, Form, Mistakes, Page, PostForm, Reply, Visit, address,
    closed, field,
};
use openrunic_database::tables::financial::StatementStatus;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{
    Align, Badge, BadgeTone, Button, ButtonVariant, Card, Checkbox, Column, EmptyState, Icon,
    Input, InputKind, Press, Size, StatusTone, Table, VitalStat,
};
use openrunic_web_claims::shared::{Chip, action, chips, strip, who};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::accounts::{People, worklist};
use crate::run::{self, Batch};
use crate::statement;

/// The address of the page.
pub(crate) const STATEMENTS: &str = "/billing/statements";

/// As many balances as stand on one page.
const ROWS: usize = 100;

/// The ids of its forms: the one around the list, the search, the buckets, and the way to the other pages.
const LIST: &str = "balances";
const SEARCH: &str = "search";
const BUCKETS: &str = "buckets";
const PAGES: &str = "pages";

/// How old a balance is, in the four columns that every report about it has.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Bucket {
    #[serde(rename = "0-30")]
    To30,
    #[serde(rename = "31-60")]
    To60,
    #[serde(rename = "61-90")]
    To90,
    #[serde(rename = "91")]
    Over90,
}

/// The name of the oldest one, which the palette shows as well.
const OVER_90: &str = "91";

/// A bucket, with its name in addresses and what the page says about it.
struct Age {
    bucket: Bucket,
    id: &'static str,
    label: Message,
    verdict: Message,
    tone: StatusTone,
}

const AGES: [Age; 4] = [
    Age {
        bucket: Bucket::To30,
        id: "0-30",
        label: message!("billing.bucket.current"),
        verdict: message!("billing.bucketState.onTrack"),
        tone: StatusTone::Success,
    },
    Age {
        bucket: Bucket::To60,
        id: "31-60",
        label: message!("billing.bucket.days3160"),
        verdict: message!("billing.bucketState.ageing"),
        tone: StatusTone::Neutral,
    },
    Age {
        bucket: Bucket::To90,
        id: "61-90",
        label: message!("billing.bucket.days6190"),
        verdict: message!("billing.bucketState.chase"),
        tone: StatusTone::Danger,
    },
    Age {
        bucket: Bucket::Over90,
        id: OVER_90,
        label: message!("billing.bucket.days91Plus"),
        verdict: message!("billing.bucketState.chase"),
        tone: StatusTone::Danger,
    },
];

impl Bucket {
    /// The API has a column of its own for what is not overdue yet. Here it stands with the first thirty days.
    fn of(entry: &WorklistEntry) -> Self {
        match entry.bucket {
            AgeingBucket::Current | AgeingBucket::To30 => Self::To30,
            AgeingBucket::To60 => Self::To60,
            AgeingBucket::To90 => Self::To90,
            AgeingBucket::Over90 => Self::Over90,
        }
    }
}

/// How old a balance is, as every list has it.
pub(crate) fn age(t: Language, entry: &WorklistEntry) -> Html {
    let age = AGES.iter().find(|age| age.bucket == Bucket::of(entry));
    let tone = match age.map(|age| age.tone) {
        Some(StatusTone::Success) => BadgeTone::Success,
        Some(StatusTone::Danger) => BadgeTone::Danger,
        _ => BadgeTone::Neutral,
    };
    let label = age.map_or("", |age| t.text(age.label));
    html! { (Badge { label, tone, ..Badge::default() }) }
}

/// How often the patient has had it. One that went out without being a notice was sent once as well.
pub(crate) fn times_sent(status: StatementStatus, notices: i32) -> i32 {
    notices.max(i32::from(status == StatementStatus::Sent))
}

/// How far a balance has come. The first notice is the statement itself.
pub(crate) fn stage(t: Language, status: StatementStatus, notices: i32) -> &'static str {
    match (status, notices) {
        (StatementStatus::Draft | StatementStatus::Generated, _) => say!(t, "billing.dunning.none"),
        (_, ..=0) => say!(t, "billing.dunning.sent"),
        (_, 1) => say!(t, "billing.dunning.firstNotice"),
        (_, 2) => say!(t, "billing.dunning.secondNotice"),
        (_, _) => say!(t, "billing.dunning.finalNotice"),
    }
}

/// What the address says.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    #[serde(skip_serializing_if = "Option::is_none")]
    bucket: Option<Bucket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<NonZeroUsize>,
    /// The statement that lies open.
    #[serde(skip_serializing_if = "Option::is_none")]
    statement: Option<Uuid>,
    /// What somebody is asked about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<Step>,
}

/// What the page shows, and what somebody has typed and ticked on it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Balances {
    /// Only those that are so old.
    pub(crate) bucket: Option<Bucket>,
    pub(crate) page: Option<NonZeroUsize>,
    /// What somebody looks for. It is a name most often, so it is sent like a form and never stands in an address.
    pub(crate) q: String,
    /// The statements that are ticked.
    pub(crate) chosen: Vec<String>,
    /// The statement that lies open.
    pub(crate) statement: Option<Uuid>,
    pub(crate) step: Step,
    /// Until when nobody is to be reminded of it.
    pub(crate) until: String,
    /// Why not, or why the practice gives it up.
    pub(crate) reason: String,
    /// When the statement was changed last, as somebody has it before them while they decide about it.
    pub(crate) seen: String,
}

/// Which button it was.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Step {
    /// Show what the words, the bucket and the ticks say.
    #[default]
    Look,
    /// Show every balance, whichever bucket it was.
    Every,
    /// Close what lies open.
    Close,
    /// Tick everything that is listed.
    All,
    /// Ask whether the ticked accounts are to get their next statement.
    AskRun,
    /// Send it to them.
    Run,
    /// Send the statement that lies open.
    Send,
    /// Ask until when to put it on hold, and why.
    AskHold,
    /// Put it on hold.
    Hold,
    /// Ask why to give it up.
    AskWriteOff,
    /// Give it up.
    WriteOff,
}

impl Step {
    /// The question that comes before a step. Whatever is drawn again asks, and does nothing by itself.
    pub(crate) const fn question(self) -> Self {
        match self {
            Self::AskRun | Self::Run => Self::AskRun,
            Self::AskHold | Self::Hold => Self::AskHold,
            Self::AskWriteOff | Self::WriteOff => Self::AskWriteOff,
            _ => Self::Look,
        }
    }
}

pub(crate) const fn step(value: &'static str) -> Press<'static> {
    Press::SubmitAs {
        name: "step",
        value,
    }
}

impl Balances {
    fn words(&self) -> &str {
        self.q.trim()
    }

    fn lists(&self, entry: &WorklistEntry) -> bool {
        self.bucket.is_none_or(|bucket| bucket == Bucket::of(entry))
    }

    pub(crate) fn has_ticked(&self, entry: &WorklistEntry) -> bool {
        self.chosen.contains(&entry.statement_id.to_string())
    }

    /// Whether an address can say all of it. Otherwise whoever goes on takes the words and the ticks along in a form.
    pub(crate) fn fits_address(&self) -> bool {
        self.words().is_empty() && self.chosen.is_empty()
    }

    /// The address of this list, with a statement open beside it or with none. The words are never in it.
    pub(crate) fn address(&self, statement: Option<Uuid>, step: Option<Step>) -> String {
        let (bucket, page) = (self.bucket, self.page);
        address(
            STATEMENTS,
            &Shown {
                bucket,
                page,
                statement,
                step,
            },
        )
    }

    /// The hidden fields that take all of it along, into a dialog and out of it again.
    pub(crate) fn along(&self, form: &Form<'_, Self>) -> Html {
        html! {
            (field!(form.bucket).hidden())
            (field!(form.page).hidden())
            (field!(form.q).hidden())
            (field!(form.statement).hidden())
            (ticks(&self.chosen))
        }
    }

    /// The hidden fields for what somebody has typed into a question, where there is no room to show it.
    pub(crate) fn typed(form: &Form<'_, Self>) -> Html {
        html! {
            (field!(form.step).hidden())
            (field!(form.until).hidden())
            (field!(form.reason).hidden())
            (field!(form.seen).hidden())
        }
    }
}

/// These ticks, where there are no boxes for them.
fn ticks<'a>(statements: impl IntoIterator<Item = &'a String>) -> Html {
    html! {
        @for statement in statements { input type="hidden" name="chosen" value=(statement); }
    }
}

/// What is owed, and the rows that somebody asked for.
pub(crate) struct List {
    /// All of it, for the sums above the list.
    pub(crate) every: Vec<WorklistEntry>,
    /// How many more balances there are, in accounts that are closed to whoever is looking.
    closed: u64,
    /// The rows of this page.
    rows: Vec<WorklistEntry>,
    /// How many rows there are on all pages.
    total: usize,
    page: usize,
    people: People,
}

impl List {
    pub(crate) async fn of(visit: &Visit, balances: &Balances) -> Answer<Self> {
        let (mut every, closed) = worklist(visit).await?;
        every.retain(|entry| entry.action != NextAction::Settled);
        // Whoever owes the most stands at the top, and of two who owe the same whoever has owed it longer.
        every.sort_by_key(|entry| std::cmp::Reverse(entry.balance_cents));
        let mut listed: Vec<_> = every.iter().filter(|entry| balances.lists(entry)).collect();
        let mut meant = None;
        if !balances.words().is_empty() {
            let ids = listed.iter().map(|entry| entry.patient_id);
            let people = People::called(visit, ids, balances.words()).await?;
            listed.retain(|entry| people.get(entry.patient_id).is_some());
            meant = Some(people);
        }
        let total = listed.len();
        // Somebody may have paid since the address was made. Then the nearest page is the last one.
        let page = balances.page.map_or(1, NonZeroUsize::get);
        let page = page.min(total.div_ceil(ROWS)).max(1);
        let rows = listed.into_iter().skip((page - 1) * ROWS).take(ROWS);
        let rows: Vec<_> = rows.cloned().collect();
        let people = match meant {
            Some(people) => people,
            None => People::of(visit, rows.iter().map(|entry| entry.patient_id)).await,
        };
        Ok(Self {
            every,
            closed,
            rows,
            total,
            page,
            people,
        })
    }

    /// Whether there is a box for this tick.
    fn has(&self, tick: &str) -> bool {
        let mut rows = self.rows.iter();
        rows.any(|entry| entry.statement_id.to_string() == tick)
    }

    /// The rows that are ticked. A tick on another page, or on a row that a search has left out, stays, but nobody sees
    /// it, so it does not count and is in no run.
    pub(crate) fn ticked<'a>(
        &'a self,
        balances: &'a Balances,
    ) -> impl Iterator<Item = &'a WorklistEntry> {
        let rows = self.rows.iter();
        rows.filter(|entry| balances.has_ticked(entry))
    }

    /// What is owed in this bucket. What two statements ask for is owed once, for as long as the older one says.
    fn come_to(&self, t: Language, bucket: Bucket) -> String {
        let inside = self
            .every
            .iter()
            .filter(|entry| Bucket::of(entry) == bucket);
        beside(&sums(
            t,
            inside.map(|entry| (&*entry.currency, entry.adds())),
        ))
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let balances = Balances {
        bucket: shown.bucket,
        page: shown.page,
        statement: shown.statement,
        step: shown.step.unwrap_or_default(),
        ..Balances::default()
    };
    page(&visit, &balances, &Mistakes::default()).await
}

pub(crate) async fn act(change: Change<Balances>) -> Answer<Reply> {
    let mut balances = change.values.clone();
    let mut mistakes = Mistakes::default();
    match balances.step {
        Step::Run => return run::send(&change).await,
        Step::Send => return statement::send(&change).await,
        Step::Hold => return statement::hold(&change).await,
        Step::WriteOff => return statement::write_off(&change).await,
        Step::Every => balances.bucket = None,
        Step::Close => (balances.statement, balances.step) = (None, Step::Look),
        Step::All => {
            let Ok(list) = List::of(&change, &balances).await else {
                return not_done(&change, &balances).await;
            };
            let rows = list.rows.iter();
            let rows = rows.filter(|entry| !change.values.has_ticked(entry));
            let rows = rows.map(|entry| entry.statement_id.to_string());
            balances.chosen.extend(rows);
        }
        Step::AskRun => {
            let list = List::of(&change, &balances).await;
            let ticked = list.as_ref().map(|list| list.ticked(&change.values));
            match ticked.map(Iterator::collect::<Vec<_>>).as_deref() {
                Ok([]) => {
                    balances.step = Step::Look;
                    mistakes.at(
                        "",
                        say!(change.t, "billing.statements.toast.nothingSelectedMessage"),
                    );
                    let page = page(&change, &balances, &mistakes).await?;
                    return change.again(&mistakes, page);
                }
                // Whoever has ticked one gets to see the statement itself, which says more than a table with one row.
                Ok([only]) => {
                    balances.statement = Some(only.statement_id);
                    balances.step = Step::Look;
                }
                _ => {}
            }
        }
        _ => {}
    }
    change.ask(page(&change, &balances, &mistakes).await?)
}

/// The page with everything that was chosen and typed, when something could not be read without which nothing can be sent
/// or recorded. The page reads it once more, and by then it may be there, so only this sentence says that nothing became
/// of what somebody has pressed.
pub(crate) async fn not_done(change: &Change<Balances>, balances: &Balances) -> Answer<Reply> {
    let mut mistakes = Mistakes::default();
    mistakes.at("", say!(change.t, "billing.statements.notDone"));
    let page = page(change, balances, &mistakes).await?;
    change.again(&mistakes, page)
}

pub(crate) async fn page(visit: &Visit, balances: &Balances, mistakes: &Mistakes) -> Answer {
    let t = visit.t;
    let balances = &Balances {
        step: balances.step.question(),
        ..balances.clone()
    };
    let list = List::of(visit, balances).await;
    let dialog = match (&list, balances.statement) {
        (Ok(list), Some(id)) => Some(statement::dialog(visit, balances, list, id, mistakes).await?),
        (Ok(list), None) if balances.step == Step::AskRun => Some(run::drawer(
            t,
            balances,
            &Batch::of(visit, balances, list).await,
        )),
        _ => None,
    };
    // What went wrong with what lies open is said there, and not behind it.
    let none = Mistakes::default();
    let about_list = if dialog.is_some() { &none } else { mistakes };
    let form = Form::sent(balances, about_list).named(LIST);
    let ticked = list
        .as_ref()
        .map_or(0, |list| list.ticked(balances).count());
    let heading = match ticked {
        0 => say!(t, "billing.statements.toast.nothingSelected"),
        _ => say!(t, "billing.statementDrawer.runTitle"),
    };
    let has_rows = list.as_ref().is_ok_and(|list| !list.rows.is_empty());
    let has_come = list.is_ok();
    let search = Form::new(balances).named(SEARCH);
    let controls = looking(t, balances, &search, has_come);
    let subject = say!(t, "billing.statements.subject");
    let draw = |list: List| {
        html! {
            (by_age(t, balances, &list))
            // Whoever adds up the rows comes to more.
            @if list.every.iter().any(|entry| entry.adds() != i64::from(entry.balance_cents)) {
                p class="or-caption" { (say!(t, "billing.statements.counted")) }
            }
            // The sums are without them as well.
            (closed(t, Closed::Accounts, list.closed))
            @if list.rows.is_empty() {
                // With all of them in closed accounts nobody can say that nothing is owed.
                @if !list.every.is_empty() || list.closed == 0 { (nothing(t, balances)) }
            } @else {
                (PostForm {
                    live: STATEMENTS,
                    class: "or-balances",
                    heading,
                    ..PostForm::new(t, &form, STATEMENTS, html! {
                        (field!(form.bucket).hidden())
                        (field!(form.page).hidden())
                        (field!(form.q).hidden())
                        (ticks(balances.chosen.iter().filter(|tick| !list.has(tick))))
                        (table(visit, balances, &form, &list))
                    })
                })
                (pages(t, balances, &list))
            }
        }
    };
    // The words are nowhere but in the form for the search, and neither is what was typed into a question, so trying
    // again sends that.
    let has_typed = !balances.until.is_empty() || !balances.reason.is_empty();
    let list = if balances.fits_address() && !has_typed {
        visit.part(subject, list, draw)?
    } else {
        search.part(visit, subject, list, draw)?
    };
    let body = html! {
        @if !has_rows { (form.summary(t)) }
        (list)
        @if let Some(dialog) = dialog { (dialog) }
    };
    Ok(Page {
        description: say!(t, "billing.statements.description").to_owned(),
        controls: Some(controls),
        actions: has_rows.then(|| {
            let button = html! {
                (Button {
                    label: say!(t, "billing.statements.previewRun"),
                    icon: Some(Icon::Mail),
                    press: step("ask-run"),
                    form: LIST,
                    ..Button::default()
                })
            };
            let hint = match ticked {
                0 => say!(t, "billing.statements.selectPrompt").to_owned(),
                count => say!(
                    t,
                    "billing.statements.selectedCount",
                    count = t.number(count)
                ),
            };
            action(&button, &hint)
        }),
        commands: Some(commands(t, balances, has_rows, has_come)),
        ..Page::new(say!(t, "billing.statements.title"), body)
    })
}

/// The field for the words. What is ticked stays ticked while somebody looks for more.
///
/// Whoever tries again after the list did not come sends this form, so it has what lay open and what was typed there.
fn looking(t: Language, balances: &Balances, form: &Form<'_, Balances>, has_come: bool) -> Html {
    html! {
        (PostForm {
            live: STATEMENTS,
            ..PostForm::new(t, form, STATEMENTS, html! {
                (field!(form.bucket).hidden())
                (ticks(&balances.chosen))
                @if !has_come {
                    (field!(form.page).hidden())
                    (field!(form.statement).hidden())
                    (Balances::typed(form))
                }
                (Input {
                    kind: InputKind::Search,
                    label_hidden: true,
                    placeholder: say!(t, "billing.statements.searchPlaceholder"),
                    icon: Some(Icon::Search),
                    class: "or-billing__search",
                    ..field!(form.q).input(say!(t, "billing.statements.search"))
                })
            })
        })
    }
}

/// What the palette can do. It keeps the words, as the chips do. The oldest balances alone would hide some of what is ticked,
/// so they come without the ticks, and every balance hides none and comes with them.
fn commands(t: Language, balances: &Balances, has_rows: bool, has_come: bool) -> Html {
    let over_90 = Balances {
        bucket: Some(Bucket::Over90),
        ..Balances::default()
    }
    .address(None, None);
    let fits = balances.fits_address();
    html! {
        @if has_rows {
            (Command {
                words: say!(t, "billing.statements.command.run.keywords"),
                form: LIST,
                ..Command::new("statement-run", Icon::Mail, say!(t, "billing.statements.command.run"), step("ask-run"))
            })
            (Command {
                words: say!(t, "billing.statements.command.selectAll.keywords"),
                form: LIST,
                ..Command::new(
                    "select-all",
                    Icon::CheckCheck,
                    say!(t, "billing.statements.command.selectAll"),
                    step("all"),
                )
            })
        }
        // Without the list there are no chips, and only trying again takes the words and the ticks along.
        @if fits || has_come {
            (Command {
                words: say!(t, "billing.statements.command.over90.keywords"),
                form: if fits { "" } else { BUCKETS },
                ..Command::new(
                    "over-90",
                    Icon::TriangleAlert,
                    say!(t, "billing.statements.command.over90"),
                    if fits {
                        Press::Open(&over_90)
                    } else {
                        Press::SubmitAs { name: "bucket", value: OVER_90 }
                    },
                )
            })
            (Command {
                words: say!(t, "billing.statements.command.all.keywords"),
                form: if fits { "" } else { SEARCH },
                ..Command::new(
                    "every-balance",
                    Icon::List,
                    say!(t, "billing.statements.command.all"),
                    if fits { Press::Open(STATEMENTS) } else { step("every") },
                )
            })
        }
    }
}

/// What is owed in each bucket, and the chips that show only one of them. Both are about everything that is owed, whatever
/// somebody looks for.
fn by_age(t: Language, balances: &Balances, list: &List) -> Html {
    let sums = AGES.map(|age| list.come_to(t, age.bucket));
    let ages = || AGES.iter().zip(&sums);
    let readouts: Vec<_> = ages()
        .map(|(age, sum)| VitalStat {
            label: t.text(age.label),
            value: html! { (sum) },
            state: age.tone,
            state_label: t.text(age.verdict),
            ..VitalStat::default()
        })
        .collect();
    let all = Chip {
        value: "",
        label: say!(t, "billing.statements.all"),
        amount: t.number(list.every.len()),
        is_on: balances.bucket.is_none(),
    };
    let one_each = ages().map(|(age, sum)| Chip {
        value: age.id,
        label: t.text(age.label),
        amount: sum.clone(),
        is_on: balances.bucket == Some(age.bucket),
    });
    let buttons: Vec<_> = std::iter::once(all).chain(one_each).collect();
    let buttons = chips(
        "bucket",
        say!(t, "billing.statements.bucketLegend"),
        &buttons,
    );
    let form = Form::new(balances).named(BUCKETS);
    html! {
        (strip(say!(t, "billing.statements.strip"), &readouts))
        (Card {
            overline: say!(t, "billing.statements.ageing"),
            title: say!(t, "billing.statements.filterTitle"),
            body: html! {
                // The address says which bucket it is, until there are words that it must not say.
                @if balances.words().is_empty() {
                    form id=(BUCKETS) method="get" action=(STATEMENTS) { (buttons) }
                } @else {
                    (PostForm::new(t, &form, STATEMENTS, html! { (field!(form.q).hidden()) (buttons) }))
                }
            },
            ..Card::default()
        })
    }
}

fn nothing(t: Language, balances: &Balances) -> Html {
    let age = AGES.iter().find(|age| balances.bucket == Some(age.bucket));
    let title = age.map_or_else(
        || say!(t, "billing.statements.empty.title").to_owned(),
        |age| {
            say!(
                t,
                "billing.statements.empty.filtered",
                bucket = t.text(age.label).to_lowercase()
            )
        },
    );
    html! {
        (EmptyState {
            title: &title,
            message: say!(t, "billing.statements.empty.message"),
            icon: Some(Icon::Mail),
            action: Some(html! {
                (Button {
                    label: say!(t, "billing.statements.empty.action"),
                    variant: ButtonVariant::Primary,
                    press: Press::Open("/billing/remittance"),
                    ..Button::default()
                })
            }),
        })
    }
}

fn table(visit: &Visit, balances: &Balances, form: &Form<'_, Balances>, list: &List) -> Html {
    let t = visit.t;
    let people = &list.people;
    let chosen = field!(form.chosen);
    html! {
        (Table {
            caption: say!(t, "billing.statements.caption"),
            rows: &list.rows,
            row_id: &|entry: &WorklistEntry| format!("statement-{}", entry.statement_id),
            columns: &[
                Column {
                    header: say!(t, "billing.statements.column.select"),
                    cell: &|entry| {
                        let name = people.listing(t, entry.patient_id);
                        let label = say!(t, "billing.statements.select", name = name);
                        let id = entry.statement_id.to_string();
                        html! { (Checkbox { label_hidden: true, ..chosen.option(&label, &id) }) }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.patient"),
                    cell: &|entry| who(t, people.get(entry.patient_id)),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.balance"),
                    numeric: true,
                    cell: &|entry| html! { (Money::new(t, entry.balance_cents, &entry.currency)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.bucket"),
                    cell: &|entry| html! { span class="or-claim-state" { (age(t, entry)) } },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.statements"),
                    numeric: true,
                    cell: &|entry| html! { (t.number(times_sent(entry.status, entry.notices_sent))) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.lastPayment"),
                    cell: &|entry| last_payment(visit, entry),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.dunning"),
                    cell: &|entry| html! {
                        span class="or-small" { (stage(t, entry.status, entry.notices_sent)) }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statements.column.actions"),
                    align: Some(Align::Right),
                    cell: &|entry| open(t, balances, entry, &people.listing(t, entry.patient_id)),
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
    }
}

fn last_payment(visit: &Visit, entry: &WorklistEntry) -> Html {
    let t = visit.t;
    html! {
        @if let Some((at, cents)) = entry.last_payment_at.zip(entry.last_payment_cents) {
            // Whoever owes euros may have paid dollars last.
            @let currency = entry.last_payment_currency.as_ref().unwrap_or(&entry.currency);
            span class="or-claim-age" {
                span { (format::recent_date(t, at.day(), visit.now)) }
                " "
                span class="or-mono or-caption" { (Money::new(t, cents, currency).text()) }
            }
        } @else {
            (say!(t, "billing.statements.noneRecorded"))
        }
    }
}

fn open(t: Language, balances: &Balances, entry: &WorklistEntry, name: &str) -> Html {
    let id = entry.statement_id;
    let (value, there) = (id.to_string(), balances.address(Some(id), None));
    let press = if balances.fits_address() {
        Press::Open(&there)
    } else {
        Press::SubmitAs {
            name: "statement",
            value: &value,
        }
    };
    html! {
        (Button {
            label: say!(t, "billing.statements.preview"),
            name: &say!(t, "billing.statements.previewFor", name = name),
            icon_after: Some(Icon::ArrowRight),
            variant: ButtonVariant::Ghost,
            size: Size::Small,
            press,
            ..Button::default()
        })
    }
}

/// The way to the other pages, where more is owed than fits on one.
fn pages(t: Language, balances: &Balances, list: &List) -> Html {
    let last = list.total.div_ceil(ROWS);
    if last < 2 {
        return Html::default();
    }
    let turn = |page: usize, label| {
        let there = Balances {
            page: NonZeroUsize::new(page),
            ..Balances::clone(balances)
        }
        .address(None, None);
        let value = page.to_string();
        let press = if balances.fits_address() {
            Press::Open(&there)
        } else {
            Press::SubmitAs {
                name: "page",
                value: &value,
            }
        };
        html! {
            (Button { label, variant: ButtonVariant::Ghost, size: Size::Small, press, ..Button::default() })
        }
    };
    let (shown, total) = (t.number(list.rows.len()), t.number(list.total));
    let form = Form::new(balances).named(PAGES);
    let ways = html! {
        nav class="or-row-actions" aria-label=(say!(t, "billing.statements.pages")) {
            @if list.page > 1 { (turn(list.page - 1, say!(t, "billing.statements.previousPage"))) }
            @if list.page < last { (turn(list.page + 1, say!(t, "billing.statements.nextPage"))) }
        }
    };
    html! {
        p class="or-caption" { (say!(t, "billing.statements.shown", shown = shown, total = total)) }
        @if balances.fits_address() {
            (ways)
        } @else {
            (PostForm::new(t, &form, STATEMENTS, html! {
                (field!(form.bucket).hidden())
                (field!(form.q).hidden())
                (ticks(&balances.chosen))
                (ways)
            }))
        }
    }
}
