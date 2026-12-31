//! What a kind of resource is made of: the rows of a table, what they can be searched by, and how one
//! of them is written.
//!
//! A kind of resource is one implementation of [`Resource`] for the rows of its table, in a file of its
//! own, and one line in [`RESOURCES`](crate::RESOURCES). There is nothing else to write: searching with
//! its pages and links, reading one, who may do that, the entries in the audit trail and what the
//! capability statement says are the same for all of them and follow from it.
//!
//! The files to copy from, in `src/resources`:
//!
//! - `observation.rs` is all that most of them need;
//! - `practitioner.rs` has a number that can stand in one of several columns;
//! - `claim.rs` reads something for the whole page besides the rows, see [`Parts`];
//! - `patient.rs` can do more than being searched and read.
//!
//! Rows that are no resource, and rows that cannot be written as one, are in the tests, in `one_more.rs`.

use std::pin::Pin;

use openrunic_api_core::{
    AuditLog, Caller, Page, Paging, Permission, Problem, Purpose, Route,
    limits::{Chart, Kept, NamedBy, PartOf},
};
use openrunic_database::{Filter, Order, tables::Table};
use openrunic_fhir::{Issue, IssueCode, Severity};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{Installation, parameter::Parameter, search::Search, serve};

/// A kind of resource, written for the rows it is made of.
pub trait Resource: Source {
    /// What FHIR calls it.
    const KIND: &str;

    /// The profile of US Core that it follows, by the end of its address.
    const PROFILE: Option<&str>;

    /// What there is to know about it that no parameter says, for the capability statement.
    const DOCUMENTATION: Option<&str> = None;

    /// What somebody needs to search for it and to read it.
    const NEEDS: Permission;

    /// What a search can be narrowed by, in the order the capability statement names it.
    const PARAMETERS: &[Parameter];

    /// The order of what is found. Rows that are the same in it come in the order of their identifiers.
    const ORDER: &[Order];

    /// What it takes to write a page of them besides the rows themselves: nothing, `()`, or a type of its
    /// own that says in [`Parts`] how it is read.
    type Parts: Parts<Self>;

    /// Which rows of the table are resources at all, when not every one is. A draft of a form is none.
    /// Neither a search nor somebody who knows the identifier finds the others.
    #[must_use]
    fn only() -> Filter {
        Filter::default()
    }

    /// Why this search may find patients whom nobody has to look after. Only the index of the patients
    /// has a reason, because somebody has to be found before their chart can be opened.
    #[must_use]
    fn purpose(_search: &Search) -> Option<Purpose> {
        None
    }

    /// What can be done with it besides searching and reading: what FHIR calls that, and its route.
    #[must_use]
    fn others() -> Vec<(&'static str, Route)> {
        Vec::new()
    }

    /// The resource, or why this row cannot be one.
    ///
    /// The reason is shown to whoever asked, in place of the resource. It names the row, and says
    /// nothing about the patient.
    ///
    /// # Errors
    ///
    /// The reason.
    fn write(&self, parts: &Self::Parts) -> Result<Value, String>;
}

/// What a page of rows needs before it can be written: the lines of its claims.
///
/// It is read for all rows of the page together. So a page of a hundred takes as many questions to the
/// database as a page of one.
#[diagnostic::on_unimplemented(
    message = "nobody has said how the `{Self}` of a page of `{Row}` is read",
    note = "a resource that needs nothing but its rows has `type Parts = ();`"
)]
pub trait Parts<Row>: Send + Sized + Sync {
    /// Reads it for these rows.
    fn of(
        rows: &[Row],
        records: &mut Records<'_>,
    ) -> impl Future<Output = Result<Self, Problem>> + Send;
}

impl<Row: Sync> Parts<Row> for () {
    async fn of(_: &[Row], _: &mut Records<'_>) -> Result<Self, Problem> {
        Ok(())
    }
}

