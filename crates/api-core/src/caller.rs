//! Whoever is asking, and the only way to a row.
//!
//! A function that serves a route gets a [`Caller`] and nothing else that knows the database. What it
//! reads through one is already narrowed to the practice, to the sites that were granted, to the one
//! chart somebody may be confined to, and to patients they look after. What it writes is checked
//! against the same limits. Both leave their entry in the audit trail, in the same transaction as the
//! change they are about. None of that can be asked for, forgotten or turned off in a route; which
//! table has which limits is written down once, in [`limits`](crate::limits). Only rows that nobody is
//! shown, because something is worked out from them, are not noted as read: see [`Caller::unseen`].

use std::{
    collections::{BTreeSet, HashSet},
    error::Error as _,
    ops::{Deref, DerefMut, Range},
    sync::Arc,
    time::Duration,
};

use openrunic_database::{
    Database, Error, Filter, Order, Practice,
    audit::{Entry, Outcome},
    tables::{
        Table,
        clinical::{Encounter, EncounterStatus},
        financial::{
            ChargeItem, ChargeItemStatus, Payment, PaymentAllocation, PaymentStatus, Statement,
        },
        practice::{User, UserFacility},
        records::AuditEvent,
        registration::Patient,
        scheduling::Appointment,
    },
};
use openrunic_schema::{Instant, Issue};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use tokio::time::{Instant as Tick, sleep};
use uuid::Uuid;

use crate::{
    Actor, Flag, Page, Paging, Permission, Principal, Problem,
    limits::{Chart, Kept, Limits, NamedBy, PartOf, Site},
    relationship::Reason,
    server::reasons,
    trail::{Asked, Event, Shown, Trail, shown},
    turns::{Turn, turn},
};

/// Why somebody may see a list without looking after everybody in it.
///
/// It is a closed list on purpose. Each of these is a job that cannot be done otherwise, and each needs
/// the permission that goes with it, whatever the route asked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// Finding somebody, to open their chart, to book them, or to see that they are registered
    /// already.
    PatientIndex,
    /// The diary of a day, with everybody who is in it.
    Schedule,
    /// Declaring an emergency: whether there is such a patient, and what somebody declared before.
    Emergency,
    /// A number about the whole practice, such as a quality measure.
    WholePractice,
    /// Everything, handed over to another program with the agreement of the practice.
    Export,
}

/// What somebody wants rows for, which says how far they can reach.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Aim {
    /// To go through people whom nobody has to look after, see [`Purpose`].
    Everybody,
    /// To read them.
    Read,
    /// To change them.
    Change,
}

impl Purpose {
    const fn permission(self) -> Permission {
        match self {
            Self::PatientIndex => Permission::PatientRead,
            Self::Schedule => Permission::AppointmentRead,
            Self::Emergency => Permission::PatientBreakGlass,
            Self::WholePractice | Self::Export => Permission::FacilityAll,
        }
    }
}

/// An entry that waits for the end of the transaction.
struct Written {
    entry: Entry,
    /// Whether it is true even when the request comes to nothing: a chart was opened, or something was
    /// refused. A change that was undone never happened.
    stays: bool,
}

/// Whoever is asking.
pub struct Caller {
    asked: Arc<Asked>,
    database: Database,
    open: Option<Practice>,
    /// Whether the practice has a user with the number that the sign-in gave, once somebody has asked.
    is_known: Option<bool>,
    /// How many transactions are over.
    over: u32,
    looked_after: HashSet<Uuid>,
    /// Those of whom only the account may be opened.
    accounts: HashSet<Uuid>,
    /// Those who were asked for by number and are found wherever they are registered, see
    /// [`finds_named`](Self::finds_named).
    found_anywhere: Vec<Uuid>,
    written: Vec<Written>,
    shown: Vec<Shown>,
    /// They are over when the request is, after everything it did was kept.
    turns: Vec<Turn>,
}

/// A row that nobody else can change until this request is done with it.
///
/// It reads like the row itself. [`Caller::update`] takes one, so nothing can be changed that was not
/// read, checked and held first.
pub struct Held<T> {
    row: T,
    /// In which transaction it is held.
    during: u32,
    emptied: Vec<&'static str>,
    filing: bool,
}

/// That a row went from one status to another.
pub struct Moved<S> {
    /// The row.
    pub id: Uuid,
    /// When it did.
    pub at: Instant,
    /// The status that it had until then.
    pub from: S,
}

/// What became of everything that the account of a patient rests on, see [`Caller::account_moves`].
pub struct AccountMoves {
    /// Of the charges of the patient.
    pub charges: Vec<Moved<ChargeItemStatus>>,
    /// Of the visits that these charges are for.
    pub visits: Vec<Moved<EncounterStatus>>,
    /// Of the payments of which a part is for the patient, whoever made them.
    pub payments: Vec<Moved<PaymentStatus>>,
}

impl<T> Held<T> {
    /// Also empties this column when the row is changed.
    ///
    /// A field of a change that is `None` stays as it is. Taking something away has to be said.
    #[must_use]
    pub fn emptying(mut self, column: &'static str) -> Self {
        self.emptied.push(column);
        self
    }

    /// Lets the change put the row into the chart of a patient whom whoever is asking has nothing to do
    /// with.
    ///
    /// That is what filing is: whoever sorts the faxes of the morning does not know the patients. It is
    /// the same as adding something new to a chart, which nobody has to know the patient for either.
    #[must_use]
    pub fn filing(mut self) -> Self {
        self.filing = true;
        self
    }
}

impl<T> Deref for Held<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.row
    }
}

/// Where a row belongs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    id: Uuid,
    chart: Option<Uuid>,
    facility: Option<Uuid>,
    encounter: Option<Uuid>,
}

/// The identifier in a column of a row. None is a row that belongs to nobody, and a column that is not
/// there would quietly mean the same.
fn identifier<T: Table>(row: &Map<String, Value>, column: &str) -> Result<Option<Uuid>, Problem> {
    let value = row.get(column);
    let value = value.ok_or_else(|| {
        let table = T::NAME;
        Problem::internal(format!("{table} has no column {column}"))
    })?;
    Ok(serde_json::from_value(value.clone())?)
}

/// A row, or what is to become one, by the names of its columns.
fn columns(row: &impl Serialize) -> Result<Map<String, Value>, Problem> {
    match serde_json::to_value(row)? {
        Value::Object(columns) => Ok(columns),
        _ => Err(Problem::internal("a row has to have named columns")),
    }
}

/// The names of the columns of a new row, apart from those that every table fills in by itself.
fn fields<T: Table>(row: Map<String, Value>) -> Vec<String> {
    let own = ["id", T::PRACTICE, "createdAt", "updatedAt"];
    let names = row.into_iter().map(|(name, _)| name);
    names.filter(|name| !own.contains(&name.as_str())).collect()
}

/// How the entry about a row ends that is new.
const CREATED: &str = ".created";

/// For how long something is tried again that has to be written down, see [`Caller::insist`]. A database that
/// is started anew is back by then.
const INSISTENCE: Duration = Duration::from_secs(30);

/// How long the database is left alone in between.
const BREATHER: Duration = Duration::from_secs(1);

impl Caller {
    pub(crate) fn new(asked: Asked, database: Database) -> Self {
        Self {
            asked: Arc::new(asked),
            database,
            open: None,
            is_known: None,
            over: 0,
            looked_after: HashSet::new(),
            accounts: HashSet::new(),
            found_anywhere: Vec::new(),
            written: Vec::new(),
            shown: Vec::new(),
            turns: Vec::new(),
        }
    }

    /// Who it is.
    #[must_use]
    pub fn principal(&self) -> &Principal {
        &self.asked.principal
    }

    /// Everything their roles let them do.
    #[must_use]
    pub fn permissions(&self) -> &BTreeSet<Permission> {
        &self.asked.permissions
    }

    /// The moment the request arrived. It is the same for everything one request does.
    #[must_use]
    pub fn now(&self) -> Instant {
        self.asked.at
    }

    /// The number of the request.
    #[must_use]
    pub fn request_id(&self) -> &str {
        &self.asked.id
    }

