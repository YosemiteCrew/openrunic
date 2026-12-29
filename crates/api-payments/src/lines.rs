//! What a statement is made of: visit by visit what was charged, what insurers have paid of it, and what
//! the patient still owes.
//!
//! None of it is kept. It is worked out from the charges, the claims and the payments whenever somebody
//! asks, so what the patient paid a moment ago is in it. What an insurer paid for a claim is in it once
//! the claim says so.

use std::{collections::BTreeMap, iter::successors};

use openrunic_api_core::{
    About, Caller, Held, Id, Json, Method, Page, Permission, Problem, Route, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        clinical::{Encounter, EncounterStatus},
        financial::{
            ChargeItem, ChargeItemStatus, Claim, ClaimLine, ClaimStatus, Payment,
            PaymentAllocation, PaymentSource, PaymentStatus, Statement,
        },
    },
};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{path, statements::SCHEDULED};

/// What a patient owes for one visit.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementLineAnswer {
    /// The visit.
    pub encounter_id: Uuid,
    /// The day of it.
    pub service_date: Day,
    /// What was done, in the words of each charge.
    pub services: Vec<String>,
    /// How much was charged for it.
    pub charged_cents: i64,
    /// How much of that insurers have paid.
    pub insurance_paid_cents: i64,
    /// How much of that nobody has to pay.
    pub adjusted_cents: i64,
    /// How much of that is for the patient to pay. As long as an insurer has not decided about a claim,
    /// none of it is.
    pub patient_share_cents: i64,
    /// How much of their share the patient has paid.
    pub patient_paid_cents: i64,
    /// How much of it is still open. It is less than nothing when they have paid more than their share,
    /// as somebody has who paid before the insurer decided.
    pub outstanding_cents: i64,
    /// What a payment for this visit is applied to. Together it comes to what is still open, and there
    /// is none when nothing is.
    pub open: Vec<OpenPart>,
}

/// Something for which the patient still owes money: a claim that an insurer has decided about, or a
/// charge that is on no claim.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPart {
    /// The claim, when it is one.
    pub claim_id: Option<Uuid>,
    /// The charge, when it is one.
    pub charge_item_id: Option<Uuid>,
    /// How much of it is open.
    pub outstanding_cents: i64,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::statement_lines("{id}"),
        needs(Permission::PaymentRead, lines),
        About {
            operation: "listStatementLines",
            tag: "statements",
            summary: "List what a statement is made of.",
            description: "One line for each visit in its period, oldest first, with what was charged, \
                what insurers paid, and what the patient still owes. Computed on read, so what the \
                patient paid counts as soon as the payment is posted. What an insurer decided counts \
                once its claim says so. Visits at a site without a grant are not among the lines, \
                and neither are visits that were CANCELLED or ENTERED_IN_ERROR.",
            answers: &[(200, "The lines.")],
        },
    )
    .id_is("Statement id (UUIDv7).")
}

async fn lines(
    caller: &mut Caller,
    Id(id): Id,
) -> Result<Json<Page<StatementLineAnswer>>, Problem> {
    let statement: Statement = caller.read(id).await?;
    let charges = caller.all(&charged_to(&statement), &BY_DAY).await?;
    let ledger = Ledger::of(caller, &statement, charges).await?;
    Ok(Json(Page::whole(ledger.lines(), 500)))
}

/// The charges of whoever a statement is for. Nobody owes anything for a visit that did not take place, whatever was
/// charged for it before that was known.
fn charged_to(statement: &Statement) -> Filter {
    let billable = Filter::default().is_one_of("status", EncounterStatus::BILLABLE);
    Filter::default()
        .is("patientId", statement.patient_id)
        .whose::<Encounter>("encounterId", billable)
}

const BY_DAY: [Order; 2] = [Order::Rising("serviceDate"), Order::Rising("id")];

/// Statements that somebody still has to pay, with what was open on their visits before a payment moved.
/// Nobody else can change one of them until this request is over.
pub(crate) struct Owed(Vec<(Held<Statement>, i64)>);