/// Rows that can be resources, and the way to them.
///
/// Every table that a route can reach is one already. The audit trail is no such table. Its rows need a
/// type of their own here, which asks [`Records::audit_log`] for them.
pub trait Source: Send + Sized + Sync + 'static {
    /// Whose a row is.
    const CHART: Chart;

    /// What a row is known by, which never changes.
    ///
    /// # Errors
    ///
    /// When there is none.
    fn id(&self) -> Result<Uuid, Problem>;

    /// One page of those that match.
    fn page(
        records: &mut Records<'_>,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> impl Future<Output = Result<Page<Self>, Problem>> + Send;

    /// One of them, if it is among those that are resources, see [`Resource::only`]. A 404 when it is
    /// not, or is out of reach: whoever asked is told that there is none and not why.
    fn one(
        records: &mut Records<'_>,
        id: Uuid,
        only: Filter,
    ) -> impl Future<Output = Result<Self, Problem>> + Send;
}

impl<T: Kept + 'static> Source for T {
    const CHART: Chart = T::LIMITS.chart;

    fn id(&self) -> Result<Uuid, Problem> {
        #[derive(Deserialize)]
        struct Row {
            id: Uuid,
        }
        let Row { id } = Row::deserialize(serde_json::to_value(self)?)?;
        Ok(id)
    }

    async fn page(
        records: &mut Records<'_>,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<Self>, Problem> {
        match records.purpose {
            Some(purpose) => {
                let mut everybody = records.caller.every_chart(purpose)?;
                everybody.list(filter, order, paging).await
            }
            None => records.caller.list(filter, order, paging).await,
        }
    }

    async fn one(records: &mut Records<'_>, id: Uuid, only: Filter) -> Result<Self, Problem> {
        if only == Filter::default() {
            return records.caller.read(id).await;
        }
        let row = records.caller.first(&only.is("id", id), &[]).await?;
        row.ok_or_else(|| Problem::not_found("It is no resource."))
    }
}

/// The records of the practice, as far as this request reaches into them.
///
/// How far that is has been decided before a resource gets it, and there is no way to say it again
/// differently. A search reaches the patients whom whoever is asking looks after. An export reaches
/// everybody.
pub struct Records<'a> {
    caller: &'a mut Caller,
    purpose: Option<Purpose>,
    /// What the installation says about itself.
    pub installation: &'a Installation,
}

impl<'a> Records<'a> {
    /// What this caller reaches, for a reason that lets them see patients whom they do not look after,
    /// or without one.
    pub const fn new(
        caller: &'a mut Caller,
        purpose: Option<Purpose>,
        installation: &'a Installation,
    ) -> Self {
        Self {
            caller,
            purpose,
            installation,
        }
    }

    /// Every row that matches: the forms that these answers are to.
    ///
    /// Rows at a site without a grant are not among them, and a resource has to be right without them.
    ///
    /// # Errors
    ///
    /// 404 when one of them is about a patient whom whoever is asking has nothing to do with.
    pub async fn all<T: Kept>(
        &mut self,
        filter: &Filter,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        match self.purpose {
            Some(purpose) => self.caller.every_chart(purpose)?.all(filter, order).await,
            None => self.caller.all(filter, order).await,
        }
    }

    /// The rows with one of these identifiers in this column that are about the same patients: the goals of
    /// the plans on a page. Each plan is given by its identifier and its patient.
    ///
    /// An old row of one patient can name one of another, and so can one that no route writes. That one would
    /// be shown to whoever may see the first, or, when they have nothing to do with the other patient, keep the
    /// whole page from them. A resource has to compare the two once more, because both patients can be on the
    /// page.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn about_the_same<T: Kept>(
        &mut self,
        column: &'static str,
        these: impl Iterator<Item = (Uuid, Uuid)>,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        let (ids, patients): (Vec<_>, Vec<_>) = these.unzip();
        let filter = Filter::default()
            .is_one_of(column, ids)
            .is_one_of("patientId", patients);
        self.all(&filter, order).await
    }

    /// The rows that belong to these: the lines of claims.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn parts<'b, Whole: Kept + 'b, T: PartOf<Whole>>(
        &mut self,
        of: impl IntoIterator<Item = &'b Whole>,
        order: &[Order],
    ) -> Result<Vec<T>, Problem> {
        self.caller.parts(of, order).await
    }

    /// The rows that these name and cannot be told without: the product that a line of the stock ledger is
    /// about.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn named_by<Row: Table + Serialize, T: NamedBy<Row>>(
        &mut self,
        rows: &[Row],
    ) -> Result<Vec<T>, Problem> {
        self.caller.named_by(rows).await
    }

    /// The audit trail of the practice.
    ///
    /// # Errors
    ///
    /// 403 without the permission to read it.
    pub fn audit_log(&mut self) -> Result<AuditLog<'_>, Problem> {
        self.caller.audit_log()
    }
}

