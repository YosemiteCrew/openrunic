//! Who owes something, for which visits, and what a payment for one of them is applied to.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_api_core::{Ids, Page as Rows, Paging};
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_api_payments::lines::{OpenPart, StatementLineAnswer};
use openrunic_api_payments::path;
use openrunic_api_payments::payments::NewAllocation;
use openrunic_api_payments::worklist::{Worklist, WorklistEntry};
use openrunic_app_core::{Answer, Visit};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use uuid::Uuid;

/// The names that the API gives in one answer.
const NAMES: usize = 100;

/// Every statement that somebody has not paid yet.
pub(crate) async fn worklist(visit: &Visit) -> Answer<Vec<WorklistEntry>> {
    let worklist: Worklist = visit.get(path::WORKLIST).await?;
    Ok(worklist.items)
}

/// The visits on a statement, and what is owed for each.
pub(crate) async fn lines(visit: &Visit, statement: Uuid) -> Answer<Vec<StatementLineAnswer>> {
    let lines: Rows<_> = visit.get(&path::statement_lines(statement)).await?;
    Ok(lines.data)
}

/// What the visits on a statement come to.
pub(crate) fn outstanding(lines: &[StatementLineAnswer]) -> i64 {
    lines.iter().map(|line| line.outstanding_cents).sum()
}

/// Somebody, with all the statements in one currency that they have not paid yet.
pub(crate) struct Account {
    pub(crate) patient: Uuid,
    pub(crate) statements: Vec<WorklistEntry>,
}

impl Account {
    pub(crate) fn balance(&self) -> i64 {
        let balances = self
            .statements
            .iter()
            .map(|one| i64::from(one.balance_cents));
        balances.sum()
    }

    pub(crate) fn currency(&self) -> &str {
        self.statements.first().map_or("USD", |one| &one.currency)
    }
}

/// The same statements, person by person, with whoever owes the most first. Somebody who owes in two currencies is there
/// twice, because one payment cannot be for both.
pub(crate) fn accounts(statements: Vec<WorklistEntry>) -> Vec<Account> {
    let mut accounts: BTreeMap<(Uuid, String), Vec<WorklistEntry>> = BTreeMap::new();
    for statement in statements {
        let whose = (statement.patient_id, statement.currency.clone());
        accounts.entry(whose).or_default().push(statement);
    }
    let accounts = accounts.into_iter();
    let mut accounts: Vec<_> = accounts
        .map(|((patient, _), statements)| Account {
            patient,
            statements,
        })
        .collect();
    accounts.sort_by_key(|account| std::cmp::Reverse(account.balance()));
    accounts
}

/// The people that the rows of a list are about.
#[derive(Default)]
pub(crate) struct People(BTreeMap<Uuid, PatientAnswer>);

impl People {
    pub(crate) async fn of(visit: &Visit, ids: impl IntoIterator<Item = Uuid>) -> Self {
        let ids: BTreeSet<_> = ids.into_iter().collect();
        let ids: Vec<_> = ids.into_iter().collect();
        let mut people = BTreeMap::new();
        for some in ids.chunks(NAMES) {
            let some = some.iter().copied();
            let found: Vec<PatientAnswer> = visit.named(PATIENTS, some).await;
            people.extend(found.into_iter().map(|patient| (patient.id, patient)));
        }
        Self(people)
    }

    /// Those of them who are called like this, or whose number has this in it.
    pub(crate) async fn called(
        visit: &Visit,
        ids: impl IntoIterator<Item = Uuid>,
        words: &str,
    ) -> Answer<Self> {
        let ids: BTreeSet<_> = ids.into_iter().collect();
        let ids: Vec<_> = ids.into_iter().collect();
        let mut people = BTreeMap::new();
        for some in ids.chunks(NAMES) {
            let query = PatientQuery {
                paging: Paging {
                    page: 1,
                    page_size: 100,
                },
                ids: Some(Ids(some.to_vec())),
                q: Some(words.to_owned()),
                ..PatientQuery::default()
            };
            let found: Rows<PatientAnswer> = visit.find(PATIENTS, &query).await?;
            people.extend(found.data.into_iter().map(|patient| (patient.id, patient)));
        }
        Ok(Self(people))
    }

    pub(crate) fn get(&self, id: Uuid) -> Option<&PatientAnswer> {
        self.0.get(&id)
    }

    /// The name as a list has it. A chart that is out of reach has none, and the row says so.
    pub(crate) fn listing(&self, t: Language, id: Uuid) -> String {
        self.get(id).map_or_else(
            || say!(t, "billing.patient.notShown").to_owned(),
            |patient| patient.name.listing(),
        )
    }

    /// The name as a sentence has it.
    pub(crate) fn full(&self, t: Language, id: Uuid) -> String {
        self.get(id).map_or_else(
            || say!(t, "billing.patient.notShown").to_owned(),
            |patient| patient.name.full(),
        )
    }
}

/// A visit for which something is still owed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenVisit {
    pub(crate) id: Uuid,
    pub(crate) day: Day,
    pub(crate) services: String,
    pub(crate) outstanding: i64,
    parts: Vec<OpenPart>,
}

impl OpenVisit {
    /// What so much of a payment is applied to. A visit can have several charges, and the money goes to one after the
    /// other, so that none of them gets more than is open on it.
    pub(crate) fn apply(&self, patient: Uuid, cents: i32) -> Vec<NewAllocation> {
        let mut left = cents;
        let mut applied = Vec::new();
        for part in &self.parts {
            let open = i32::try_from(part.outstanding_cents).map_or(left, |open| open.min(left));
            if open > 0 {
                left -= open;
                applied.push(NewAllocation {
                    patient_id: patient,
                    claim_id: part.claim_id,
                    claim_line_id: None,
                    charge_item_id: part.charge_item_id,
                    amount_cents: open,
                    adjustment_group_code: None,
                    adjustment_reason_code: None,
                    applied_at: None,
                    note: None,
                });
            }
        }
        applied
    }
}

/// The visits on these statements that something is owed for, from the oldest to the newest, and each of them once.
pub(crate) async fn open_visits(
    visit: &Visit,
    statements: &[WorklistEntry],
) -> Answer<Vec<OpenVisit>> {
    let mut visits: Vec<OpenVisit> = Vec::new();
    for statement in statements {
        let lines = lines(visit, statement.statement_id).await?.into_iter();
        for line in lines.filter(|line| line.outstanding_cents > 0) {
            if visits.iter().all(|known| known.id != line.encounter_id) {
                visits.push(OpenVisit {
                    id: line.encounter_id,
                    day: line.service_date,
                    services: line.services.join(", "),
                    outstanding: line.outstanding_cents,
                    parts: line.open,
                });
            }
        }
    }
    visits.sort_by_key(|visit| visit.day);
    Ok(visits)
}
