//! Whoever is asking, and the only way to a row.
//!
//! A function that serves a route gets a [`Caller`] and nothing else that knows the database. What it
//! reads through one is already narrowed to the practice, to the sites that were granted, to the one
//! chart somebody may be confined to, and to patients they look after. What it writes is checked
//! against the same limits. Both leave their entry in the audit trail, in the same transaction as the
//! change they are about. None of that can be asked for, forgotten or turned off in a route; which
//! table has which limits is written down once, in [`limits`](crate::limits).

use std::{
    collections::{BTreeSet, HashSet},
    error::Error as _,
    ops::{Deref, Range},
    sync::Arc,
    time::Duration,
};

use openrunic_database::{
    Database, Error, Filter, Order, Practice,
    audit::{Entry, Outcome},
    tables::{
        Table, practice::UserFacility, records::AuditEvent, registration::Patient,
        scheduling::Appointment,
    },
};
use openrunic_schema::{Instant, Issue};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::time::{Instant as Tick, sleep};
use uuid::Uuid;

use crate::{
    Actor, Page, Paging, Permission, Principal, Problem,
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
    /// How many transactions are over.
    over: u32,
    looked_after: HashSet<Uuid>,
    /// Those of whom only the account may be opened.
    accounts: HashSet<Uuid>,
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
            over: 0,
            looked_after: HashSet::new(),
            accounts: HashSet::new(),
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

    /// The member of staff who is asking, if it is one and not a patient or a program.
    #[must_use]
    pub fn staff(&self) -> Option<Uuid> {
        let principal = &self.asked.principal;
        let is_staff = principal.actor == Actor::User && principal.own_chart.is_none();
        let id = Uuid::try_parse(&principal.subject).ok();
        id.filter(|_| is_staff)
    }

    /// The member of staff who is asking, for a column that says who did something. It never comes from
    /// the request.
    ///
    /// # Errors
    ///
    /// 403 when it is a patient or a program.
    pub fn user(&mut self) -> Result<Uuid, Problem> {
        self.staff().ok_or_else(|| {
            let why = json!({ "reason": "not-staff" });
            self.turn_away(why, "This has to be done by a member of staff.")
        })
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
        let Some(user) = self.staff() else {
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
    /// # Errors
    ///
    /// 404 when a row on the page is about a patient whom whoever is asking has nothing to do with, and
    /// 403 when the filter names a site without a grant.
    pub async fn list<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<T>, Problem> {
        self.page(filter, order, paging, Aim::Read).await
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
        let filter = Filter::default().is_one_of(T::COLUMN, wholes);
        let practice = self.practice().await?;
        let rows: Vec<T> = practice.list(&filter, order, 0..u32::MAX).await?;
        self.show_parts(&rows)?;
        Ok(rows)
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
        let filter = Filter::default().is(T::COLUMN, whole);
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
    /// one like it already, 422 when it points at something that is not there.
    pub async fn insert<T: Kept>(&mut self, row: &impl Serialize) -> Result<T, Problem> {
        let row: T = self.add(columns(row)?, T::LIMITS.taken).await?;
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
        for row in rows {
            let mut row = columns(&row)?;
            row.extend(common.iter().filter(|(_, value)| !value.is_null()).cloned());
            row.insert(T::COLUMN.to_owned(), json!(id));
            let part: T = self.add(row, None).await?;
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
        let rows = self.practice().await?.update::<T>(&filter, &change).await;
        let rows = rows.map_err(|error| {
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
    fn held<T>(&self, row: T) -> Held<T> {
        Held {
            row,
            during: self.over,
            emptied: Vec::new(),
            filing: false,
        }
    }

    /// The transaction, which the first question opens.
    async fn practice(&mut self) -> Result<&Practice, Problem> {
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
            filter.either([nowhere, Filter::default().is_one_of(column, sites)])
        };
        match (limits.chart, limits.site.column()) {
            (Chart::OfAppointment(column), _) => {
                filter.whose::<Appointment>(column, granted(Filter::default(), "facilityId"))
            }
            (_, Some(column)) => granted(filter, column),
            (_, None) => filter,
        }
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
        self.refuse(event, problem)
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
            let action = if emergency {
                "chart.access.breakGlass"
            } else {
                "chart.access"
            };
            let metadata = json!({ "relationship": reason.name() });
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

    async fn add<T: Table>(
        &mut self,
        mut row: Map<String, Value>,
        taken: Option<&str>,
    ) -> Result<T, Problem> {
        row.retain(|_, value| !value.is_null());
        self.allows(&row).await?;
        let practice = self.practice().await?;
        practice
            .insert(&row)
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

/// Why the database did not take a row, as far as whoever sent it can do something about it.
fn refused(error: Error, row: &Map<String, Value>, taken: Option<&str>) -> Problem {
    if let Some(columns) = error.dangling() {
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