impl Owed {
    /// The statements of these patients, or none of them when they are to stay as they are.
    ///
    /// A payment that is taken back may have lowered none of them. It is counted all the same in those that were made
    /// since it was posted, and only these are meant then.
    pub(crate) async fn of(
        caller: &mut Caller,
        settles: Option<bool>,
        made_since: Option<Instant>,
        patients: impl Iterator<Item = Uuid>,
    ) -> Result<Self, Problem> {
        let patients = patients.filter(|_| settles == Some(true));
        let theirs = Filter::default()
            .is_one_of("patientId", patients)
            .is_one_of("status", SCHEDULED)
            .given(made_since, |theirs, posted| {
                theirs.after("createdAt", posted)
            });
        // Everybody takes them in the same order. So of two payments for one patient one waits, and never both.
        let found: Vec<Statement> = caller.all(&theirs, &[Order::Rising("id")]).await?;
        let mut owed = Vec::new();
        for statement in found {
            let statement = caller.hold::<Statement>(statement.id).await?;
            if SCHEDULED.contains(&statement.status) {
                let open = outstanding(caller, &statement).await?;
                owed.push((statement, open));
            }
        }
        Ok(Self(owed))
    }

    /// Moves each balance by as much as its visits have moved.
    ///
    /// It is not set to what they come to, because a balance that another program brought along has no visits at all. A
    /// payment in another currency is refused: nobody here knows how much of the balance it would be.
    pub(crate) async fn settle(self, caller: &mut Caller, currency: &str) -> Result<(), Problem> {
        for (statement, before) in self.0 {
            let moved = outstanding(caller, &statement).await? - before;
            if moved != 0 {
                let asks_for = &statement.currency;
                if !asks_for.eq_ignore_ascii_case(currency) {
                    return Err(Problem::conflict(format!(
                        "A payment in {currency} cannot settle a statement in {asks_for}."
                    )));
                }
                let balance = i64::from(statement.balance_cents) + moved;
                let settled = json!({ "balanceCents": balance });
                caller.update(statement, &settled).await?;
            }
        }
        Ok(())
    }
}

/// What the visits of a statement come to, at whichever site they were. Somebody at another one can take a payment for
/// them, and the patient owes that much less then.
async fn outstanding(caller: &mut Caller, statement: &Statement) -> Result<i64, Problem> {
    let charges = charged_to(statement);
    let charges = caller.across_sites(&charges, &BY_DAY).await?;
    let lines = Ledger::of(caller, statement, charges).await?.lines();
    Ok(lines.iter().map(|line| line.outstanding_cents).sum())
}

/// Whose money an allocation is about.
#[derive(Clone, Copy, PartialEq)]
enum Payer {
    /// An insurer. What it paid for a claim is in the claim as well.
    Insurer,
    /// The patient, or somebody for them.
    Patient,
    /// Nobody. The practice asks for less.
    Practice,
}

/// Everything that says what the patient owes for these visits. What was voided or replaced since is
/// there as well, because they may have paid for it.
struct Ledger {
    /// The charges, under the first day of their visit and the visit.
    visits: BTreeMap<(Day, Uuid), Vec<ChargeItem>>,
    /// The claims about them.
    claims: Vec<Claim>,
    claim_lines: Vec<ClaimLine>,
    /// What posted payments were applied to, under the visit.
    applied: BTreeMap<Uuid, Vec<(Payer, PaymentAllocation)>>,
}

impl Ledger {
    /// The ledger of a statement, from these charges of the patient.
    async fn of(
        caller: &mut Caller,
        statement: &Statement,
        charges: Vec<ChargeItem>,
    ) -> Result<Self, Problem> {
        let theirs = Filter::default().is("patientId", statement.patient_id);
        let visits = within(statement, charges);

        let encounters = visits.keys().map(|(_, encounter)| encounter);
        let about = theirs.clone().is_one_of("encounterId", encounters);
        let claims: Vec<Claim> = caller.all(&about, &[Order::Rising("id")]).await?;
        let claim_lines: Vec<ClaimLine> = caller.parts(&claims, &[]).await?;

        let charges = visits.values().flatten().map(|charge| charge.id);
        let towards = theirs.either([
            Filter::default().is_one_of("claimId", claims.iter().map(|claim| claim.id)),
            Filter::default().is_one_of("claimLineId", claim_lines.iter().map(|line| line.id)),
            Filter::default().is_one_of("chargeItemId", charges),
        ]);
        let mut ledger = Self {
            visits,
            claims,
            claim_lines,
            applied: BTreeMap::new(),
        };
        for (payer, sources) in [
            (Payer::Insurer, vec![PaymentSource::PayerEra]),
            (
                Payer::Patient,
                vec![PaymentSource::Patient, PaymentSource::Adapter],
            ),
            (Payer::Practice, vec![PaymentSource::Adjustment]),
        ] {
            // A payment that was taken back has counterparts that come to nothing with it, and one that
            // is pending may still fail. So only what is posted counts.
            let posted = Filter::default()
                .is("status", PaymentStatus::Posted)
                .is_one_of("source", sources);
            let towards = towards.clone().whose::<Payment>("paymentId", posted);
            for allocation in caller.all(&towards, &[]).await? {
                ledger.book(payer, allocation);
            }
        }
        Ok(ledger)
    }

