//! Writing orders for a patient: putting them on a list, looking the list over, and signing it or leaving it for
//! somebody who will.
//!
//! It is one form that carries the whole list, so every button works without the program in the browser. Nothing is
//! recorded before the list is pended or signed.

use std::cmp::Reverse;

use jiff::{SignedDuration, Timestamp};
use maud::{Html, html};
use openrunic_api_clinical::path::PROBLEMS;
use openrunic_api_clinical::problems::{ProblemAnswer, ProblemQuery};
use openrunic_api_core::{Flag, Nothing, Page as Rows, Paging, Permission};
use openrunic_api_orders::orders::{
    LONGEST_PERFORMER, NewOrder, OrderAnswer, OrderChange, OrderQuery,
};
use openrunic_api_orders::path;
use openrunic_api_patients::path::{PATIENTS, patient as patient_path};
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery, PatientSort};
use openrunic_api_platform::path::ME;
use openrunic_api_platform::session::MeAnswer;
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, FailureKind, Form, Message, Mistakes, Page, PostForm,
    Reply, Visit, address, field, format, rows,
};
use openrunic_database::tables::clinical::ConditionClinicalStatus;
use openrunic_database::tables::orders::{
    OrderPriority, ServiceRequestCategory as Category, ServiceRequestIntent,
    ServiceRequestStatus as Status,
};
use openrunic_fhir::system::ORDER_CATALOGUE;
use openrunic_i18n::{Language, Message as Words, counted, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Column, EmptyState,
    Icon, Input, InputKind, Press, Select, Size, Table, Tag,
};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::catalogue::{self, Entry, SPECIMENS};
use crate::orders::{ORDERS, priority, state};
use crate::question::{Question, step};

/// The address of the composer.
pub(crate) const NEW: &str = "/orders/new";

/// The id of the form with the list, and the beginning of the ids in it.
const FORM: &str = "composer";

/// The id of the form that says whom the orders are for.
const PATIENT: &str = "ordering-for";

/// The id of the list of everything that can be ordered.
const MATCHES: &str = "order-matches";

/// As many patients as the API gives at once.
const LISTED: u32 = 100;

/// How many of the favourites the command palette has as well.
const COMMANDS: usize = 4;

/// How long after an order the same one is worth a second look.
const RECENT: SignedDuration = SignedDuration::from_hours(7 * 24);

/// How long an order is worth mentioning at all.
const REMEMBERED: SignedDuration = SignedDuration::from_hours(365 * 24);

/// The address for writing orders for a patient, or for signing the one that is recorded already.
pub(crate) fn address_of(patient: Uuid, order: Option<Uuid>) -> String {
    let shown = Shown {
        patient: Some(patient),
        order,
        cleared: None,
    };
    address(NEW, &shown)
}

/// Whether nobody has signed an order in this state yet.
pub(crate) const fn is_unsigned(status: Status) -> bool {
    matches!(status, Status::Draft | Status::Pended)
}

/// Whether an order in this state still has its result ahead.
pub(crate) const fn is_open(status: Status) -> bool {
    matches!(
        status,
        Status::Draft | Status::Pended | Status::Signed | Status::Transmitted | Status::InProgress
    )
}

/// What the address says.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// Whom the orders are for. Nobody is chosen until somebody does: an order for whoever comes first in the alphabet
    /// is an order for the wrong patient.
    patient: Option<Uuid>,
    /// An order that is recorded already and waits for its signature.
    order: Option<Uuid>,
    /// Whether there were orders on the list for somebody else a moment ago.
    cleared: Option<bool>,
}

/// Which of the two steps is on the page.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    #[default]
    Build,
    Review,
}

/// What was pressed, apart from the buttons that belong to one order.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    /// Back to building.
    Build,
    /// On to the review.
    Review,
    /// Leave the orders for somebody else to sign.
    Pend,
    /// Ask whether to sign them.
    Sign,
    /// Yes, sign them.
    Confirm,
}

/// Why something is ordered although the same thing was ordered before.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Reason {
    Rejected,
    Change,
    Sooner,
}

const REASONS: [Reason; 3] = [Reason::Rejected, Reason::Change, Reason::Sooner];

impl Reason {
    const fn words(self) -> Words {
        match self {
            Self::Rejected => message!("orders.warning.reason.rejected"),
            Self::Change => message!("orders.warning.reason.change"),
            Self::Sooner => message!("orders.warning.reason.sooner"),
        }
    }
}

/// The list as it is sent.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    lines: Vec<Line>,
    stage: Stage,
    /// What is typed to find something in the catalogue.
    search: String,
    /// What is typed to find a patient. It never stands in the address, because it is a name.
    find: String,
    step: Option<Step>,
    /// The code of what is to be put on the list.
    add: String,
    /// The order that is to be taken off it.
    remove: Option<Uuid>,
    /// The order whose warning somebody has answered, and the one whose answer is taken back.
    clear: Option<Uuid>,
    restore: Option<Uuid>,
}

/// One order on the list, with everything there is to know about it: until it is recorded it stands nowhere else.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    /// Tells it from every other order. It becomes the number of the requisition, so an order that is sent a second
    /// time, because nobody has heard the answer to the first, is found instead of recorded again.
    number: Uuid,
    /// The order in the ledger, where somebody has opened it from there.
    order: Option<Uuid>,
    /// When it was changed last before it was shown here, as far as it stands in the ledger.
    seen: Option<Instant>,
    /// What is noted there about it. The page shows it and does not change it.
    #[serde(default)]
    noted: String,
    code: String,
    system: String,
    name: String,
    category: Category,
    /// Who carries it out, as somebody has typed it. It is empty until then, and may stay so.
    destination: String,
    /// How soon the result comes, which the catalogue used to say. Nothing reads it. A list that was on a screen at that
    /// time still sends it, and a form with a field that nobody knows is refused.
    #[serde(default, rename = "turnaround", skip_serializing)]
    _turnaround: IgnoredAny,
    priority: OrderPriority,
    specimen: String,
    diagnosis: String,
    reason: Option<Reason>,
    /// Whether somebody has answered the warning about it.
    cleared: bool,
}

impl Line {
    /// Something from the catalogue, with everything filled in that can be foreseen.
    fn of(entry: &Entry, problems: &[ProblemAnswer]) -> Self {
        let reason = entry.reason(problems);
        Self {
            number: Uuid::now_v7(),
            order: None,
            seen: None,
            noted: String::new(),
            code: entry.code.to_owned(),
            system: ORDER_CATALOGUE.to_owned(),
            name: entry.name.to_owned(),
            category: entry.category,
            destination: String::new(),
            _turnaround: IgnoredAny,
            priority: OrderPriority::Routine,
            specimen: entry.specimen.to_owned(),
            diagnosis: reason
                .map(|problem| problem.code.clone())
                .unwrap_or_default(),
            reason: None,
            cleared: false,
        }
    }

    /// An order that is recorded already.
    fn recorded(order: &OrderAnswer) -> Self {
        let destination = order.performing_lab_name.as_deref().unwrap_or_default();
        Self {
            number: Uuid::now_v7(),
            order: Some(order.id),
            seen: Some(order.updated_at),
            noted: order.note.clone().unwrap_or_default(),
            code: order.code.clone(),
            system: order.code_system.clone(),
            name: order.display.clone(),
            category: order.category,
            destination: destination.trim().to_owned(),
            _turnaround: IgnoredAny,
            priority: order.priority,
            specimen: order.specimen_type_code.clone().unwrap_or_default(),
            diagnosis: order.reason_codes.first().cloned().unwrap_or_default(),
            reason: None,
            cleared: false,
        }
    }

