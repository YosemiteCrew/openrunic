//! Who owes something, for which visits, and what a payment for one of them is applied to.

use std::collections::BTreeMap;

use openrunic_api_core::{Flag, Page as Rows};
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_payments::lines::{OpenPart, StatementLineAnswer};
use openrunic_api_payments::path;
use openrunic_api_payments::payments::NewAllocation;
use openrunic_api_payments::worklist::{Worklist, WorklistEntry, WorklistQuery};
use openrunic_app_core::{Answer, Visit};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use openrunic_web_claims::shared;
use uuid::Uuid;

/// Every statement that somebody has not paid yet and whose account is open to whoever is looking, and how many more there
/// are in accounts that are not.
pub(crate) async fn worklist(visit: &Visit) -> Answer<(Vec<WorklistEntry>, u64)> {
    let query = WorklistQuery {
        leave_out_closed: Some(Flag::True),
        ..WorklistQuery::default()
    };
    let worklist: Worklist = visit.find(path::WORKLIST, &query).await?;
    Ok((worklist.items, worklist.left_out.unwrap_or_default()))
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
        let whose = (
            statement.patient_id,
            statement.currency.to_ascii_uppercase(),
        );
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
        Self::these(visit.named(PATIENTS, ids).await)
    }

    fn these(patients: Vec<PatientAnswer>) -> Self {
        let people = patients.into_iter().map(|patient| (patient.id, patient));
        Self(people.collect())
    }

    /// Those of them who are called like this, or whose number has this in it.
    pub(crate) async fn called(
        visit: &Visit,
        ids: impl IntoIterator<Item = Uuid>,
        words: &str,
    ) -> Answer<Self> {
        Ok(Self::these(shared::called(visit, ids, words).await?))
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
    /// How much of that the patient has been told on a statement.
    pub(crate) asked_for: i64,
    parts: Vec<OpenPart>,
}

impl OpenVisit {
    /// What so much of a payment is applied to. A visit can have several charges, and the money goes to one after the
    /// other, so that none of them gets more than is open on it. One that is among them twice gets it all at once, and is on
    /// the receipt once.
    pub(crate) fn apply(&self, patient: Uuid, cents: i32) -> Vec<NewAllocation> {
        let mut left = cents;
        let mut applied: Vec<NewAllocation> = Vec::new();
        for part in &self.parts {
            let open = i32::try_from(part.outstanding_cents).map_or(left, |open| open.min(left));
            if open <= 0 {
                continue;
            }
            left -= open;
            let is_the_same = |known: &&mut NewAllocation| {
                (known.claim_id, known.charge_item_id) == (part.claim_id, part.charge_item_id)
            };
            if let Some(known) = applied.iter_mut().find(is_the_same) {
                known.amount_cents += open;
                continue;
            }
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
            let is_known = |known: &&mut OpenVisit| known.id == line.encounter_id;
            if let Some(known) = visits.iter_mut().find(is_known) {
                // One of two statements about a visit can have been made later, and ask for more of it. Only in its own order
                // does all of that come before what neither of them asks for.
                if known.asked_for < line.asked_for_cents {
                    known.asked_for = line.asked_for_cents;
                    known.parts = line.open;
                }
                continue;
            }
            visits.push(OpenVisit {
                id: line.encounter_id,
                day: line.service_date,
                services: line.services.join(", "),
                outstanding: line.outstanding_cents,
                asked_for: line.asked_for_cents,
                parts: line.open,
            });
        }
    }
    visits.sort_by_key(|visit| visit.day);
    Ok(visits)
}