/// One page of what was found.
#[derive(Debug)]
pub struct Found {
    /// How many rows match, on this page or not.
    pub total: u64,
    /// What the last row on the page is known by, whether it is a resource or not.
    pub last: Option<Uuid>,
    /// The resources.
    pub resources: Vec<Value>,
    /// One for each row on the page that cannot be a resource. A page that is one short and does not say
    /// so would look like one on which there was one less to find.
    pub withheld: Vec<Issue>,
}

/// Finds and writes one page of a kind of resource. Every row on it is a resource or has a reason.
pub(crate) async fn found<R: Resource>(
    records: &mut Records<'_>,
    filter: Filter,
    order: &[Order],
    paging: Paging,
) -> Result<Found, Problem> {
    let filter = filter.either([R::only()]);
    let page = R::page(records, &filter, order, paging).await?;
    let parts = R::Parts::of(&page.data, records).await?;
    let mut found = Found {
        total: page.page.total,
        last: page.data.last().map(Source::id).transpose()?,
        resources: Vec::new(),
        withheld: Vec::new(),
    };
    for row in &page.data {
        match row.write(&parts) {
            Ok(resource) => found.resources.push(resource),
            Err(reason) => found.withheld.push(Issue {
                severity: Severity::Warning,
                code: IssueCode::Incomplete,
                diagnostics: reason,
                expression: Vec::new(),
            }),
        }
    }
    Ok(found)
}

/// The same without the type of the rows.
type Find = for<'a> fn(
    &'a mut Records<'_>,
    Filter,
    Paging,
) -> Pin<Box<dyn Future<Output = Result<Found, Problem>> + Send + 'a>>;

/// A kind of resource as the rest of this crate knows it, without the type of its rows.
pub struct Served {
    /// What FHIR calls it.
    pub kind: &'static str,
    /// The profile of US Core that it follows, by the end of its address.
    pub profile: Option<&'static str>,
    /// What there is to know about it that no parameter says.
    pub documentation: Option<&'static str>,
    /// What somebody needs to search for it and to read it.
    pub needs: Permission,
    /// What a search can be narrowed by.
    pub parameters: &'static [Parameter],
    /// Whose it is. What belongs to a patient is part of an export of the patients.
    pub chart: Chart,
    routes: fn() -> Vec<Route>,
    pub(crate) others: fn() -> Vec<(&'static str, Route)>,
    find: Find,
}

impl Served {
    /// The kind of resource that the rows of this table are.
    #[must_use]
    pub const fn of<R: Resource>() -> Self {
        Self {
            kind: R::KIND,
            profile: R::PROFILE,
            documentation: R::DOCUMENTATION,
            needs: R::NEEDS,
            parameters: R::PARAMETERS,
            chart: R::CHART,
            routes: serve::routes::<R>,
            others: R::others,
            find: |records, filter, paging| {
                Box::pin(found::<R>(records, filter, &[Order::Falling("id")], paging))
            },
        }
    }

    /// Where it is searched and read, and what else can be done with it.
    #[must_use]
    pub fn routes(&self) -> Vec<Route> {
        (self.routes)()
    }

    /// One page of the resources that match, for whoever goes through all of them.
    ///
    /// They are in the order of their identifiers. Those begin with the time, so the newest come first. Whoever
    /// wants the next page asks for what is below [`Found::last`]: it begins there whatever has been changed since,
    /// and one with a number would leave out a row for each that is gone from those before.
    ///
    /// # Errors
    ///
    /// 403 without the permission that the reason to go through them needs.
    pub async fn find(
        &self,
        records: &mut Records<'_>,
        filter: Filter,
        paging: Paging,
    ) -> Result<Found, Problem> {
        (self.find)(records, filter, paging).await
    }
}