    /// The number of the requisition: the half of the other number that is chance, which is enough to tell the orders
    /// of a patient apart and short enough to be read out on the telephone.
    fn requisition(&self) -> String {
        let number = self.number.simple().to_string().to_uppercase();
        let chance = number.get(20..).unwrap_or_default();
        format!("REQ-{chance}")
    }

    /// Whether this is the order in the ledger.
    fn is(&self, order: &OrderAnswer) -> bool {
        self.order == Some(order.id)
            || order.requisition_number.as_deref() == Some(&*self.requisition())
    }

    /// Whether the page says the same about it as the ledger. Why it is ordered again does not count: that is noted
    /// when it is recorded, and stands on the page as the answer to a warning.
    fn agrees_with(&self, t: Language, order: &OrderAnswer) -> bool {
        let there = Self::recorded(order);
        let of = |line: &Self| {
            (
                (
                    line.code.clone(),
                    line.name.clone(),
                    line.destination.clone(),
                ),
                (line.priority, line.specimen.clone(), line.diagnosis.clone()),
            )
        };
        let reason = self.note(t);
        let is_noted = |line: &&str| Some(*line) != reason.as_deref();
        // Line by line, because a form sends a note back with other line breaks.
        let (here, noted) = (self.noted.lines(), there.noted.lines());
        of(self) == of(&there) && here.filter(is_noted).eq(noted.filter(is_noted))
    }

    /// Whether there is nothing left to decide about it here, because somebody has signed it already or called it
    /// off. When it was signed as it stands here, only the answer to a first attempt got lost, and that is no news.
    fn is_overtaken_by(&self, t: Language, order: &OrderAnswer, signs: bool) -> bool {
        let is_over = matches!(order.status, Status::Cancelled | Status::EnteredInError);
        !is_unsigned(order.status) && (!signs || is_over || !self.agrees_with(t, order))
    }

    /// Whether somebody else has changed it since it was shown, so that nobody has seen what would be signed.
    fn is_outdated_by(&self, t: Language, order: &OrderAnswer) -> bool {
        self.seen.is_some_and(|seen| seen != order.updated_at) && !self.agrees_with(t, order)
    }

    /// The same order with what the ledger says now. The answer to a warning stays: it is about another order.
    fn read_again(&self, order: &OrderAnswer) -> Self {
        Self {
            number: self.number,
            reason: self.reason,
            cleared: self.cleared,
            ..Self::recorded(order)
        }
    }

    /// What the ledger has to say about it that makes it worth a second look.
    fn warning<'a>(&self, known: &'a [OrderAnswer], now: Timestamp) -> Option<Warning<'a>> {
        let same = known.iter().filter(|order| order.code == self.code);
        let newest = |fits: fn(Status) -> bool| {
            let fitting = same.clone().filter(|order| fits(order.status));
            fitting.max_by_key(|order| *order.requested_at)
        };
        if let Some(before) = newest(is_open) {
            return Some(Warning {
                tier: Tier::Critical,
                before,
            });
        }
        let before = newest(|status| matches!(status, Status::Resulted | Status::Completed))?;
        let tier = match now.duration_since(*before.requested_at) {
            age if age <= RECENT => Tier::Caution,
            age if age <= REMEMBERED => Tier::Info,
            _ => return None,
        };
        Some(Warning { tier, before })
    }

    /// Whether a warning about it stands in the way of a signature.
    fn is_held_by(&self, warning: &Warning<'_>) -> bool {
        warning.tier == Tier::Critical && !(self.cleared && self.reason.is_some())
    }

    /// Why it is ordered in spite of a warning, for the record.
    fn note(&self, t: Language) -> Option<String> {
        let reason = self.reason.filter(|_| self.cleared)?;
        Some(say!(
            t,
            "orders.warning.note",
            reason = t.text(reason.words())
        ))
    }

    /// The order as it is recorded for the first time. It is pended until somebody signs it.
    fn new_order(&self, t: Language, patient: Uuid, by: Uuid) -> NewOrder {
        let given = |text: &String| (!text.is_empty()).then(|| text.clone());
        NewOrder {
            patient_id: patient,
            encounter_id: None,
            ordered_by_id: by,
            category: Some(self.category),
            status: Some(Status::Pended),
            intent: Some(ServiceRequestIntent::Order),
            code: self.code.clone(),
            code_system: self.system.clone(),
            display: self.name.clone(),
            details: OrderChange {
                priority: Some(self.priority),
                specimen_type_code: given(&self.specimen),
                reason_codes: Some(given(&self.diagnosis).into_iter().collect()),
                note: self.note(t),
                requisition_number: Some(self.requisition()),
                performing_lab_name: given(&self.destination),
                ..OrderChange::default()
            },
        }
    }

    /// Why what stands here about where it goes cannot be recorded. `there` is the order in the ledger, if there is one.
    ///
    /// The API leaves alone what is not said. So a destination that somebody has emptied would stay on record, under a
    /// message that there is none.
    fn misdirected(&self, t: Language, there: Option<&OrderAnswer>) -> Option<String> {
        let order = self.name.as_str();
        if self.destination.chars().count() > LONGEST_PERFORMER {
            return Some(say!(
                t,
                "orders.new.blocker.destinationTooLong",
                order = order,
                count = t.number(LONGEST_PERFORMER as u64)
            ));
        }
        let is_kept = there.is_some_and(|there| !Self::recorded(there).destination.is_empty());
        (is_kept && self.destination.is_empty())
            .then(|| say!(t, "orders.new.blocker.destinationKept", order = order))
    }

    /// What is different here from the order in the ledger, or `None` when nothing is.
    fn change(&self, t: Language, there: &OrderAnswer) -> Option<OrderChange> {
        let mut change = OrderChange::default();
        if self.priority != there.priority {
            change.priority = Some(self.priority);
        }
        if !self.specimen.is_empty() && there.specimen_type_code.as_ref() != Some(&self.specimen) {
            change.specimen_type_code = Some(self.specimen.clone());
        }
        if self.destination != Self::recorded(there).destination {
            change.performing_lab_name = Some(self.destination.clone());
        }
        let first = there
            .reason_codes
            .first()
            .map(String::as_str)
            .unwrap_or_default();
        if self.diagnosis != first {
            // The page shows the first one. The others were chosen by somebody as well.
            let others = there.reason_codes.iter().skip(1).cloned();
            let first = (!self.diagnosis.is_empty()).then(|| self.diagnosis.clone());
            change.reason_codes = Some(first.into_iter().chain(others).collect());
        }
        // Why it is ordered again goes below what somebody has noted before, and only once.
        let noted = there.note.as_deref().unwrap_or_default();
        let reason = self.note(t);
        let reason = reason.filter(|reason| !noted.lines().any(|line| line == reason));
        change.note = reason.map(|reason| match noted {
            "" => reason,
            noted => format!("{noted}\n{reason}"),
        });
        (change != OrderChange::default()).then_some(change)
    }
}

/// How serious a warning is.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Tier {
    /// Good to know. There is nothing to do about it.
    Info,
    /// Somebody should have seen it.
    Caution,
    /// Nothing is signed before somebody says why it is ordered all the same.
    Critical,
}

/// The same thing was ordered before.
struct Warning<'a> {
    tier: Tier,
    before: &'a OrderAnswer,
}