    /// The member of staff who is asking, if it is one whom the practice has, and not a patient or a program.
    ///
    /// A sign-in server can send a number that nobody here has. Whoever comes with it may see what their role allows, and
    /// nothing says that this number has signed or written it.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn staff(&mut self) -> Result<Option<Uuid>, Problem> {
        let id = Uuid::try_parse(&self.asked.principal.subject).ok();
        let Some(id) = id.filter(|_| self.is_staff()) else {
            return Ok(None);
        };
        let is_known = match self.is_known {
            Some(is_known) => is_known,
            None => {
                let theirs = Filter::default().is("id", id);
                let found: Vec<User> = self.practice().await?.list(&theirs, &[], 0..1).await?;
                *self.is_known.insert(!found.is_empty())
            }
        };
        Ok(is_known.then_some(id))
    }

    /// Whether they have signed in as somebody who works here.
    fn is_staff(&self) -> bool {
        let principal = &self.asked.principal;
        principal.actor == Actor::User && principal.own_chart.is_none()
    }

    /// The member of staff who is asking, for a column that says who did something. It never comes from
    /// the request.
    ///
    /// # Errors
    ///
    /// 403 when it is a patient or a program, or somebody whom the practice does not have.
    pub async fn user(&mut self) -> Result<Uuid, Problem> {
        if let Some(user) = self.staff().await? {
            return Ok(user);
        }
        let (reason, detail) = if self.is_staff() {
            let detail = "This practice has no member of staff with the number that you have signed in with, so nothing \
                can be signed or written in your name.";
            ("unknown-user", detail)
        } else {
            ("not-staff", "This has to be done by a member of staff.")
        };
        let problem = self.turn_away(json!({ "reason": reason }), detail);
        Err(problem.for_reason(reason))
    }

    /// The site they mainly work at, as far as they are staff and somebody has said which it is.
    ///
    /// They are told about themselves and about nobody else, so nothing is written down about it. An app
    /// asks on every page, and an entry for each would bury the ones that somebody looks for.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn main_site(&mut self) -> Result<Option<Uuid>, Problem> {
        let Some(user) = self.staff().await? else {
            return Ok(None);
        };
        let main = Filter::default().is("userId", user).is("isPrimary", true);
        let main = self.narrowed::<UserFacility>(&main, Aim::Read)?;
        let sites: Vec<UserFacility> = self.practice().await?.list(&main, &[], 0..1).await?;
        Ok(sites.first().map(|site| site.facility_id))
    }

    /// Whether they may do this. For an answer that has more in it for some than for others.
    ///
    /// What a route needs in any case stands in its description, see [`needs`](crate::needs).
    #[must_use]
    pub fn may(&self, permission: Permission) -> bool {
        self.asked.permissions.contains(&permission)
    }

    /// Refuses unless they may do this, for a permission that depends on what was asked for.
    ///
    /// # Errors
    ///
    /// 403, which is written down.
    pub fn needs(&mut self, permission: Permission) -> Result<(), Problem> {
        if self.may(permission) {
            return Ok(());
        }
        let detail = format!("This role does not hold the {permission} permission.");
        Err(self.turn_away(json!({ "permission": permission }), &detail))
    }

    /// Refuses the route as a whole because of who is asking, and has it written down with why.
    ///
    /// ```
    /// # use openrunic_api_core::{Caller, Problem};
    /// # use serde_json::json;
    /// # fn open(caller: &mut Caller) -> Result<(), Problem> {
    /// let why = json!({ "reason": "staff-only" });
    /// return Err(caller.turn_away(why, "Rooms are managed by staff."));
    /// # }
    /// ```
    #[must_use]
    pub fn turn_away(&mut self, why: Value, detail: &str) -> Problem {
        let event = Event {
            action: "authorisation.denied",
            target: "Route",
            id: self.asked.path.clone(),
            chart: None,
            facility: None,
            metadata: why,
        };
        self.refuse(event, Problem::forbidden(detail))
    }

    /// Refuses, and has it written down with the roles of whoever was refused. It stays written down
    /// although nothing else of the request does.
    ///
    /// ```
    /// # use openrunic_api_core::{Caller, Event, Problem};
    /// # fn declare(caller: &mut Caller, event: Event) -> Result<(), Problem> {
    /// return Err(caller.refuse(event, Problem::forbidden("Only ten charts can be open at once.")));
    /// # }
    /// ```
    #[must_use]
    pub fn refuse(&mut self, event: Event, problem: Problem) -> Problem {
        let mut entry = self.asked.entry(event, Outcome::Failure);
        let metadata = entry.metadata.get_or_insert_default();
        metadata.insert("roles".to_owned(), json!(self.asked.principal.roles));
        self.written.push(Written { entry, stays: true });
        problem
    }

    /// Has something written down that is not a change to a row, together with everything else this
    /// request does, or not at all.
    pub fn note(&mut self, event: Event) {
        let entry = self.asked.entry(event, Outcome::Success);
        self.written.push(Written {
            entry,
            stays: false,
        });
    }

    /// The way to the audit trail for something that goes on after the answer has begun.
    #[must_use]
    pub fn trail(&self) -> Trail {
        Trail {
            asked: Arc::clone(&self.asked),
            database: self.database.clone(),
        }
    }

    /// One row, if there is one that is within reach.
    ///
    /// # Errors
    ///
    /// 403 when it belongs to a site without a grant. Under `/fhir` there is then none.
    pub async fn find<T: Kept>(&mut self, id: Uuid) -> Result<Option<T>, Problem> {
        self.one(id, Aim::Read).await
    }

    /// One row.
    ///
    /// # Errors
    ///
    /// 404 when there is none, or when whoever is asking has nothing to do with the patient. They are
    /// not told which. 403 when it belongs to a site without a grant.
    pub async fn read<T: Kept>(&mut self, id: Uuid) -> Result<T, Problem> {
        self.one(id, Aim::Read).await?.ok_or_else(missing::<T>)
    }

    /// One row, to change it. Nobody else can change it meanwhile, so what is decided now is still right
    /// when it is written.
    ///
    /// # Errors
    ///
    /// Like [`read`](Self::read).
    pub async fn hold<T: Kept>(&mut self, id: Uuid) -> Result<Held<T>, Problem> {
        let row = self.one(id, Aim::Change).await?;
        let row = row.ok_or_else(missing::<T>)?;
        Ok(self.held(row))
    }

    /// Waits until no other request is busy with this row, and lets none begin before this one is over.
    ///
    /// It is for a request that asks a service outside about the row. [`hold`](Self::hold) cannot see to
    /// that, because nothing is held any more while somebody else is asked: two requests to send the same
    /// thing would both find that it was not sent yet. This comes first, before anything is read, so that
    /// whoever had to wait sees what the one before has done. A second program that serves the same
    /// practice would not know who is busy here.
    ///
    /// It need not be a row. Requests that there may be only one of at a time take turns with an identifier that
    /// stands for all of them. As long as nothing has been read, whoever waits has no connection to the database.
    ///
    /// # Errors
    ///
    /// 409 when the other one takes too long.
    pub async fn take_turn(&mut self, with: Uuid) -> Result<(), Problem> {
        let turn = turn(with).await.ok_or_else(Problem::busy)?;
        self.turns.push(turn);
        Ok(())
    }

    /// Whether somebody else was busy with a row when this request asked for its turn.
    ///
    /// Whoever asked did not know yet what comes of that. When nothing was written down in the end, a service
    /// outside may have done something all the same and not have said so in time, and this request must not
    /// do it a second time.
    #[must_use]
    pub fn had_to_wait(&self) -> bool {
        self.turns.iter().any(|turn| turn.after_somebody)
    }

    /// Does something and keeps it at once, and does not give up when the database has a bad moment.
    ///
    /// It is for writing down what a service outside has done, because that cannot be undone here: a
    /// prescription that the pharmacy has and the chart knows nothing of is sent a second time. What did
    /// not work is undone and done anew for up to half a minute, unless it was refused for a reason that
    /// stays. So `work` begins by holding the row. When the database did not say whether it kept a change,
    /// the change can be there already. What `work` needs has to be its own, as in
    /// `async move |caller: &mut Caller| …`, or it cannot be used in a route, and the route has to be given
    /// the time for it with [`Route::may_take`](crate::Route::may_take).
    ///
    /// It belongs right after the answer of the service. What was done between the two is kept first, and
    /// that is tried once: when it does not work, `work` is not tried at all.
    ///
    /// # Errors
    ///
    /// What was wrong the last time, and nothing of it was kept as far as the database has said.
    pub async fn insist<T>(
        &mut self,
        work: impl AsyncFn(&mut Self) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        // What was done before this is not undone with it.
        self.keep().await?;
        let until = Tick::now() + INSISTENCE;
        loop {
            let done = match work(self).await {
                Ok(done) => self.keep().await.map(|()| done),
                Err(problem) => Err(problem),
            };
            let Err(problem) = done else {
                return done;
            };
            self.undo();
            if !problem.may_pass() || Tick::now() >= until {
                return Err(problem);
            }
            // It can go well in the end, and then nothing else says that something was wrong.
            if let Some(cause) = problem.source() {
                self.trail().tell("it is done anew", cause);
            }
            sleep(BREATHER).await;
        }
    }

    /// Every row that matches, to change them. Nobody else can change any of them meanwhile.
    ///
    /// They are held one after another in the order of their identifiers, whoever is asking. Otherwise two
    /// requests about the same rows could each hold what the other waits for. A row that somebody has
    /// changed a moment ago, so that it does not match any more, is not among them.
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn hold_all<T: Kept>(&mut self, filter: &Filter) -> Result<Vec<Held<T>>, Problem> {
        let order = [Order::Rising("id")];
        let found: Vec<T> = self
            .several(filter, &order, 0..u32::MAX, Aim::Change)
            .await?;
        let filter = self.within_reach(&T::LIMITS, filter, Aim::Change);
        let mut rows = Vec::new();
        for row in &found {
            let this = filter
                .clone()
                .is("id", identifier::<T>(&columns(row)?, "id")?);
            rows.extend(self.practice().await?.hold::<T>(&this).await?);
        }
        // Somebody can have moved one of them into another chart since it was found.
        let places = self.places(&rows).await?;
        if !self
            .looks_after::<T>(places.iter().filter_map(|place| place.chart))
            .await?
        {
            return Err(no_patient());
        }
        Ok(rows.into_iter().map(|row| self.held(row)).collect())
    }

    /// One page of the rows that match.
    ///
    /// One closed chart keeps the whole page back. Whoever looks after one patient would take what is left for all there
    /// is. A practice works on some lists together, though, such as the results that nobody has signed, and nobody looks
    /// after everybody in them. With `leave_out_closed` in the paging these come without what is in closed charts, and
    /// say how many rows that is.
    ///
    /// Nothing else is said about what is left out, and nothing is written down about it either, because nobody has asked
    /// for those charts. A question that names something in one chart, such as a visit, is refused as ever: the number
    /// would be about one patient. What is at a site without a grant is left out of every list, and is not counted.
    ///
    /// # Errors
    ///
    /// 404 when a row on the page is about a patient whom whoever is asking has nothing to do with, or the filter names
    /// one, and 403 when it names a site without a grant.
    pub async fn list<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<T>, Problem> {
        let leaves_out = paging.leave_out_closed == Some(Flag::True);
        if !leaves_out || self.practice().await?.names_a_record::<T>(filter).await? {
            return self.page(filter, order, paging, Aim::Read).await;
        }
        let (open, left_out) = self.without_closed::<T>(filter).await?;
        let page = self.page(&open, order, paging, Aim::Read).await?;
        Ok(Page { left_out, ..page })
    }

    /// Every row that matches, and when it is asked for without what is in closed charts, and with how many rows that is.
    /// It is for what is put together out of the rows of many patients, such as the balances that a practice has to
    /// collect, and for no question about one of them.
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn all_open<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        leave_out_closed: Option<Flag>,
    ) -> Result<(Vec<T>, Option<u64>), Problem> {
        if leave_out_closed != Some(Flag::True) {
            return Ok((self.all(filter, order).await?, None));
        }
        let (open, left_out) = self.without_closed::<T>(filter).await?;
        Ok((self.all(&open, order).await?, left_out))
    }

    /// How many of the rows that match are in closed charts. [`all_open`](Self::all_open) says it of everything that it was
    /// asked for. This is for when only some of that is worth a word, such as the bills on which something is owed.
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn closed<T: Kept>(&mut self, filter: &Filter) -> Result<Option<u64>, Problem> {
        Ok(self.without_closed::<T>(filter).await?.1)
    }

    /// The same question without what is in closed charts, and how many rows that is. There is no number when the rows do
    /// not say themselves whose chart they are in.
    ///
    /// The charts of everything that matches are looked at in one go. That is little as long as there are thousands of
    /// patients in it. For a practice where there are millions, this would be a question for the database.
    async fn without_closed<T: Kept>(
        &mut self,
        filter: &Filter,
    ) -> Result<(Filter, Option<u64>), Problem> {
        let Chart::Of(column) = T::LIMITS.chart else {
            return Ok((filter.clone(), None));
        };
        let somebodys = self.narrowed::<T>(filter, Aim::Read)?.is_set(column, true);
        let asked = Arc::clone(&self.asked);
        let practice = self.practice().await?;
        let charts: Vec<Uuid> = practice.values::<T, _>(column, &somebodys).await?;
        let is_account = T::LIMITS.is_account;
        let reasons = asked
            .reader()
            .reasons(practice, &charts, is_account)
            .await?;
        let open: Vec<Uuid> = reasons.into_keys().collect();
        let closed = somebodys.is_none_of(column, &open);
        let left_out = practice.count::<T>(&closed).await?;
        let nobodys = Filter::default().is_set(column, false);
        let open = Filter::default().is_one_of(column, open);
        Ok((filter.clone().either([nobodys, open]), Some(left_out)))
    }

    /// Every row that matches. For rows that belong together and are few, not for a list on a screen.
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn all<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        self.several(filter, order, 0..u32::MAX, Aim::Read).await
    }

    /// Every row about money that matches, at whichever site it was written, for working out what a patient owes
    /// altogether. What they owe does not depend on who is at the desk.
    ///
    /// Whoever is asking has to look after the patient all the same. None of these rows is for them to see, so nothing
    /// is written down about any: only what comes out of them may go into an answer. It does not compile for a table
    /// that says something about care.
    ///
    /// # Errors
    ///
    /// 404 when one is about a patient whom whoever is asking has nothing to do with.
    pub async fn across_sites<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        const { assert!(T::LIMITS.is_account, "these rows are about more than money") };
        let filter = self.in_own_chart(&T::LIMITS, filter);
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&filter, order, 0..u32::MAX).await?;
        let places = self.places(&rows).await?;
        let charts = places.iter().filter_map(|place| place.chart);
        if self.looks_after::<T>(charts).await? {
            Ok(rows)
        } else {
            Err(no_patient())
        }
    }

    /// When what the account of a patient rests on went from one status to another after this moment, the first move first.
    /// It is for working out how the account was by then. `updatedAt` of a row does not say it, because that is new with
    /// every change, whatever it is about.
    ///
    /// The audit trail does. Nobody is shown an entry of it here, so this does not take the permission to read it. Which
    /// rows it looks for comes from the account itself and cannot be handed in, so nothing comes out about any other. What
    /// some other program has changed in the database by itself is not in there.
    ///
    /// # Errors
    ///
    /// 404 when whoever is asking may not open the account of the patient.
    pub async fn account_moves(
        &mut self,
        patient: Uuid,
        after: Instant,
    ) -> Result<AccountMoves, Problem> {
        let theirs = Filter::default().is("patientId", patient);
        self.may_ask_about::<Statement>(&theirs).await?;
        let charges: Vec<ChargeItem> = self.across_sites(&theirs, &[]).await?;
        let parts: Vec<PaymentAllocation> = self.across_sites(&theirs, &[]).await?;
        let visits = charges.iter().map(|charge| charge.encounter_id);
        let charges = charges.iter().map(|charge| charge.id);
        // One payment can be for several people, and then it names another of them or nobody.
        let payments = parts.iter().map(|part| part.payment_id);
        Ok(AccountMoves {
            charges: self.moves::<ChargeItem, _>(charges, after).await?,
            visits: self.moves::<Encounter, _>(visits, after).await?,
            payments: self.moves::<Payment, _>(payments, after).await?,
        })
    }

    /// When these rows of a table went from one status to another after this moment. Whoever is asking must have been let
    /// see what these are taken from.
    async fn moves<T: Kept, S: DeserializeOwned>(
        &mut self,
        rows: impl IntoIterator<Item = Uuid>,
        after: Instant,
    ) -> Result<Vec<Moved<S>>, Problem> {
        let changed = Filter::default()
            .is("targetType", T::NAME)
            .is_one_of("targetId", rows)
            .after("occurredAt", after);
        let practice = self.practice().await?;
        let in_order = [Order::Rising("seq")];
        let entries: Vec<AuditEvent> = practice.list(&changed, &in_order, 0..u32::MAX).await?;
        let moves = entries.into_iter().filter_map(|entry| {
            // Only an entry about another status says what it was before.
            let from = entry.metadata?.get("statusFrom")?.clone();
            Some(Moved {
                id: entry.target_id?.parse().ok()?,
                at: entry.occurred_at,
                from: serde_json::from_value(from).ok()?,
            })
        });
        Ok(moves.collect())
    }

    /// Reads and holds rows that nobody is shown, to work something out, such as what a statement still asks for after a
    /// payment. They are not among what this request is said to have read. Whoever is asking has to look after the patient
    /// all the same, and that has its entry as ever. So has every change.
    pub fn unseen(&mut self) -> Unseen<'_> {
        Unseen {
            shown: self.shown.len(),
            caller: self,
        }
    }

    /// Whether whoever is asking may open the account of this patient. It is for something that is done either way, and is
    /// done better with what is in there. Nothing has been opened yet, so nothing is written down either.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn may_open_account(&mut self, patient: Uuid) -> Result<bool, Problem> {
        let asked = Arc::clone(&self.asked);
        let practice = self.practice().await?;
        let reasons = asked.reader().reasons(practice, &[patient], true).await?;
        Ok(!reasons.is_empty())
    }

    /// Whether [`all`](Self::all) leaves out any that match, because they are at a site without a grant. This is for
    /// something that would look complete without them, and it says nothing about them but that they are there.
    ///
    /// # Errors
    ///
    /// 404 when the question names a patient whom whoever is asking has nothing to do with.
    pub async fn leaves_out<T: Kept>(&mut self, filter: &Filter) -> Result<bool, Problem> {
        self.may_ask_about::<T>(filter).await?;
        let everywhere = self.in_own_chart(&T::LIMITS, filter);
        let within_reach = self.within_reach(&T::LIMITS, filter, Aim::Read);
        let practice = self.practice().await?;
        let all = practice.count::<T>(&everywhere).await?;
        Ok(practice.count::<T>(&within_reach).await? < all)
    }

    /// Whether anything matches, also what a patient does not get to read yet. Like [`leaves_out`](Self::leaves_out) this is
    /// for something that would look complete without it, and it says nothing about it but that it is there.
    ///
    /// # Errors
    ///
    /// 404 when the question names a patient whom whoever is asking has nothing to do with.
    pub async fn knows_of<T: Kept>(&mut self, filter: &Filter) -> Result<bool, Problem> {
        self.may_ask_about::<T>(filter).await?;
        Ok(self.practice().await?.count::<T>(filter).await? > 0)
    }

    /// The first row that matches, in this order.
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn first<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
    ) -> Result<Option<T>, Problem> {
        Ok(self.several(filter, order, 0..1, Aim::Read).await?.pop())
    }

    /// Lists for which nobody has to look after everybody in them, for one of a few reasons.
    ///
    /// # Errors
    ///
    /// 403 without the permission that the reason needs.
    pub fn every_chart(&mut self, purpose: Purpose) -> Result<EveryChart<'_>, Problem> {
        self.needs(purpose.permission())?;
        Ok(EveryChart(self))
    }

    /// The rows that belong to these: the lines of a claim.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn parts<'a, Whole: Kept + 'a, T: PartOf<Whole>>(
        &mut self,
        of: impl IntoIterator<Item = &'a Whole>,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        let mut wholes = Vec::new();
        for whole in of {
            wholes.push(identifier::<Whole>(&columns(whole)?, "id")?);
        }
        let filter = self.parts_of::<Whole, T>(wholes);
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&filter, order, 0..u32::MAX).await?;
        self.show_parts(&rows)?;
        Ok(rows)
    }

    /// What belongs to these, as far as whoever is asking may see it.
    fn parts_of<Whole: Kept, T: PartOf<Whole>>(
        &self,
        wholes: impl IntoIterator<Item = Option<Uuid>>,
    ) -> Filter {
        self.for_reader::<Whole, T>(Filter::default().is_one_of(T::COLUMN, wholes))
    }

    /// These parts, without those that patients do not get to see when a patient asks.
    fn for_reader<Whole: Kept, T: PartOf<Whole>>(&self, parts: Filter) -> Filter {
        if self.asked.principal.is_patient() {
            (T::FOR_PATIENTS)(parts)
        } else {
            parts
        }
    }

    /// The rows that have a part like this: the reports with a critical value. A part that patients do not get to see says
    /// nothing to them this way either.
    #[must_use]
    pub fn with_a_part<Whole: Kept, T: PartOf<Whole>>(&self, parts: Filter) -> Filter {
        Filter::default().named_by::<T>(T::COLUMN, self.for_reader::<Whole, T>(parts))
    }

    /// Which of the rows that `of` holds for have a part like this, when that cannot be asked
    /// [the database](Self::with_a_part): `is_it` says it of every part that matches `parts`.
    ///
    /// Nobody is shown any of these rows, and whoever asks may not be allowed to see each of them. So what comes back is
    /// only good for the filter of a [`list`](Self::list), which looks after that.
    ///
    /// The parts are read one after the other, and only the identifiers of the rows are kept. So `parts` should leave out all
    /// that the database can tell by itself.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn with_a_part_that<Whole: Kept, T: PartOf<Whole>>(
        &mut self,
        of: Filter,
        parts: Filter,
        is_it: impl Fn(&T) -> bool,
    ) -> Result<BTreeSet<Uuid>, Problem> {
        let filter = self.for_reader::<Whole, T>(parts.whose::<Whole>(T::COLUMN, of));
        let practice = self.practice().await?;
        let mut wholes = BTreeSet::new();
        let look = |part: T| {
            if is_it(&part) {
                wholes.extend(identifier::<T>(&columns(&part)?, T::COLUMN)?);
            }
            Ok::<_, Problem>(())
        };
        practice.each(&filter, look).await?;
        Ok(wholes)
    }

    /// The rows that belong to this one, without those that name something in a closed chart in this column, and how many
    /// rows that is: the lines of a remittance, which are about the claims of many patients.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn open_parts<Whole: Kept, T, Named>(
        &mut self,
        of: &Whole,
        column: &'static str,
        order: &[Order],
    ) -> Result<(Vec<T>, u64), Problem>
    where
        T: PartOf<Whole>,
        Named: Kept,
    {
        let all = self.parts_of::<Whole, T>([identifier::<Whole>(&columns(of)?, "id")?]);
        let practice = self.practice().await?;
        let somebodys = all.clone().is_set(column, true);
        let named: Vec<Uuid> = practice.values::<T, _>(column, &somebodys).await?;
        let named = Filter::default().is_one_of("id", named);
        let (open, _) = self.without_closed::<Named>(&named).await?;
        let about_nobody = Filter::default().is_set(column, false);
        let about_open = Filter::default().whose::<Named>(column, open);
        let open = all.clone().either([about_nobody, about_open]);
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&open, order, 0..u32::MAX).await?;
        let total = practice.count::<T>(&all).await?;
        let left_out = total.saturating_sub(rows.len() as u64);
        self.show_parts(&rows)?;
        Ok((rows, left_out))
    }

    /// The rows that these name and cannot be told without: the product and the lot of each line in the stock
    /// ledger. Whoever was given the lines gets them, wherever they are kept.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn named_by<Row: Table + Serialize, T: NamedBy<Row>>(
        &mut self,
        rows: &[Row],
    ) -> Result<Vec<T>, Problem> {
        let mut named = Vec::new();
        for row in rows {
            named.extend(identifier::<Row>(&columns(row)?, T::COLUMN)?);
        }
        let filter = Filter::default().is_one_of("id", named);
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&filter, &[], 0..u32::MAX).await?;
        self.show_parts(&rows)?;
        Ok(rows)
    }

    /// One page of the rows that belong to this one, for a list with pages to turn: the addenda of a note.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn page_of_parts<Whole: Kept, T: PartOf<Whole>>(
        &mut self,
        of: &Whole,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<T>, Problem> {
        let whole = identifier::<Whole>(&columns(of)?, "id")?;
        let filter = self.parts_of::<Whole, T>([whole]);
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&filter, order, paging.rows()).await?;
        let total = practice.count::<T>(&filter).await?;
        self.show_parts(&rows)?;
        Ok(Page::new(rows, paging, total))
    }

    /// Adds a row, and answers with it as the database has it.
    ///
    /// `row` is anything whose fields are named like the columns. What it leaves out, or what is `None`,
    /// gets the value the table has for it.
    ///
    /// # Errors
    ///
    /// 403 for a site without a grant, 404 for a patient the practice does not have, 409 when there is
    /// one like it already, 422 when it points at something that is not there, or that is in the chart of
    /// somebody else, see [`Limits::elsewhere`].
    pub async fn insert<T: Kept>(&mut self, row: &impl Serialize) -> Result<T, Problem> {
        let limits = T::LIMITS;
        let row = columns(row)?;
        let row: T = self.add(row, None, limits.elsewhere, limits.taken).await?;
        let named = fields::<T>(columns(&row)?);
        self.changed(&row, None, named, false).await?;
        Ok(row)
    }

    /// Adds rows that belong to one that was added or changed just before, such as the lines of a new
    /// claim. Which one that is gets filled in.
    ///
    /// The entry about the new claim covers its lines. What is added to a row that was there before can
    /// have an entry of its own, see [`PartOf::ACTION`].
    ///
    /// # Errors
    ///
    /// Like [`insert`](Self::insert), and 500 when nothing was written about the row they belong to.
    pub async fn insert_parts<Whole: Kept, T: PartOf<Whole>>(
        &mut self,
        of: &Whole,
        rows: impl IntoIterator<Item = impl Serialize>,
    ) -> Result<Vec<T>, Problem> {
        let whole = columns(of)?;
        let id = identifier::<Whole>(&whole, "id")?.unwrap_or_default();
        let Some(told) = self.told::<Whole>(id) else {
            let (part, whole) = (T::NAME, Whole::NAME);
            let problem = format!(
                "{part} was to be added to a {whole} without an entry: add or change the {whole} first"
            );
            return Err(Problem::internal(problem));
        };
        let own_action = T::ACTION.filter(|_| !told.action.ends_with(CREATED));
        let common = T::COMMON
            .iter()
            .map(|&column| (column.to_owned(), whole.get(column).cloned()));
        let common: Vec<_> = common
            .filter_map(|(column, value)| Some((column, value?)))
            .collect();
        let mut added = Vec::new();
        for (place, row) in rows.into_iter().enumerate() {
            let mut row = columns(&row)?;
            row.extend(common.iter().filter(|(_, value)| !value.is_null()).cloned());
            row.insert(T::COLUMN.to_owned(), json!(id));
            // The whole can be somebody else's: one payment can be for a whole family.
            let part = self.add(row, told.patient_id, &[T::COLUMN], None).await;
            let part: T = part.map_err(|problem| match T::LIST {
                Some(list) => about_one_of(list, place, problem),
                None => problem,
            })?;
            if let Some(action) = own_action {
                let part = columns(&part)?;
                let event = Event {
                    action,
                    target: T::NAME,
                    id: identifier::<T>(&part, "id")?
                        .unwrap_or_default()
                        .to_string(),
                    chart: told.patient_id,
                    facility: told.facility_id,
                    metadata: json!({ "fields": fields::<T>(part), T::COLUMN: id }),
                };
                let mut entry = self.asked.entry(event, Outcome::Success);
                entry.action += CREATED;
                entry.encounter_id = told.encounter_id;
                self.written.push(Written {
                    entry,
                    stays: false,
                });
            }
            added.push(part);
        }
        Ok(added)
    }

    /// The row that one names which was added or changed just before, to change it along with that one: the
    /// order that a report answers.
    ///
    /// Whoever could write the one does not have to look after the patient for this either. A laboratory
    /// reports on people it has never seen. There is no such row when it is not in the same chart, because
    /// that is a mistake, and those who look after the patient have to see it.
    ///
    /// # Errors
    ///
    /// When the database does not answer, and 500 when nothing was written about the row that names it.
    pub async fn hold_named<By: Kept, T: Kept>(
        &mut self,
        by: &By,
        column: &str,
    ) -> Result<Option<Held<T>>, Problem> {
        let row = columns(by)?;
        let own = identifier::<By>(&row, "id")?.unwrap_or_default();
        let Some(told) = self.told::<By>(own) else {
            let (by, named) = (By::NAME, T::NAME);
            let problem = format!(
                "a {named} was to be changed along with a {by} without an entry: add or change the {by} first"
            );
            return Err(Problem::internal(problem));
        };
        let Some(id) = identifier::<By>(&row, column)? else {
            return Ok(None);
        };
        let limits = T::LIMITS;
        let filter = self.in_own_chart(&limits, &Filter::default().is("id", id));
        let found: Vec<T> = self
            .practice()
            .await?
            .hold(&filter)
            .await?
            .into_iter()
            .collect();
        let place = self.places(&found).await?.into_iter().next();
        let is_within_reach = |place: Place| {
            place.chart == told.patient_id
                && self.closed_site(&limits, &place, Aim::Change).is_none()
        };
        let found = found
            .into_iter()
            .next()
            .filter(|_| place.is_some_and(is_within_reach));
        Ok(found.map(|row| self.held(row).filing()))
    }

    /// Changes a row, and answers with it as it is now.
    ///
    /// `change` is anything whose fields are named like the columns. What is `None` stays as it is, and
    /// [`Held::emptying`] takes something away.
    ///
    /// # Errors
    ///
    /// Like [`insert`](Self::insert), and 404 when the change moves the row into the chart of a patient
    /// whom whoever is asking has nothing to do with, unless that is what [`filing`](Held::filing) is.
    pub async fn update<T: Kept>(
        &mut self,
        held: Held<T>,
        change: &impl Serialize,
    ) -> Result<T, Problem> {
        if held.during != self.over {
            let table = T::NAME;
            return Err(Problem::internal(format!(
                "a {table} was changed that is not held any more: hold it again after the partner answered"
            )));
        }
        let mut change = columns(change)?;
        change.retain(|_, value| !value.is_null());
        let emptied = held
            .emptied
            .iter()
            .map(|&column| (column.to_owned(), Value::Null));
        change.extend(emptied);
        self.allows(&change).await?;

        let before = held.row;
        let mut whole = columns(&before)?;
        let filter = Filter::default().is("id", identifier::<T>(&whole, "id")?);
        let own = named(&whole, "patientId");
        let chart = named(&change, "patientId").or(own);
        // A program sends back all that it has read. What an old row names already is no change of it, as long as
        // the row stays in its chart.
        let said_again = change
            .iter()
            .filter(|(name, value)| chart == own && whole.get(*name) == Some(*value))
            .map(|(name, _)| name.as_str());
        let known: Vec<&str> = said_again.collect();
        let practice = self.practice().await?;
        let elsewhere = T::LIMITS.elsewhere;
        let rows = practice.update_in_chart::<T>(&filter, &change, chart, elsewhere, &known);
        let rows = rows.await.map_err(|error| {
            // What there is one of already can be made of a field that stays as it is, too.
            whole.extend(change.clone());
            refused(error, &whole, T::LIMITS.taken)
        })?;
        let row = rows.into_iter().next();
        let row = row.ok_or_else(|| Problem::internal("a row that is held was not changed"))?;
        let fields = change.into_iter().map(|(name, _)| name).collect();
        self.changed(&row, Some(&before), fields, !held.filing)
            .await?;
        Ok(row)
    }

    /// The practice's audit trail. Looking at it does not need a relationship to the patients in it,
    /// because whoever may is there to find out who had none.
    ///
    /// # Errors
    ///
    /// 403 without the permission to read it.
    pub fn audit_log(&mut self) -> Result<AuditLog<'_>, Problem> {
        self.needs(Permission::AuditRead)?;
        Ok(AuditLog(self))
    }

    // What follows is how the above is done.

    /// The entry about a row that this request has added or changed.
    fn told<T: Table>(&self, id: Uuid) -> Option<Entry> {
        let is_about = |written: &&Written| {
            written.entry.target_type == T::NAME
                && written.entry.target_id == Some(id.to_string())
                && !written.stays
        };
        let told = self.written.iter().find(is_about);
        told.map(|written| written.entry.clone())
    }

    /// A row that was just read for a change.
    pub(crate) fn held<T>(&self, row: T) -> Held<T> {
        Held {
            row,
            during: self.over,
            emptied: Vec::new(),
            filing: false,
        }
    }

    /// The transaction, which the first question opens.
    pub(crate) async fn practice(&mut self) -> Result<&Practice, Problem> {
        let practice = match self.open.take() {
            Some(practice) => practice,
            None => {
                self.database
                    .practice(self.asked.principal.practice)
                    .await?
            }
        };
        Ok(self.open.insert(practice))
    }

    /// The same question, limited to the one chart that somebody may be confined to, and for a patient to what of it is
    /// meant for them.
    fn in_own_chart<T>(&self, limits: &Limits<T>, filter: &Filter) -> Filter {
        let mut filter = filter.clone();
        if self.asked.principal.is_patient() {
            filter = (limits.for_patients)(filter);
        }
        let Some(own) = self.asked.principal.own_chart else {
            return filter;
        };
        match limits.chart {
            Chart::Itself => filter.is("id", own),
            Chart::Of(column) => filter.is(column, own),
            Chart::OfAppointment(column) => {
                let theirs = Filter::default().is("patientId", own);
                filter.whose::<Appointment>(column, theirs)
            }
            Chart::Shared => filter,
            // There is no row that is one of none.
            Chart::Staff => filter.is_one_of("id", None::<Uuid>),
        }
    }

    /// The same question, limited to what is within reach.
    fn within_reach<T>(&self, limits: &Limits<T>, filter: &Filter, aim: Aim) -> Filter {
        let filter = self.in_own_chart(limits, filter);
        if self.asked.reaches_every_site(aim) {
            return filter;
        }
        let granted = |filter: Filter, column| {
            let nowhere = Filter::default().is_set(column, false);
            let sites = &self.asked.principal.facilities;
            let mut within = vec![nowhere, Filter::default().is_one_of(column, sites)];
            if matches!(limits.site, Site::RegisteredAt(_)) {
                within.push(Filter::default().is_one_of("id", &self.found_anywhere));
            }
            filter.either(within)
        };
        match (limits.chart, limits.site.column()) {
            (Chart::OfAppointment(column), _) => {
                filter.whose::<Appointment>(column, granted(Filter::default(), "facilityId"))
            }
            (_, Some(column)) => granted(filter, column),
            (_, None) => filter,
        }
    }

    /// Lets a question that names patients by number find those who are registered at a site without a grant, when there is
    /// a reason to open their chart. Somebody who is booked here is in front of the desk, wherever they were registered.
    ///
    /// For a list of names a reason to open their account is enough, because a page that has a bill of theirs needs their
    /// name. No chart is opened by that, so nothing is written down about one.
    async fn finds_named<T: Kept>(&mut self, filter: &Filter, aim: Aim) -> Result<(), Problem> {
        let is_registered = matches!(T::LIMITS.site, Site::RegisteredAt(_));
        if !is_registered || self.asked.reaches_every_site(aim) {
            return Ok(());
        }
        let named = filter.names("id").map(Uuid::try_parse);
        let named: Vec<_> = named.filter_map(Result::ok).collect();
        let asked = Arc::clone(&self.asked);
        let practice = self.practice().await?;
        let is_index = aim == Aim::Everybody;
        let reasons = asked.reader().reasons(practice, &named, is_index).await?;
        self.found_anywhere = reasons.into_keys().collect();
        Ok(())
    }

    /// The same, and refuses a question that names a site without a grant.
    fn narrowed<T: Kept>(&mut self, filter: &Filter, aim: Aim) -> Result<Filter, Problem> {
        let limits = T::LIMITS;
        if let Site::At(column) = limits.site
            && !self.asked.is_fhir()
        {
            let named = filter
                .names(column)
                .filter_map(|name| Uuid::try_parse(name).ok());
            if let Some(site) = named
                .into_iter()
                .find(|site| !self.asked.reaches(*site, aim))
            {
                return Err(self.no_grant("Facility", site, None, site));
            }
        }
        Ok(self.within_reach(&limits, filter, aim))
    }

    /// Where these rows belong, in the same order.
    async fn places<T: Kept>(&mut self, rows: &[T]) -> Result<Vec<Place>, Problem> {
        let limits = T::LIMITS;
        let mut places = Vec::new();
        let mut appointments = Vec::new();
        for row in rows {
            let row = columns(row)?;
            let id = identifier::<T>(&row, "id")?.unwrap_or_default();
            let encounter = row.contains_key("encounterId").then_some("encounterId");
            places.push(Place {
                id,
                chart: match limits.chart {
                    Chart::Itself => Some(id),
                    Chart::Of(column) => identifier::<T>(&row, column)?,
                    Chart::OfAppointment(column) => {
                        appointments.push(identifier::<T>(&row, column)?.unwrap_or_default());
                        None
                    }
                    Chart::Shared | Chart::Staff => None,
                },
                facility: match limits.site.column() {
                    Some(column) => identifier::<T>(&row, column)?,
                    None => None,
                },
                encounter: encounter.map_or(Ok(None), |column| identifier::<T>(&row, column))?,
            });
        }
        if !appointments.is_empty() {
            let these = Filter::default().is_one_of("id", &appointments);
            let practice = self.practice().await?;
            let found: Vec<Appointment> = practice.list(&these, &[], 0..u32::MAX).await?;
            for (place, id) in places.iter_mut().zip(appointments) {
                if let Some(appointment) = found.iter().find(|found| found.id == id) {
                    place.chart = appointment.patient_id;
                    place.facility = Some(appointment.facility_id);
                }
            }
        }
        Ok(places)
    }

    async fn one<T: Kept>(&mut self, id: Uuid, aim: Aim) -> Result<Option<T>, Problem> {
        let limits = T::LIMITS;
        let filter = self.in_own_chart(&limits, &Filter::default().is("id", id));
        let practice = self.practice().await?;
        let row: Option<T> = match aim {
            Aim::Change => practice.hold(&filter).await?,
            Aim::Everybody | Aim::Read => practice.find(&filter).await?,
        };
        let looked_after = aim != Aim::Everybody;
        let Some(row) = row else {
            // Somebody who asks for a patient that is not there leaves the same trace as somebody who
            // asks for one they have nothing to do with.
            if looked_after && limits.chart == Chart::Itself {
                self.looks_after::<T>([id]).await?;
            }
            return Ok(None);
        };
        let place = self.places(std::slice::from_ref(&row)).await?;
        let place = place.into_iter().next().unwrap_or_default();
        if let Some(site) = self.closed_site(&limits, &place, aim) {
            let problem = self.no_grant(T::NAME, place.id, place.chart, site);
            return if self.asked.is_fhir() {
                Ok(None)
            } else {
                Err(problem)
            };
        }
        if looked_after && !self.looks_after::<T>(place.chart).await? {
            return Ok(None);
        }
        self.show::<T>(&[place]);
        Ok(Some(row))
    }

    async fn page<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
        aim: Aim,
    ) -> Result<Page<T>, Problem> {
        self.finds_named::<T>(filter, aim).await?;
        let rows = self.several(filter, order, paging.rows(), aim).await?;
        let total = self.count::<T>(filter, aim).await?;
        if rows.is_empty() && total > 0 {
            // A page after the last one says how many there are as well, so it takes what the first one takes.
            self.found::<T>(filter, order, 0..1, aim).await?;
        }
        Ok(Page::new(rows, paging, total))
    }

    async fn count<T: Kept>(&mut self, filter: &Filter, aim: Aim) -> Result<u64, Problem> {
        let filter = self.narrowed::<T>(filter, aim)?;
        Ok(self.practice().await?.count::<T>(&filter).await?)
    }

    async fn several<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        rows: Range<u32>,
        aim: Aim,
    ) -> Result<Vec<T>, Problem> {
        let (rows, places) = self.found(filter, order, rows, aim).await?;
        self.show::<T>(&places);
        Ok(rows)
    }

    /// Rows that match, and where they belong. Whoever is asking looks after everybody in them, and has not been
    /// shown any yet.
    async fn found<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        rows: Range<u32>,
        aim: Aim,
    ) -> Result<(Vec<T>, Vec<Place>), Problem> {
        let within_reach = self.narrowed::<T>(filter, aim)?;
        let is_for_everybody = aim == Aim::Everybody;
        if !is_for_everybody {
            self.may_ask_about::<T>(filter).await?;
        }
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&within_reach, order, rows).await?;
        let places = self.places(&rows).await?;
        let charts = places.iter().filter_map(|place| place.chart);
        if !is_for_everybody && !self.looks_after::<T>(charts).await? {
            return Err(no_patient());
        }
        Ok((rows, places))
    }

    /// Refuses a question that names a patient whom they do not look after. That there is nothing says something about
    /// a patient too, so it is a question about their chart, whatever comes of it.
    async fn may_ask_about<T: Kept>(&mut self, filter: &Filter) -> Result<(), Problem> {
        let Chart::Of(column) = T::LIMITS.chart else {
            return Ok(());
        };
        let named = filter.names(column).map(Uuid::try_parse);
        let named: Vec<_> = named.filter_map(Result::ok).collect();
        if self.looks_after::<T>(named).await? {
            Ok(())
        } else {
            Err(no_patient())
        }
    }

    /// Notes that these rows were handed out.
    fn show<T: Table>(&mut self, places: &[Place]) {
        self.shown.extend(places.iter().map(|place| Shown {
            table: T::NAME,
            id: place.id,
            chart: place.chart,
        }));
    }

    /// The same for rows that belong to another. They have no limits of their own to read a chart from.
    fn show_parts<T: Table + Serialize>(&mut self, rows: &[T]) -> Result<(), Problem> {
        for row in rows {
            let row = columns(row)?;
            self.shown.push(Shown {
                table: T::NAME,
                id: identifier::<T>(&row, "id")?.unwrap_or_default(),
                chart: named(&row, "patientId"),
            });
        }
        Ok(())
    }

    /// The site of a row, when it keeps the row out of reach.
    fn closed_site<T>(&self, limits: &Limits<T>, place: &Place, aim: Aim) -> Option<Uuid> {
        if matches!(limits.site, Site::RegisteredAt(_)) {
            return None;
        }
        place
            .facility
            .filter(|site| !self.asked.reaches(*site, aim))
    }

    /// The refusal of something at a site without a grant.
    fn no_grant(
        &mut self,
        table: &'static str,
        id: Uuid,
        chart: Option<Uuid>,
        site: Uuid,
    ) -> Problem {
        let event = Event {
            action: "authorisation.denied",
            target: table,
            id: id.to_string(),
            chart,
            facility: Some(site),
            metadata: json!({ "reason": "facility" }),
        };
        let problem = Problem::forbidden("This principal has no grant for that facility.");
        self.refuse(event, problem.for_reason("facility"))
    }

    /// Whether they look after each of these patients, or may open the account of each when that is what the rows are
    /// about. The first where it is not so ends it, and nothing is said about those who come after.
    async fn looks_after<T: Kept>(
        &mut self,
        charts: impl IntoIterator<Item = Uuid>,
    ) -> Result<bool, Problem> {
        let is_account = T::LIMITS.is_account;
        let mut open: Vec<Uuid> = Vec::new();
        for chart in charts {
            let is_open = self.looked_after.contains(&chart)
                || (is_account && self.accounts.contains(&chart));
            if !is_open && !open.contains(&chart) {
                open.push(chart);
            }
        }
        if open.is_empty() {
            return Ok(true);
        }
        let asked = Arc::clone(&self.asked);
        let practice = self.practice().await?;
        let reasons = asked.reader().reasons(practice, &open, is_account).await?;
        for chart in open {
            let event = |action, metadata| Event {
                action,
                target: Patient::NAME,
                id: chart.to_string(),
                chart: Some(chart),
                facility: None,
                metadata,
            };
            let Some(reason) = reasons.get(&chart) else {
                let _ = self.refuse(event("chart.access.denied", json!({})), no_patient());
                return Ok(false);
            };
            let emergency = *reason == Reason::BreakGlass;
            let relationship = reason.name();
            let (action, metadata) = if emergency {
                // Whoever goes through the emergencies reads here why, and need not look for where it was declared.
                let said = asked.reader().said(self.practice().await?, chart).await?;
                let metadata = json!({ "relationship": relationship, "reason": said });
                ("chart.access.breakGlass", metadata)
            } else {
                ("chart.access", json!({ "relationship": relationship }))
            };
            let mut entry = asked.entry(event(action, metadata), Outcome::Success);
            entry.breakglass = emergency;
            self.written.push(Written { entry, stays: true });
            let known = if *reason == Reason::Account {
                &mut self.accounts
            } else {
                &mut self.looked_after
            };
            known.insert(chart);
        }
        Ok(true)
    }

    /// Whether what is to be written stays within the limits: at a site that was granted, and in the
    /// chart of a patient of this practice, or in one's own.
    ///
    /// Every table calls these columns the same, so no table can be forgotten here.
    async fn allows(&mut self, row: &Map<String, Value>) -> Result<(), Problem> {
        if let Some(site) = named(row, "facilityId")
            && !self.asked.reaches(site, Aim::Change)
        {
            return Err(self.no_grant("Facility", site, None, site));
        }
        if let Some(chart) = named(row, "patientId") {
            let filter = Filter::default().is("id", chart);
            let own = self
                .asked
                .principal
                .own_chart
                .is_none_or(|own| own == chart);
            if !own || self.practice().await?.count::<Patient>(&filter).await? == 0 {
                return Err(no_patient());
            }
        }
        Ok(())
    }

    /// Adds a row. One that does not say itself whose it is, such as the line of a claim, is in the chart of
    /// what it belongs to.
    async fn add<T: Table>(
        &mut self,
        mut row: Map<String, Value>,
        chart: Option<Uuid>,
        elsewhere: &[&str],
        taken: Option<&str>,
    ) -> Result<T, Problem> {
        row.retain(|_, value| !value.is_null());
        self.allows(&row).await?;
        let chart = named(&row, "patientId").or(chart);
        let practice = self.practice().await?;
        practice
            .insert_in_chart(&row, chart, elsewhere)
            .await
            .map_err(|error| refused(error, &row, taken))
    }

    /// Notes that a row is new, or was changed, unless that has put it out of reach.
    async fn changed<T: Kept>(
        &mut self,
        row: &T,
        before: Option<&T>,
        fields: Vec<String>,
        looked_after: bool,
    ) -> Result<(), Problem> {
        let limits = T::LIMITS;
        let place = self.places(std::slice::from_ref(row)).await?;
        let place = place.into_iter().next().unwrap_or_default();
        if let Some(site) = self.closed_site(&limits, &place, Aim::Change) {
            return Err(self.no_grant(T::NAME, place.id, place.chart, site));
        }
        let own = self.asked.principal.own_chart;
        if own.is_some() && place.chart != own {
            return Err(no_patient());
        }
        // What was held is in a chart that was opened. A change can move it to another.
        if looked_after && !self.looks_after::<T>(place.chart).await? {
            return Err(no_patient());
        }

        let mut metadata = json!({ "fields": fields });
        if let (Value::Object(metadata), Value::Object(noted)) =
            (&mut metadata, (limits.noted)(row, before))
        {
            metadata.extend(noted);
        }
        let event = Event {
            action: limits.action,
            target: T::NAME,
            id: place.id.to_string(),
            chart: place.chart,
            facility: place.facility,
            metadata,
        };
        let mut entry = self.asked.entry(event, Outcome::Success);
        entry.action += if before.is_some() {
            ".updated"
        } else {
            CREATED
        };
        entry.encounter_id = place.encounter;
        self.written.push(Written {
            entry,
            stays: false,
        });
        Ok(())
    }

    /// Ends the transaction and keeps what was done in it, with everything there is to write down.
    pub(crate) async fn keep(&mut self) -> Result<(), Problem> {
        if self.open.is_none() && self.written.is_empty() {
            return Ok(());
        }
        self.practice().await?;
        let Some(practice) = self.open.take() else {
            return Ok(());
        };
        self.over += 1;
        let entries = self.written.iter().map(|written| &written.entry);
        practice.record(entries).await?;
        // From here on the database decides. When the time of the request is up before it has said so,
        // they must not be written once more.
        let written = std::mem::take(&mut self.written);
        let kept = practice.commit().await;
        if kept.is_err() {
            self.written = written;
        }
        Ok(kept?)
    }

    /// Undoes what was done since something was kept last, with the entries about it. What was refused and
    /// which charts were opened is still to be written down.
    fn undo(&mut self) {
        self.open = None;
        self.over += 1;
        self.written.retain(|written| written.stays);
    }

    /// Ends the request: keeps what was done when it went well, and undoes it when not. What was refused
    /// and which charts were opened is written down either way.
    pub(crate) async fn finish<A>(&mut self, outcome: Result<A, Problem>) -> Result<A, Problem> {
        let mut outcome = match outcome {
            Ok(answer) => self.keep().await.map(|()| answer),
            Err(problem) => Err(problem),
        };
        if let Err(problem) = &outcome {
            self.undo();
            if let Err(worse) = self.keep().await {
                // A refusal that nobody will find is not one to give. What went wrong before that is
                // still something that somebody has to know.
                if let Some(cause) = problem.source() {
                    self.trail().tell("it was undone", cause);
                }
                outcome = Err(worse);
            }
        }
        if let Some(entry) = shown(&self.asked, &self.shown)
            && let Err(problem) = self.trail().write(&[entry]).await
        {
            // The answer is decided. Taking it back would lose the reading as well as the entry.
            let (id, why) = (&self.asked.id, reasons(&problem));
            (self.asked.log)(&format!("{id} what was read was not written down: {why}"));
        }
        outcome
    }
}