    /// Puts an allocation where its visit is. It may name a claim, a line of one, a charge, or all of
    /// them, and is counted once.
    fn book(&mut self, payer: Payer, mut allocation: PaymentAllocation) {
        let mut lines = self.claim_lines.iter();
        let line = lines.find(|line| Some(line.id) == allocation.claim_line_id);
        allocation.claim_id = allocation.claim_id.or(line.map(|line| line.claim_id));
        let mut claims = self.claims.iter();
        let claim = claims.find(|claim| Some(claim.id) == allocation.claim_id);
        let mut charges = self.visits.values().flatten();
        let charge = charges.find(|charge| Some(charge.id) == allocation.charge_item_id);
        let visit = claim
            .map(|claim| claim.encounter_id)
            .or(charge.map(|charge| charge.encounter_id));
        if let Some(visit) = visit {
            let visit = self.applied.entry(visit).or_default();
            visit.push((payer, allocation));
        }
    }

    fn lines(&self) -> Vec<StatementLineAnswer> {
        let visits = self.visits.iter();
        visits
            .map(|((day, visit), charges)| self.line(*day, *visit, charges))
            .collect()
    }

    fn line(&self, day: Day, visit: Uuid, charges: &[ChargeItem]) -> StatementLineAnswer {
        let charges: Vec<_> = charges.iter().filter(|charge| stands(charge)).collect();
        let claims = self.claims.iter();
        let claims: Vec<_> = claims
            .filter(|claim| claim.encounter_id == visit && self.counts(claim))
            .collect();
        let mut line = StatementLineAnswer {
            encounter_id: visit,
            service_date: day,
            services: charges
                .iter()
                .map(|charge| charge.display.clone())
                .collect(),
            charged_cents: sum(&charges, |charge| charge.total_price_cents),
            insurance_paid_cents: sum(&claims, |claim| claim.total_paid_cents),
            adjusted_cents: sum(&claims, |claim| claim.total_adjusted_cents),
            patient_share_cents: 0,
            patient_paid_cents: 0,
            outstanding_cents: 0,
            open: Vec::new(),
        };
        let mut shares = self.shares(&claims, &charges);
        for (payer, allocation) in self.applied.get(&visit).into_iter().flatten() {
            let pays = allocation.adjustment_group_code.is_none();
            let theirs = pays && *payer == Payer::Patient;
            // What the patient paid for something that is gone has paid for the rest of the visit.
            // Everything else is gone with it.
            let place = self.place(allocation, &shares).or(theirs.then_some(0));
            let Some(share) = place.and_then(|place| shares.get_mut(place)) else {
                continue;
            };
            let amount = i64::from(allocation.amount_cents);
            match (payer, share.of) {
                (Payer::Patient, _) if pays => share.paid += amount,
                // The claim says it already.
                (Payer::Insurer, Part::Claim(_)) => {}
                (Payer::Insurer, Part::Charge(_)) if pays => {
                    share.asked -= amount;
                    line.insurance_paid_cents += amount;
                }
                _ => {
                    share.asked -= amount;
                    line.adjusted_cents += amount;
                }
            }
        }
        for share in &mut shares {
            // More can be taken off a price than there is of it. That is no money of the patient.
            share.asked = share.asked.max(0);
            line.patient_share_cents += share.asked;
            line.patient_paid_cents += share.paid;
        }
        line.outstanding_cents = line.patient_share_cents - line.patient_paid_cents;
        // Too much for one thing is there for the others, so nobody is asked for more than they owe.
        let mut left = line.outstanding_cents;
        for share in shares {
            let open = left.min(share.asked - share.paid);
            if open > 0 {
                left -= open;
                line.open.push(share.of.open(open));
            }
        }
        line
    }

    /// What the patient is asked for: what insurers have left of their claims, and every charge that is
    /// on none.
    fn shares(&self, claims: &[&Claim], charges: &[&ChargeItem]) -> Vec<Share> {
        // Of two insurers the second says what is left.
        let decided = claims
            .iter()
            .filter(|claim| self.last_after(claim.id) == claim.id)
            .map(|claim| (Part::Claim(claim.id), for_patient(claim)));
        let alone = charges
            .iter()
            .filter(|charge| self.claim_with(charge.id).is_none())
            .map(|charge| (Part::Charge(charge.id), charge.total_price_cents));
        let shares = decided.chain(alone).map(|(of, asked)| Share {
            of,
            asked: asked.into(),
            paid: 0,
        });
        shares.collect()
    }