impl Warning<'_> {
    fn title(&self, t: Language) -> String {
        let order = self.before.display.as_str();
        let date = format::date(t, self.before.requested_at.day());
        match self.tier {
            Tier::Critical => say!(t, "orders.warning.open.title", order = order, date = date),
            Tier::Caution => say!(t, "orders.warning.recent.title", order = order, date = date),
            Tier::Info => say!(t, "orders.warning.before.title", order = order, date = date),
        }
    }

    fn detail(&self, t: Language) -> String {
        match self.tier {
            Tier::Critical => {
                let status = t.text(state(self.before.status)).to_lowercase();
                say!(t, "orders.warning.open.detail", status = status)
            }
            Tier::Caution => say!(t, "orders.warning.recent.detail").to_owned(),
            Tier::Info => say!(t, "orders.warning.before.detail").to_owned(),
        }
    }
}

impl Draft {
    /// Does what a button that belongs to one order asks for, and says what is wrong with that.
    fn press(&mut self, sheet: &Sheet<'_>) -> Mistakes {
        let mut mistakes = Mistakes::default();
        for line in &mut self.lines {
            line.destination = line.destination.trim().to_owned();
        }
        // The same thing can be wanted twice. The catalogue says beside its name that it is on the list already.
        if let Some(entry) = catalogue::entry(&std::mem::take(&mut self.add)) {
            let mut line = Line::of(entry, sheet.problems());
            // Six tests mostly go to the same laboratory, and nobody types it six times.
            let says_where =
                |before: &&Line| before.category == line.category && !before.destination.is_empty();
            if let Some(before) = self.lines.iter().rfind(says_where) {
                line.destination.clone_from(&before.destination);
            }
            self.lines.push(line);
            self.search.clear();
        }
        if let Some(removed) = self.remove.take() {
            self.lines.retain(|line| line.number != removed);
        }
        let (cleared, restored) = (self.clear.take(), self.restore.take());
        for (row, line) in self.lines.iter_mut().enumerate() {
            if Some(line.number) == restored {
                line.cleared = false;
            } else if Some(line.number) == cleared {
                let warning = line.warning(sheet.orders(), sheet.visit.now);
                let needs_reason = warning.is_some_and(|warning| warning.tier == Tier::Critical);
                line.cleared = !needs_reason || line.reason.is_some();
                if !line.cleared {
                    let text = say!(sheet.visit.t, "orders.warning.reasonMissing");
                    mistakes.within("lines", row, mistake("reason", text));
                }
            }
        }
        match self.step {
            Some(Step::Build) => self.stage = Stage::Build,
            Some(Step::Review | Step::Sign | Step::Confirm) => self.stage = Stage::Review,
            Some(Step::Pend) | None => {}
        }
        mistakes
    }

    /// What has to be settled before anything is signed, in the order in which somebody does that.
    fn open_questions(&self, sheet: &Sheet<'_>) -> Mistakes {
        let t = sheet.visit.t;
        let mut open = Mistakes::default();
        for (row, line) in self.lines.iter().enumerate() {
            let warning = line.warning(sheet.orders(), sheet.visit.now);
            if let Some(warning) = warning.filter(|warning| line.is_held_by(warning)) {
                let text = say!(t, "orders.new.blocker.critical", warning = warning.title(t));
                open.within("lines", row, mistake("reason", text));
            }
        }
        for (row, line) in self.lines.iter().enumerate() {
            if line.diagnosis.is_empty() {
                let text = say!(
                    t,
                    "orders.new.blocker.noDiagnosis",
                    order = line.name.as_str()
                );
                open.within("lines", row, mistake("diagnosis", text));
            }
        }
        open
    }
}

fn mistake(name: &str, text: impl Into<String>) -> Mistakes {
    let mut mistake = Mistakes::default();
    mistake.at(name, text);
    mistake
}

/// Who is ordering. Whoever the API would refuse is told so before they have written anything.
async fn orderer(visit: &Visit) -> Answer<Uuid> {
    let me: MeAnswer = visit.get(ME).await?;
    let may_order = me.permissions.contains(&Permission::OrderWrite);
    me.user_id.filter(|_| may_order).ok_or_else(|| {
        let subject = say!(visit.t, "orders.new.subject");
        Failure::new(FailureKind::Forbidden).about(subject)
    })
}

pub(crate) async fn show(visit: Visit, Asked(mut shown): Asked<Shown>) -> Answer {
    let t = visit.t;
    match orderer(&visit).await {
        // When nobody can say who is there, the API decides when the orders are sent.
        Ok(_) => {}
        Err(failure) if failure.kind != FailureKind::Forbidden => {}
        Err(refused) => return Err(refused),
    }
    let mut draft = Draft::default();
    let mut said = shown.cleared.filter(|was| *was).map(|_| {
        notice(
            t,
            "draft-cleared",
            say!(t, "orders.new.cleared.title"),
            say!(t, "orders.new.cleared.message"),
        )
    });
    if let Some(id) = shown.order {
        let about = |failure: Failure| failure.in_a_chart(say!(t, "orders.one.subject"));
        let order: OrderAnswer = visit.get(&path::order(id)).await.map_err(about)?;
        shown.patient = Some(order.patient_id);
        if is_unsigned(order.status) {
            draft.lines.push(Line::recorded(&order));
            draft.stage = Stage::Review;
        } else {
            let status = t.text(state(order.status)).to_lowercase();
            let title = say!(t, "orders.new.notPended.title");
            let message = say!(t, "orders.new.notPended.message", status = status);
            said = Some(notice(t, "not-pended", title, &message));
        }
    }
    let mut sheet = Sheet::read(&visit, shown, &draft).await;
    if let Some(Err(failure)) = sheet.patient.take_if(|patient| patient.is_err()) {
        return Err(failure);
    }
    sheet.page(&Form::new(&draft).named(FORM), said, false)
}

pub(crate) async fn compose(
    Asked(shown): Asked<Shown>,
    mut change: Change<Draft>,
) -> Answer<Reply> {
    let visit = Visit::clone(&change);
    let mut draft = std::mem::take(&mut change.values);
    let sheet = Sheet::read(&visit, shown, &draft).await;
    let mut mistakes = draft.press(&sheet);
    let is_empty = draft.lines.is_empty();
    let step = draft.step.filter(|_| !is_empty);
    if matches!(step, Some(Step::Sign | Step::Confirm)) {
        // Nothing was sent anywhere yet, so the page says what is missing, and not that something may have been saved.
        mistakes = match (&sheet.patient, &sheet.orders) {
            (Some(Err(_)), _) => mistake("", say!(visit.t, "orders.new.blocker.noPatient")),
            (_, Err(_)) => mistake("", say!(visit.t, "orders.new.blocker.noEarlier")),
            _ => draft.open_questions(&sheet),
        };
    }
    let mut said = None;
    if mistakes.is_empty()
        && let (Some(step @ (Step::Pend | Step::Confirm)), Some(patient)) = (step, shown.patient)
    {
        let signs = step == Step::Confirm;
        let (done, refusal) = record(&change, &mut draft, patient, signs).await;
        if refusal.is_empty() {
            let next = match shown.order {
                Some(_) => ORDERS.to_owned(),
                None => address_of(patient, None),
            };
            return change.done(next, is_done(change.t, &done, signs));
        }
        if !done.is_empty() {
            said = Some(partly(change.t, &done));
        }
        mistakes = refusal;
    }
    change.values = draft;
    let asks = step == Some(Step::Sign) && mistakes.is_empty();
    let form = change.form(&mistakes).named(FORM);
    let page = sheet.page(&form, said, asks)?;
    if mistakes.is_empty() {
        change.ask(page)
    } else {
        change.again(&mistakes, page)
    }
}