/// Somebody who is shown nothing of what is read, see [`Caller::unseen`].
pub struct Unseen<'a> {
    caller: &'a mut Caller,
    /// How many rows they had been shown before.
    shown: usize,
}

impl Deref for Unseen<'_> {
    type Target = Caller;

    fn deref(&self) -> &Caller {
        self.caller
    }
}

impl DerefMut for Unseen<'_> {
    fn deref_mut(&mut self) -> &mut Caller {
        self.caller
    }
}

impl Drop for Unseen<'_> {
    fn drop(&mut self) {
        self.caller.shown.truncate(self.shown);
    }
}

/// Rows in whoever's chart, see [`Caller::every_chart`].
pub struct EveryChart<'a>(&'a mut Caller);

impl EveryChart<'_> {
    /// Like [`Caller::find`].
    ///
    /// # Errors
    ///
    /// 403 when it belongs to a site without a grant.
    pub async fn find<T: Kept>(&mut self, id: Uuid) -> Result<Option<T>, Problem> {
        self.0.one(id, Aim::Everybody).await
    }

    /// Like [`Caller::list`].
    ///
    /// # Errors
    ///
    /// 403 when the filter names a site without a grant.
    pub async fn list<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<T>, Problem> {
        self.0.page(filter, order, paging, Aim::Everybody).await
    }

    /// Like [`Caller::all`].
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn all<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        self.0.finds_named::<T>(filter, Aim::Everybody).await?;
        self.0
            .several(filter, order, 0..u32::MAX, Aim::Everybody)
            .await
    }

    /// How many rows match. Nobody is shown any of them, so nothing is written down about it.
    ///
    /// There is no such thing for charts that somebody has to look after, because a number says
    /// something about whoever they belong to as well.
    ///
    /// # Errors
    ///
    /// Like [`list`](Self::list).
    pub async fn count<T: Kept>(&mut self, filter: &Filter) -> Result<u64, Problem> {
        self.0.finds_named::<T>(filter, Aim::Everybody).await?;
        self.0.count::<T>(filter, Aim::Everybody).await
    }
}