    /// Which of these an allocation is for. There is none when it was for something that is gone.
    fn place(&self, allocation: &PaymentAllocation, shares: &[Share]) -> Option<usize> {
        let charge = allocation.charge_item_id;
        let with_it = charge.and_then(|charge| self.claim_with(charge));
        let last = |claim| Part::Claim(self.last_after(claim));
        let named = [
            allocation.claim_id.map(last),
            with_it.map(last),
            charge.map(Part::Charge),
        ];
        let mut named = named.into_iter().flatten();
        named.find_map(|part| shares.iter().position(|share| share.of == part))
    }

    /// The claim that a charge is on now.
    fn claim_with(&self, charge: Uuid) -> Option<Uuid> {
        let lines = self.claim_lines.iter();
        let lines = lines.filter(|line| line.charge_item_id == charge);
        let of = |line: &ClaimLine| self.claims.iter().find(|claim| claim.id == line.claim_id);
        let mut claims = lines.filter_map(of);
        let claim = claims.find(|claim| self.counts(claim));
        claim.map(|claim| claim.id)
    }

    /// Whether a claim still says what is owed. It does until it is void or there is another in its
    /// place, also when it is marked for that already.
    fn counts(&self, claim: &Claim) -> bool {
        claim.status != ClaimStatus::Void && self.now(claim.id) == claim.id
    }

    /// The claim that has taken the place of this one, or this one.
    fn now(&self, claim: Uuid) -> Uuid {
        self.last(claim, |next| next.prior_claim_id)
    }

    /// The claim to the last insurer, beginning with this one.
    fn last_after(&self, claim: Uuid) -> Uuid {
        self.last(self.now(claim), |next| {
            let first = next.secondary_of_id.filter(|_| self.counts(next));
            first.map(|first| self.now(first))
        })
    }

    /// The last of several claims, each of which says after which one it comes. A void one comes after
    /// none.
    fn last(&self, first: Uuid, after: impl Fn(&Claim) -> Option<Uuid>) -> Uuid {
        let next = |claim: &Uuid| {
            let mut claims = self.claims.iter();
            let next =
                claims.find(|next| next.status != ClaimStatus::Void && after(next) == Some(*claim));
            next.map(|next| next.id)
        };
        // No more than there are claims, also when two wrongly name each other.
        let claims = successors(Some(first), next).take(self.claims.len());
        claims.last().unwrap_or(first)
    }
}

/// How much of a claim is for the patient. While it goes out once more it keeps the figures of the last
/// decision, and they do not count until there is a new one.
const fn for_patient(claim: &Claim) -> i32 {
    match claim.status {
        ClaimStatus::Paid | ClaimStatus::Partial | ClaimStatus::Denied => {
            claim.patient_responsibility_cents
        }
        _ => 0,
    }
}

fn stands(charge: &ChargeItem) -> bool {
    charge.status != ChargeItemStatus::Voided
}

fn sum<T>(rows: &[T], cents: impl Fn(&T) -> i32) -> i64 {
    rows.iter().map(|row| i64::from(cents(row))).sum()
}

/// What the patient is asked for one thing, and what they paid for it.
struct Share {
    of: Part,
    asked: i64,
    paid: i64,
}

/// What the patient owes something for.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Claim(Uuid),
    Charge(Uuid),
}

impl Part {
    const fn open(self, outstanding_cents: i64) -> OpenPart {
        let (claim_id, charge_item_id) = match self {
            Self::Claim(id) => (Some(id), None),
            Self::Charge(id) => (None, Some(id)),
        };
        OpenPart {
            claim_id,
            charge_item_id,
            outstanding_cents,
        }
    }
}

/// The visits that a statement covers. A visit of several days belongs to the period in which it began,
/// so no two statements ask for the same money. One of which every charge was voided is no longer there.
fn within(
    statement: &Statement,
    charges: Vec<ChargeItem>,
) -> BTreeMap<(Day, Uuid), Vec<ChargeItem>> {
    let mut visits: BTreeMap<Uuid, Vec<ChargeItem>> = BTreeMap::new();
    for charge in charges {
        visits.entry(charge.encounter_id).or_default().push(charge);
    }
    let end = statement
        .period_end
        .unwrap_or_else(|| statement.generated_at.day());
    let covered = |day: Day| day <= end && statement.period_start.is_none_or(|start| start <= day);
    let dated = visits.into_iter().filter_map(|(visit, charges)| {
        let standing = charges.iter().filter(|charge| stands(charge));
        let day = standing.map(|charge| charge.service_date).min()?;
        covered(day).then_some(((day, visit), charges))
    });
    dated.collect()
}