/// Records the list, and signs and sends it when `signs`. What is done leaves the list, so that whoever presses the
/// button again goes on with the rest.
async fn record(
    change: &Change<Draft>,
    draft: &mut Draft,
    patient: Uuid,
    signs: bool,
) -> (Vec<Line>, Mistakes) {
    let mut done = Vec::new();
    let by = match orderer(change).await {
        Ok(by) => by,
        Err(failure) => return (done, failure.into()),
    };
    // Read again, because this decides whether something is recorded a second time.
    let known = match earlier(change, patient).await {
        Ok(known) => known,
        Err(failure) => return (done, failure.into()),
    };
    let t = change.t;
    while !draft.lines.is_empty() {
        let mut line = draft.lines.remove(0);
        let there = known.iter().find(|order| line.is(order));
        if let Some(order) = there.filter(|order| line.is_overtaken_by(t, order, signs)) {
            let status = t.text(state(order.status)).to_lowercase();
            let order = line.name.as_str();
            let text = say!(
                t,
                "orders.new.blocker.overtaken",
                order = order,
                status = status
            );
            return (done, mistake("", text));
        }
        let mistakes = match there.filter(|order| line.is_outdated_by(t, order)) {
            Some(order) => {
                line = line.read_again(order);
                let order = line.name.as_str();
                mistake("", say!(t, "orders.new.blocker.changed", order = order))
            }
            None => match place(change, &mut line, there, patient, by, signs).await {
                Ok(()) => {
                    done.push(line);
                    continue;
                }
                Err(mistakes) => mistakes,
            },
        };
        draft.lines.insert(0, line);
        return (done, mistakes);
    }
    (done, Mistakes::default())
}

/// Brings one order as far as it is to go, from wherever it stands. Whether the first attempt got anywhere is seen in
/// the ledger, and not in whether somebody has heard an answer.
async fn place(
    change: &Change<Draft>,
    line: &mut Line,
    there: Option<&OrderAnswer>,
    patient: Uuid,
    by: Uuid,
    signs: bool,
) -> Result<(), Mistakes> {
    let t = change.t;
    if let Some(text) = line.misdirected(t, there) {
        // Whatever is before it on the list is done, so it is the first by now.
        return Err(mistake("lines.0.destination", text));
    }
    let mut order = match there {
        None => {
            let new = line.new_order(t, patient, by);
            change.post::<OrderAnswer>(path::ORDERS, &new).await?
        }
        // What is signed stays as it was signed.
        Some(there) => match line.change(t, there).filter(|_| is_unsigned(there.status)) {
            Some(different) => change.patch(&path::order(there.id), &different).await?,
            None => there.clone(),
        },
    };
    // Whoever has to press again after this has seen it like that.
    line.seen = Some(order.updated_at);
    line.noted = order.note.clone().unwrap_or_default();
    if !signs
        || matches!(
            order.status,
            Status::Transmitted | Status::InProgress | Status::Resulted | Status::Completed
        )
    {
        return Ok(());
    }
    if order.status != Status::Signed {
        order = change
            .post(&path::sign_order(order.id), &Nothing {})
            .await?;
    }
    change
        .post::<OrderAnswer>(&path::transmit_order(order.id), &Nothing {})
        .await
        .map(drop)
}

/// Every order of the patient.
async fn earlier(visit: &Visit, patient: Uuid) -> Answer<Vec<OrderAnswer>> {
    let of_patient = OrderQuery {
        patient_id: Some(patient),
        ..OrderQuery::default()
    };
    visit.all(path::ORDERS, &of_patient).await
}

fn is_done(t: Language, done: &[Line], signs: bool) -> Message {
    let count = done.len() as u64;
    if !signs {
        let title = counted!(
            t,
            "orders.new.pended.titleOne",
            "orders.new.pended.titleOther",
            count
        );
        return Message::done(title, say!(t, "orders.new.pended.message"));
    }
    let (mut destinations, mut nowhere): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    for line in done {
        let there = line.destination.as_str();
        if there.is_empty() {
            nowhere.push(&line.name);
        } else if !destinations.contains(&there) {
            destinations.push(there);
        }
    }
    let title = counted!(
        t,
        "orders.new.signed.titleOne",
        "orders.new.signed.titleOther",
        count
    );
    if destinations.is_empty() {
        return Message::done(title, say!(t, "orders.new.signed.nowhere"));
    }
    let destinations = t.list(&destinations);
    let text = if nowhere.is_empty() {
        say!(t, "orders.new.signed.message", destinations = destinations)
    } else {
        say!(
            t,
            "orders.new.signed.partlyNowhere",
            destinations = destinations,
            orders = t.list(&nowhere)
        )
    };
    Message::done(title, text)
}

fn partly(t: Language, done: &[Line]) -> Html {
    let names: Vec<_> = done.iter().map(|line| line.name.as_str()).collect();
    let message = say!(t, "orders.new.partly.message", orders = t.list(&names));
    notice(
        t,
        "partly-done",
        say!(t, "orders.new.partly.title"),
        &message,
    )
}

fn notice(t: Language, id: &str, title: &str, message: &str) -> Html {
    html! { (Alert { title, message, id, ..Alert::new(AlertTone::Info, say!(t, "common.tone.info")) }) }
}

/// Everything the page needs besides the list on it.
struct Sheet<'a> {
    visit: &'a Visit,
    shown: Shown,
    patients: Answer<Rows<PatientAnswer>>,
    patient: Option<Answer<PatientAnswer>>,
    /// The active problems of the patient.
    problems: Answer<Vec<ProblemAnswer>>,
    /// What was ordered for them before. What is on the list itself is not in it: a list that is sent a second time is
    /// no reason to warn about any of its orders.
    orders: Answer<Vec<OrderAnswer>>,
}

impl<'a> Sheet<'a> {
    async fn read(visit: &'a Visit, shown: Shown, draft: &Draft) -> Self {
        let find = draft.find.trim();
        let query = PatientQuery {
            paging: Paging {
                page_size: LISTED,
                ..Paging::default()
            },
            q: (!find.is_empty()).then(|| find.to_owned()),
            active: Some(Flag::True),
            sort: PatientSort::FamilyName,
            ..PatientQuery::default()
        };
        let patients = visit.find(PATIENTS, &query).await;
        let Some(patient) = shown.patient else {
            return Self {
                visit,
                shown,
                patients,
                patient: None,
                problems: Ok(Vec::new()),
                orders: Ok(Vec::new()),
            };
        };
        let active = ProblemQuery {
            patient_id: Some(patient),
            clinical_status: Some(ConditionClinicalStatus::Active),
            ..ProblemQuery::default()
        };
        let subject = say!(visit.t, "orders.new.patientSubject");
        let about = |failure: Failure| failure.in_a_chart(subject);
        let is_other = |order: &OrderAnswer| !draft.lines.iter().any(|line| line.is(order));
        let orders = earlier(visit, patient).await;
        Self {
            visit,
            shown,
            patients,
            patient: Some(visit.get(&patient_path(patient)).await.map_err(about)),
            problems: visit.all(PROBLEMS, &active).await,
            orders: orders.map(|orders| orders.into_iter().filter(is_other).collect()),
        }
    }

    fn problems(&self) -> &[ProblemAnswer] {
        self.problems.as_deref().unwrap_or_default()
    }