/// The practice's audit trail, see [`Caller::audit_log`]. It can be read and not written.
pub struct AuditLog<'a>(&'a mut Caller);

impl AuditLog<'_> {
    const LIMITS: Limits<AuditEvent> = Limits {
        site: Site::At("facilityId"),
        ..Limits::of_a_patient("audit event", "audit")
    };

    /// One page of the entries that match. Those about a site without a grant are not among them.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn list(
        &mut self,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<AuditEvent>, Problem> {
        let filter = self.0.within_reach(&Self::LIMITS, filter, Aim::Read);
        let practice = self.0.practice().await?;
        let entries = practice.list(&filter, order, paging.rows()).await?;
        let total = practice.count::<AuditEvent>(&filter).await?;
        self.seen(&entries);
        Ok(Page::new(entries, paging, total))
    }

    /// One entry.
    ///
    /// # Errors
    ///
    /// 404 when there is none within reach.
    pub async fn read(&mut self, id: Uuid) -> Result<AuditEvent, Problem> {
        let filter = Filter::default().is("id", id);
        let filter = self.0.within_reach(&Self::LIMITS, &filter, Aim::Read);
        let entry: Option<AuditEvent> = self.0.practice().await?.find(&filter).await?;
        let entry = entry.ok_or_else(|| Problem::not_found("No such audit event."))?;
        self.seen(std::slice::from_ref(&entry));
        Ok(entry)
    }

    /// Part of the trail in the order it was written, of every site, to check that nobody has changed it
    /// with [`openrunic_database::audit::verify`]. An entry that is left out would look like one that was
    /// taken away.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn chain(&mut self, entries: Range<u32>) -> Result<Vec<AuditEvent>, Problem> {
        let practice = self.0.practice().await?;
        Ok(practice
            .list(&Filter::default(), &[Order::Rising("seq")], entries)
            .await?)
    }

    /// The next part of the trail after the entry with this number, like [`chain`](Self::chain), for a
    /// trail that is too long for one part. Counting from the first entry again would take longer with
    /// every part.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn chain_after(&mut self, seq: i64, most: u32) -> Result<Vec<AuditEvent>, Problem> {
        let later = Filter::default().after("seq", seq);
        let practice = self.0.practice().await?;
        Ok(practice
            .list(&later, &[Order::Rising("seq")], 0..most)
            .await?)
    }

    fn seen(&mut self, entries: &[AuditEvent]) {
        self.0.shown.extend(entries.iter().map(|entry| Shown {
            table: AuditEvent::NAME,
            id: entry.id,
            chart: entry.patient_id,
        }));
    }
}