    fn orders(&self) -> &[OrderAnswer] {
        self.orders.as_deref().unwrap_or_default()
    }

    fn page(self, form: &Form<'_, Draft>, said: Option<Html>, asks: bool) -> Answer {
        let (visit, shown) = (self.visit, self.shown);
        let t = visit.t;
        let framed = |body: Html| Page {
            tab: say!(t, "orders.new.page.title").to_owned(),
            description: say!(t, "orders.new.description").to_owned(),
            ..Page::new(say!(t, "orders.new.title"), body)
        };
        let is_nobody_there = self
            .patients
            .as_ref()
            .is_ok_and(|patients| patients.page.total == 0);
        if is_nobody_there && form.values.find.is_empty() && shown.patient.is_none() {
            return Ok(framed(no_patients(t)));
        }
        let patient = match self.patient {
            Some(Ok(patient)) => Some(patient),
            _ => None,
        };
        let chosen = patient.as_ref();
        let has_lines = !form.values.lines.is_empty();
        let subject = say!(t, "orders.new.patients.subject");
        let patients = form.part(visit, subject, self.patients, |patients| {
            ordering_for(t, shown, form, &patients, chosen, has_lines)
        })?;
        let (problems, no_problems) = split(
            visit,
            form,
            say!(t, "orders.new.problemsSubject"),
            self.problems,
        )?;
        let (orders, no_orders) = split(
            visit,
            form,
            say!(t, "orders.new.earlierSubject"),
            self.orders,
        )?;
        let stage = form.values.stage;
        let step = |of: Stage| (stage == of).then_some("step");
        let name = chosen.map_or(say!(t, "orders.new.thisPatient").to_owned(), |patient| {
            patient.name.full()
        });
        let fields = html! {
            (field!(form.stage).hidden())
            @match stage {
                Stage::Build => (build(t, form, &problems)),
                Stage::Review => (review(t, form, &name)),
            }
            @if has_lines {
                @if let Some(missing) = no_orders { (missing) }
                (warnings(t, form, &orders, visit.now))
            }
            @match stage {
                Stage::Build => (drafts(t, form, &problems)),
                Stage::Review => (decision(t, form)),
            }
            @if asks { (question(t, form, &name)) }
        };
        let action = address(
            NEW,
            &Shown {
                cleared: None,
                ..shown
            },
        );
        let body = html! {
            ol class="or-steps" aria-label=(say!(t, "orders.new.steps.label")) {
                li class="or-steps__step" aria-current=[step(Stage::Build)] { (say!(t, "orders.new.steps.build")) }
                li class="or-steps__step" aria-current=[step(Stage::Review)] { (say!(t, "orders.new.steps.review")) }
            }
            @if let Some(said) = said { (said) }
            (Card { tone: CardTone::Cream, title: say!(t, "orders.new.patient.card"), body: patients, ..Card::default() })
            @if shown.patient.is_some() {
                (PostForm {
                    heading: say!(t, "orders.new.blockers.heading"),
                    class: "or-composer",
                    kept: true,
                    ..PostForm::new(t, form, &action, fields)
                })
            }
        };
        let page = framed(body);
        if shown.patient.is_none() {
            return Ok(page);
        }
        let today = Instant::from(visit.now).day();
        let rail = chosen.map(|patient| {
            let age = say!(
                t,
                "orders.new.rail.ageValue",
                age = format::age(t, patient.birth_date, patient.deceased_at, today),
                birthDate = format::date(t, patient.birth_date),
            );
            rail(t, patient, &age, &problems, no_problems.as_ref())
        });
        Ok(Page {
            actions: Some(actions(t, form.values.lines.len())),
            rail,
            commands: Some(commands(t, stage, &problems)),
            ..page
        })
    }
}

/// What came, and what stands on the page in the place of what did not.
fn split<T>(
    visit: &Visit,
    form: &Form<'_, Draft>,
    subject: &str,
    answer: Answer<Vec<T>>,
) -> Answer<(Vec<T>, Option<Html>)> {
    match answer {
        Ok(there) => Ok((there, None)),
        failed => {
            let missing = form.part(visit, subject, failed, |_| Html::default())?;
            Ok((Vec::new(), Some(missing)))
        }
    }
}

fn no_patients(t: Language) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "orders.new.patients.emptyTitle"),
            message: say!(t, "orders.new.patients.emptyMessage"),
            icon: Some(Icon::Users),
            action: Some(html! {
                (Button {
                    label: say!(t, "orders.new.patients.emptyAction"),
                    icon: Some(Icon::UserPlus),
                    press: Press::Open("/patients"),
                    ..Button::default()
                })
            }),
        })
    }
}

/// A patient in the list: "Patientsson, Testina (775 512)".
fn listing(patient: &PatientAnswer) -> String {
    format!("{} ({})", patient.name.listing(), format::mrn(&patient.mrn))
}

/// Who the orders are for. It is a form of its own that leads to another address, so nothing that was written for one
/// patient can be sent for another.
fn ordering_for(
    t: Language,
    shown: Shown,
    draft: &Form<'_, Draft>,
    patients: &Rows<PatientAnswer>,
    chosen: Option<&PatientAnswer>,
    has_lines: bool,
) -> Html {
    let form = Form::new(&shown).named(PATIENT);
    let field = field!(form.patient);
    // Whoever is chosen is in the list, also when they are not among those that were found or their name did not come.
    // A browser shows the first of a list that does not have the chosen one, and that is somebody else.
    let is_listed = |id| patients.iter().any(|patient| patient.id == id);
    let first = match shown.patient {
        None => Some(say!(t, "orders.new.patient.nobody").to_owned()),
        Some(id) if is_listed(id) => None,
        Some(_) => Some(chosen.map_or_else(
            || say!(t, "orders.new.patient.nameNotAvailable").to_owned(),
            listing,
        )),
    };
    let first = first.map(|name| (shown.patient, name));
    let options = first.into_iter().chain(
        patients
            .iter()
            .map(|patient| (Some(patient.id), listing(patient))),
    );
    let (listed, total) = (patients.len() as u64, patients.page.total);
    let found = if listed < total {
        Some(say!(
            t,
            "orders.new.patient.listed",
            count = t.number(listed),
            total = t.number(total),
        ))
    } else if draft.values.find.trim().is_empty() {
        None
    } else if listed == 0 {
        Some(say!(t, "orders.new.patient.foundNone").to_owned())
    } else {
        Some(counted!(
            t,
            "orders.new.patient.foundOne",
            "orders.new.patient.foundOther",
            listed
        ))
    };
    let finder = Form::new(draft.values).named("find-patient");
    let find = field!(finder.find);
    let action = address(
        NEW,
        &Shown {
            cleared: None,
            ..shown
        },
    );
    html! {
        @if found.is_some() {
            (PostForm {
                live: &action,
                into: "#ordering-for",
                ..PostForm::new(t, &finder, &action, html! {
                    (Input {
                        kind: InputKind::Search,
                        icon: Some(Icon::Search),
                        hint: say!(t, "orders.new.patient.findHint"),
                        ..find.input(say!(t, "orders.new.patient.find"))
                    })
                })
            })
        }
        form id=(PATIENT) class="or-stack" method="get" action=(NEW) data-live="" {
            // It changes together with the list, and says how many there are without somebody having to open it.
            @if let Some(found) = found {
                p class="or-caption" id="patients-found" role="status" { (found) }
            }
            (Select {
                hint: say!(t, "orders.new.patient.hint"),
                ..field.select(say!(t, "orders.new.patient.label"), options)
            })
            @if has_lines { input type="hidden" name="cleared" value="true"; }
            (Button {
                label: say!(t, "orders.new.patient.choose"),
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                alone: true,
                ..Button::default()
            })
        }
    }
}

/// What the button says that signs the list.
fn sign_label(t: Language, count: usize) -> String {
    match count {
        0 => say!(t, "orders.new.signEmpty").to_owned(),
        count => counted!(
            t,
            "orders.new.signOne",
            "orders.new.signOther",
            count as u64
        ),
    }
}

fn actions(t: Language, count: usize) -> Html {
    html! {
        // Enter in a field presses the first button of its form in the page, and that must not be one that records
        // something. This one only looks something up.
        button type="submit" form=(FORM) hidden {}
        (Button {
            label: say!(t, "orders.new.pend"),
            icon: Some(Icon::Inbox),
            variant: ButtonVariant::Ghost,
            press: step("pend"),
            form: FORM,
            ..Button::default()
        })
        (Button {
            label: &sign_label(t, count),
            icon: Some(Icon::PenLine),
            press: step("sign"),
            form: FORM,
            ..Button::default()
        })
    }
}

fn commands(t: Language, stage: Stage, problems: &[ProblemAnswer]) -> Html {
    let ranked = catalogue::ranked("", problems);
    let favourites = ranked
        .into_iter()
        .filter(|entry| entry.is_favourite)
        .take(COMMANDS);
    let field = format!("#{FORM}-search");
    // The catalogue is only there while the list is built.
    let search = match stage {
        Stage::Build => Press::Open(&field),
        Stage::Review => step("build"),
    };
    let command = |id, icon, label, words, press| {
        html! { (Command { words, form: FORM, ..Command::new(id, icon, label, press) }) }
    };
    html! {
        (Command {
            words: say!(t, "orders.new.command.searchKeywords"),
            form: FORM,
            ..Command::new("orders-search", Icon::Search, say!(t, "orders.new.command.search"), search)
        })
        @for entry in favourites {
            (Command {
                words: entry.words,
                form: FORM,
                ..Command::new(
                    &format!("orders-add-{}", entry.code),
                    Icon::CirclePlus,
                    &say!(t, "orders.new.command.add", order = entry.name),
                    Press::SubmitAs { name: "add", value: entry.code },
                )
            })
        }
        (command("orders-review", Icon::ListChecks, say!(t, "orders.new.command.review"),
            say!(t, "orders.new.command.reviewKeywords"), step("review")))
        (command("orders-pend", Icon::Inbox, say!(t, "orders.new.command.pend"),
            say!(t, "orders.new.command.pendKeywords"), step("pend")))
        (command("orders-sign", Icon::PenLine, say!(t, "orders.new.command.sign"),
            say!(t, "orders.new.command.signKeywords"), step("sign")))
    }
}

/// Who the orders are for and what is known about them, beside the list, so that an order for the wrong patient is seen
/// before it is signed.
fn rail(
    t: Language,
    patient: &PatientAnswer,
    age: &str,
    problems: &[ProblemAnswer],
    missing: Option<&Html>,
) -> Html {
    html! {
        (Card {
            tone: CardTone::Cream,
            overline: say!(t, "orders.new.rail.overline"),
            title: &patient.name.full(),
            body: html! {
                dl class="or-keyvalues" {
                    dt class="or-small" { (say!(t, "orders.new.rail.mrn")) }
                    dd class="or-mono" { (format::mrn(&patient.mrn)) }
                    dt class="or-small" { (say!(t, "orders.new.rail.age")) }
                    dd class="or-small" { (age) }
                    dt class="or-small" { (say!(t, "orders.new.rail.problems")) }
                    dd class="or-small" {
                        @if let Some(missing) = missing {
                            (missing)
                        } @else if problems.is_empty() {
                            (say!(t, "orders.new.rail.noProblems"))
                        } @else {
                            ul class="or-plainlist" {
                                @for problem in problems {
                                    li { (problem.display) " " span class="or-mono" { (problem.code) } }
                                }
                            }
                        }
                    }
                }
                p class="or-small or-muted" { (say!(t, "orders.new.rail.note")) }
            },
            ..Card::default()
        })
    }
}

/// The first step: choosing from the catalogue.
fn build(t: Language, form: &Form<'_, Draft>, problems: &[ProblemAnswer]) -> Html {
    let empty = html! { p class="or-body" { (say!(t, "orders.new.build.emptyBody")) } };
    html! {
        (Card {
            tone: CardTone::Cream,
            title: say!(t, "orders.new.build.addCard"),
            body: picker(t, form, problems),
            ..Card::default()
        })
        @if form.values.lines.is_empty() {
            (Card {
                tone: CardTone::Cream,
                title: say!(t, "orders.new.build.emptyCard"),
                body: empty,
                ..Card::default()
            })
        }
    }
}

/// The favourites, and a search over everything. All of it is on the page, so the program in the browser finds
/// something without asking, and without the program every order is a button.
fn picker(t: Language, form: &Form<'_, Draft>, problems: &[ProblemAnswer]) -> Html {
    let draft = form.values;
    let entries = catalogue::ranked(&draft.search, problems);
    let favourites = catalogue::ranked("", problems);
    let favourites = favourites.into_iter().filter(|entry| entry.is_favourite);
    let search = field!(form.search);
    let is_nothing_found = !entries.iter().any(|entry| entry.is_meant(&draft.search));
    let nothing = say!(t, "orders.picker.noMatch", query = TYPED);
    let (before, after) = nothing.split_once(TYPED).unwrap_or((&nothing, ""));
    html! {
        div class="or-picker" {
            div class="or-picker__favourites" {
                p class="or-overline" { (say!(t, "orders.picker.favourites")) }
                fieldset class="or-cluster" aria-label=(say!(t, "orders.picker.favouritesLabel")) {
                    @for entry in favourites {
                        (Button {
                            label: entry.name,
                            icon: Some(Icon::Star),
                            variant: ButtonVariant::Secondary,
                            size: Size::Small,
                            press: Press::SubmitAs { name: "add", value: entry.code },
                            ..Button::default()
                        })
                    }
                }
            }
            (Input {
                hint: say!(t, "orders.picker.searchHint"),
                placeholder: say!(t, "orders.picker.searchPlaceholder"),
                icon: Some(Icon::Search),
                options: MATCHES,
                filters: true,
                ..search.input(say!(t, "orders.picker.searchLabel"))
            })
            (Button {
                label: say!(t, "orders.picker.searchButton"),
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                alone: true,
                ..Button::default()
            })
            div id=(MATCHES) class="or-picker__list" role="listbox" aria-label=(say!(t, "orders.picker.listLabel")) {
                @for entry in &entries {
                    button class="or-picker__option" id={ "order-" (entry.code) } type="submit" role="option"
                        name="add" value=(entry.code) data-label=(entry.name)
                        data-words=(entry.other_words()) hidden[!entry.is_meant(&draft.search)] {
                        span class="or-picker__name" { (entry.name) } " "
                        span class="or-picker__code or-small or-mono" { (entry.code) } " "
                        span class="or-picker__flags" {
                            @if entry.reason(problems).is_some() {
                                (Tag { label: say!(t, "orders.picker.onProblemList"), ..Tag::default() }) " "
                            }
                            @if draft.lines.iter().any(|line| line.code == entry.code) {
                                (Badge {
                                    label: say!(t, "orders.picker.alreadyDrafted"),
                                    tone: BadgeTone::Neutral,
                                    icon: Some(Icon::Check),
                                    ..Badge::default()
                                })
                            }
                        }
                    }
                }
            }
            p class="or-picker__empty or-small" data-none hidden[!is_nothing_found] {
                (before) span data-typed { (draft.search.trim()) } (after)
            }
        }
    }
}