/// The identifier in a column of a row that is to be written.
fn named(row: &Map<String, Value>, column: &str) -> Option<Uuid> {
    let value = row.get(column)?.as_str()?;
    Uuid::try_parse(value).ok()
}

fn missing<T: Kept>() -> Problem {
    Problem::not_found(format!("No such {}.", T::LIMITS.one))
}

fn no_patient() -> Problem {
    Problem::not_found("No such patient.")
}

/// A complaint about one of several rows, for whoever sent all of them.
fn about_one_of(list: &str, place: usize, mut problem: Problem) -> Problem {
    for issue in &mut problem.issues {
        issue.path = format!("{list}.{place}.{}", issue.path);
    }
    problem
}

/// Why the database did not take a row, as far as whoever sent it can do something about it.
fn refused(error: Error, row: &Map<String, Value>, taken: Option<&str>) -> Problem {
    if let Some(columns) = error.dangling().filter(|_| !error.has_no_practice()) {
        let issue = |column: &String| Issue {
            path: column.clone(),
            message: "there is no such record".to_owned(),
        };
        let issues = columns.iter().map(issue).collect();
        return Problem::validation("The request refers to something that is not there.", issues);
    }
    match (error.taken(), taken) {
        (Some(_), Some(sentence)) => Problem::conflict(filled(sentence, row)),
        _ => error.into(),
    }
}

/// A sentence with the fields of a row where it names them.
fn filled(sentence: &str, row: &Map<String, Value>) -> String {
    let mut filled = String::new();
    for part in sentence.split('{') {
        let Some((name, rest)) = part.split_once('}') else {
            filled.push_str(part);
            continue;
        };
        match row.get(name) {
            Some(Value::String(text)) => filled.push_str(text),
            Some(other) => filled.push_str(&other.to_string()),
            None => {}
        }
        filled.push_str(rest);
    }
    filled
}