/// Stands in the text for what somebody has typed.
const TYPED: &str = "\u{0}";

/// What is known about an order that nobody changes on the page.
fn carried(line: &Form<'_, Line>) -> Html {
    html! {
        (field!(line.number).hidden())
        (field!(line.order).hidden())
        (field!(line.seen).hidden())
        (field!(line.noted).hidden())
        (field!(line.code).hidden())
        (field!(line.system).hidden())
        (field!(line.name).hidden())
        (field!(line.category).hidden())
        (field!(line.cleared).hidden())
    }
}

/// The orders on the list, each with what can still be decided about it.
fn drafts(t: Language, form: &Form<'_, Draft>, problems: &[ProblemAnswer]) -> Html {
    html! {
        @if !form.values.lines.is_empty() {
            ol class="or-drafts" aria-label=(say!(t, "orders.draft.listLabel")) {
                @for (row, line) in rows!(form.lines).enumerate() {
                    @let number = line.values.number;
                    li id={ "draft-line-" (number) } {
                        (draft(t, row + 1, &line.known_as(number), problems))
                    }
                }
            }
            div class="or-cluster" {
                (Button {
                    label: say!(t, "orders.new.build.review"),
                    icon_after: Some(Icon::ArrowRight),
                    variant: ButtonVariant::Secondary,
                    press: step("review"),
                    ..Button::default()
                })
            }
        }
    }
}

fn draft(t: Language, number: usize, line: &Form<'_, Line>, problems: &[ProblemAnswer]) -> Html {
    let order = line.values;
    let (urgency, specimen, diagnosis, destination) = (
        field!(line.priority),
        field!(line.specimen),
        field!(line.diagnosis),
        field!(line.destination),
    );
    let priorities = [
        OrderPriority::Routine,
        OrderPriority::Urgent,
        OrderPriority::Stat,
    ];
    // An order that came with something else keeps it until somebody decides differently.
    let other = Some(order.priority).filter(|priority| !priorities.contains(priority));
    let priorities = priorities
        .into_iter()
        .chain(other)
        .map(|value| (value, t.text(priority(value))));
    let other = Some(order.specimen.as_str()).filter(|specimen| !SPECIMENS.contains(specimen));
    let specimens = SPECIMENS.into_iter().chain(other).map(|value| {
        (
            value.to_owned(),
            given(value, say!(t, "orders.new.review.noSpecimen")),
        )
    });
    let is_known = problems
        .iter()
        .any(|problem| problem.code == order.diagnosis);
    let other = Some(order.diagnosis.clone()).filter(|code| !code.is_empty() && !is_known);
    // The order keeps the code alone, so a problem that is on the list twice is one choice.
    let is_new = |(row, problem): &(usize, &ProblemAnswer)| {
        let before = problems.iter().take(*row);
        !before.into_iter().any(|before| before.code == problem.code)
    };
    let known = problems.iter().enumerate().filter(is_new);
    let known = known.map(|(_, problem)| {
        let label = format!("{} ({})", problem.display, problem.code);
        (problem.code.clone(), label)
    });
    let none = (String::new(), say!(t, "orders.draft.notLinked").to_owned());
    let diagnoses = [none]
        .into_iter()
        .chain(known)
        .chain(other.map(|code| (code.clone(), code)));
    let category = t.text(category(order.category));
    html! {
        (Card {
            tone: CardTone::Cream,
            class: "or-draft",
            // The same thing can be on the list twice, and each of them is a place of its own.
            title: &say!(
                t,
                "orders.draft.region",
                number = t.number(number as u64),
                order = order.name.as_str()
            ),
            heading: Some(html! {
                span class="or-draft__title" {
                    span { (order.name) }
                    " " span class="or-mono or-draft__code" { (order.code) }
                }
            }),
            body: html! {
                (carried(line))
                div class="or-cluster or-draft__meta" {
                    (Tag { label: category, ..Tag::default() })
                    @if order.diagnosis.is_empty() { (needs_diagnosis(t)) }
                }
                (noted(t, order))
                div class="or-draft__fields" {
                    (urgency.select(say!(t, "orders.draft.priority"), priorities))
                    @if order.category == Category::Lab {
                        (specimen.select(say!(t, "orders.draft.specimen"), specimens))
                    } @else {
                        (specimen.hidden())
                        p class="or-small or-draft__note" {
                            (say!(t, "orders.draft.noSpecimen", category = category.to_lowercase()))
                        }
                    }
                    (Select {
                        hint: say!(t, "orders.draft.diagnosisHint"),
                        ..diagnosis.select(say!(t, "orders.draft.diagnosis"), diagnoses)
                    })
                    (Input {
                        hint: say!(t, "orders.draft.destinationHint"),
                        autocomplete: "off",
                        ..destination.input(say!(t, "orders.draft.destination"))
                    })
                }
                div class="or-cluster" {
                    (Button {
                        label: &say!(t, "orders.draft.remove", order = order.name.as_str()),
                        icon: Some(Icon::Trash2),
                        variant: ButtonVariant::Ghost,
                        size: Size::Small,
                        press: Press::SubmitAs { name: "remove", value: &order.number.to_string() },
                        ..Button::default()
                    })
                }
            },
            ..Card::default()
        })
    }
}

/// What somebody has noted about an order. Whoever signs it signs that as well.
fn noted(t: Language, line: &Line) -> Html {
    html! {
        @if !line.noted.is_empty() {
            p class="or-small or-draft__note or-order__typed" { (say!(t, "orders.draft.note", note = line.noted.as_str())) }
        }
    }
}

/// What a kind of order is called.
fn category(category: Category) -> Words {
    match category {
        Category::Lab => message!("orders.category.lab"),
        Category::Imaging => message!("orders.category.imaging"),
        Category::Procedure => message!("orders.category.procedure"),
        Category::Referral => message!("orders.category.referral"),
        Category::Therapy => message!("orders.category.therapy"),
    }
}

fn needs_diagnosis(t: Language) -> Html {
    html! {
        (Badge {
            label: say!(t, "orders.draft.needsDiagnosis"),
            tone: BadgeTone::Neutral,
            icon: Some(Icon::CircleAlert),
            ..Badge::default()
        })
    }
}

/// What the ledger has to say about the orders on the list.
fn warnings(t: Language, form: &Form<'_, Draft>, known: &[OrderAnswer], now: Timestamp) -> Html {
    let lines: Vec<_> = rows!(form.lines)
        .map(|line| {
            let number = line.values.number;
            let warning = line.values.warning(known, now);
            (line.known_as(number), warning)
        })
        .collect();
    let mut raises: Vec<_> = lines
        .iter()
        .filter_map(|(line, warning)| Some((line, warning.as_ref()?)))
        .collect();
    // What holds the signature comes first.
    raises.sort_by_key(|(_, warning)| Reverse(warning.tier));
    html! {
        // A reason that somebody has chosen goes along when nothing asks for it on this page.
        @for (line, warning) in &lines {
            @if !warning.as_ref().is_some_and(|warning| line.values.is_held_by(warning)) {
                (field!(line.reason).hidden())
            }
        }
        @if !raises.is_empty() {
            div class="or-stack" {
                @for (line, warning) in raises { (raised(t, line, warning)) }
            }
        }
    }
}

fn raised(t: Language, line: &Form<'_, Line>, warning: &Warning<'_>) -> Html {
    let order = line.values;
    let number = order.number.to_string();
    let (tier, class, role) = match warning.tier {
        Tier::Info => (say!(t, "orders.warning.tier.info"), "info", "note"),
        Tier::Caution => (say!(t, "orders.warning.tier.caution"), "caution", "note"),
        // It is read out at once, because it is the one that stops a signature.
        Tier::Critical => (say!(t, "orders.warning.tier.critical"), "critical", "alert"),
    };
    let title = warning.title(t);
    let label = say!(
        t,
        "orders.warning.label",
        tier = tier,
        title = title.as_str()
    );
    let is_critical = warning.tier == Tier::Critical;
    html! {
        section id={ "draft-warning-" (number) } class={ "or-alert or-alert--" (class) } role=(role) aria-label=(label) {
            p class="or-overline or-alert__tier" { (tier) }
            h3 class="or-small or-alert__title" { (title) }
            p class="or-small or-alert__detail" { (warning.detail(t)) }
            @if line.values.is_held_by(warning) {
                (override_it(t, line, &number))
            } @else if warning.tier != Tier::Info {
                div class="or-alert__actions" {
                    @if order.cleared {
                        (Badge {
                            label: if is_critical {
                                say!(t, "orders.warning.overridden")
                            } else {
                                say!(t, "orders.warning.acknowledged")
                            },
                            tone: BadgeTone::Neutral,
                            icon: Some(Icon::Check),
                            ..Badge::default()
                        })
                        @if let Some(reason) = order.reason.filter(|_| is_critical) {
                            span class="or-small or-alert__reason" { (t.text(reason.words())) }
                        }
                        (Button {
                            label: if is_critical {
                                say!(t, "orders.warning.undoOverride")
                            } else {
                                say!(t, "orders.warning.undoWarning")
                            },
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            press: Press::SubmitAs { name: "restore", value: &number },
                            ..Button::default()
                        })
                    } @else {
                        (Button {
                            label: say!(t, "orders.warning.acknowledge"),
                            icon: Some(Icon::Check),
                            variant: ButtonVariant::Secondary,
                            size: Size::Small,
                            press: Press::SubmitAs { name: "clear", value: &number },
                            ..Button::default()
                        })
                    }
                }
            }
        }
    }
}

/// The reason why something is ordered all the same. None is chosen beforehand, because it goes into the record.
fn override_it(t: Language, line: &Form<'_, Line>, number: &str) -> Html {
    let reason = field!(line.reason);
    let none = (None, say!(t, "orders.warning.reasonNone"));
    let reasons = REASONS.map(|reason| (Some(reason), t.text(reason.words())));
    html! {
        div class="or-alert__actions" {
            (reason.select(say!(t, "orders.warning.reasonLabel"), [none].into_iter().chain(reasons)))
            (Button {
                label: say!(t, "orders.warning.override"),
                icon: Some(Icon::ShieldAlert),
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                press: Press::SubmitAs { name: "clear", value: number },
                needs: &reason.id,
                ..Button::default()
            })
        }
    }
}

/// The second step: the list as it will be recorded.
fn review(t: Language, form: &Form<'_, Draft>, patient: &str) -> Html {
    let lines = &form.values.lines;
    let count = lines.len() as u64;
    let body = html! {
        @if lines.is_empty() {
            p class="or-body" { (say!(t, "orders.new.review.empty")) }
        } @else {
            @for line in rows!(form.lines) {
                (carried(&line))
                (field!(line.priority).hidden())
                (field!(line.specimen).hidden())
                (field!(line.diagnosis).hidden())
                (field!(line.destination).hidden())
            }
            (table(t, lines, patient))
        }
    };
    html! {
        (Card {
            tone: CardTone::Cream,
            title: &counted!(t, "orders.new.review.headingOne", "orders.new.review.headingOther", count),
            body,
            ..Card::default()
        })
    }
}

/// What an order says, or the words for when it says nothing.
const fn given<'a>(text: &'a str, absent: &'a str) -> &'a str {
    if text.is_empty() { absent } else { text }
}

fn table(t: Language, lines: &[Line], patient: &str) -> Html {
    html! {
        (Table {
            caption: &say!(t, "orders.new.review.caption", patient = patient),
            id: "drafted",
            rows: lines,
            columns: &[
                Column {
                    header: say!(t, "orders.new.review.column.order"),
                    cell: &|line: &Line| html! { (line.name) (noted(t, line)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.new.review.column.code"),
                    mono: true,
                    cell: &|line| html! { (line.code) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.new.review.column.priority"),
                    cell: &|line| html! { (t.text(priority(line.priority))) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.new.review.column.specimen"),
                    cell: &|line| html! { (given(&line.specimen, say!(t, "orders.new.review.noSpecimen"))) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.new.review.column.diagnosis"),
                    cell: &|line| html! {
                        @if line.diagnosis.is_empty() {
                            (needs_diagnosis(t))
                        } @else {
                            (Tag { label: &line.diagnosis, mono: true, ..Tag::default() })
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.new.review.column.destination"),
                    cell: &|line| html! {
                        (given(&line.destination, say!(t, "orders.list.destinationNotRecorded")))
                    },
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
    }
}

/// The three ways on from the review.
fn decision(t: Language, form: &Form<'_, Draft>) -> Html {
    html! {
        div class="or-cluster" {
            (Button {
                label: say!(t, "orders.new.review.back"),
                icon: Some(Icon::ArrowLeft),
                variant: ButtonVariant::Ghost,
                press: step("build"),
                ..Button::default()
            })
            (Button {
                label: say!(t, "orders.new.pend"),
                icon: Some(Icon::Inbox),
                variant: ButtonVariant::Secondary,
                press: step("pend"),
                ..Button::default()
            })
            (Button {
                label: &sign_label(t, form.values.lines.len()),
                icon: Some(Icon::PenLine),
                press: step("sign"),
                ..Button::default()
            })
        }
    }
}

/// The question before the list is signed. It names every order, because "3 orders" is nothing that somebody could
/// check.
fn question(t: Language, form: &Form<'_, Draft>, patient: &str) -> Html {
    let lines = &form.values.lines;
    let description = counted!(
        t,
        "orders.new.confirm.bodyOne",
        "orders.new.confirm.bodyOther",
        lines.len() as u64,
        patient = patient,
    );
    let question = Question {
        title: say!(t, "orders.new.confirm.title"),
        description: &description,
        body: html! {
            ul class="or-plainlist or-small" {
                @for line in lines {
                    @let (order, there) = (line.name.as_str(), line.destination.as_str());
                    @let priority = t.text(priority(line.priority)).to_lowercase();
                    li {
                        @if there.is_empty() {
                            (say!(t, "orders.new.confirm.nowhere", order = order, priority = priority))
                        } @else {
                            (say!(
                                t,
                                "orders.new.confirm.line",
                                order = order,
                                priority = priority,
                                destination = there,
                            ))
                        }
                    }
                }
            }
            (form.summary(t))
        },
        back: (say!(t, "orders.new.confirm.keepEditing"), step("review")),
        button: Button {
            label: say!(t, "orders.new.confirm.sign"),
            icon: Some(Icon::PenLine),
            press: step("confirm"),
            ..Button::default()
        },
        alert: false,
    };
    question.draw(t)
}
