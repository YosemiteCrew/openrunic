//! What a statement is made of: visit by visit what was charged, what insurers have paid of it, and what
//! the patient still owes.
//!
//! These lines are not kept. They are worked out from the charges, the claims and the payments whenever
//! somebody asks, so what the patient paid a moment ago is in them. What an insurer paid for a claim is in
//! them once the claim says so. What a statement keeps is what it asked for: see `lines/balance.rs`.

mod balance;

use std::{
    collections::{BTreeMap, BTreeSet},
    iter::successors,
};

use openrunic_api_core::{
    About, Caller, Id, Json, Method, Page, Permission, Problem, Route, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        clinical::{Encounter, EncounterStatus},
        financial::{
            Asked, ChargeItem, ChargeItemStatus, Claim, ClaimLine, ClaimStatus, Payment,
            PaymentAllocation, PaymentSource, PaymentStatus, Statement,
        },
    },
};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

use balance::asked_for;
pub(crate) use balance::{Owed, told, told_again};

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
    /// How much of what is open the statement asks for. The rest has come in since. A payment for several
    /// visits pays this for each of them before anything else, so that whoever pays what a statement says
    /// has settled it.
    pub asked_for_cents: i64,
    /// What a payment for this visit is applied to, one after the other. First comes what the statement
    /// asks for, and then what has come in since.
    /// Something that costs more by now can be there twice. Together it comes to what is still open, and
    /// there is none when nothing is.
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
                what insurers paid, and what the patient still owes. A visit that its balance asked for \
                stays among them when it begins on another day by now. Computed on read, so what the \
                patient paid counts as soon as the payment is posted, if it is in the currency of the \
                statement. What an insurer decided counts once its claim says so. Visits at a site \
                without a grant are not among the lines, and neither are visits that were CANCELLED \
                or ENTERED_IN_ERROR.",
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
    let asked = asked_for(caller, &statement).await?;
    let scope = Scope::from(&statement).and(&asked);
    let charges = caller.all(&scope.charges(), &BY_DAY).await?;
    let ledger = Ledger::of(caller, &scope, charges, Moment::Now).await?;
    Ok(Json(Page::whole(ledger.lines(&asked), 500)))
}

const BY_DAY: [Order; 2] = [Order::Rising("serviceDate"), Order::Rising("id")];

/// What a statement is about: the visits of a patient in a period, and money in one currency.
pub(crate) struct Scope {
    patient: Uuid,
    /// The first day, or none when it is about everything until the last one.
    from: Option<Day>,
    until: Day,
    /// The visits that it asked for already. The first day of a visit can move, such as with a charge that comes in late. A
    /// visit is none the less on the statement for that.
    asked_for: BTreeSet<Uuid>,
    currency: String,
}

impl Scope {
    /// One that names no last day is about everything until it was generated.
    pub(crate) fn new(
        patient: Uuid,
        (from, until): (Option<Day>, Option<Day>),
        generated_at: Instant,
        currency: &str,
    ) -> Self {
        Self {
            patient,
            from,
            until: until.unwrap_or_else(|| generated_at.day()),
            asked_for: BTreeSet::new(),
            currency: currency.to_owned(),
        }
    }

    /// The same, and the visits that were asked for here.
    fn and(mut self, asked: &Asked) -> Self {
        self.asked_for.extend(asked.visits.keys());
        self
    }

    /// What was charged to the patient. Nobody owes anything for a visit that did not take place, whatever was charged for
    /// it before that was known.
    fn charges(&self) -> Filter {
        let took_place = Filter::default().is_one_of("status", EncounterStatus::BILLABLE);
        Filter::default()
            .is("patientId", self.patient)
            .whose::<Encounter>("encounterId", took_place)
    }

    /// The visits in the period, and those that were asked for. One of several days belongs to the period in which it began,
    /// so no two statements ask for the same money. One of which every charge was voided is no longer there.
    fn visits(&self, charges: Vec<ChargeItem>) -> BTreeMap<(Day, Uuid), Vec<ChargeItem>> {
        let mut visits: BTreeMap<Uuid, Vec<ChargeItem>> = BTreeMap::new();
        for charge in charges {
            visits.entry(charge.encounter_id).or_default().push(charge);
        }
        let covers = |day: Day| day <= self.until && self.from.is_none_or(|from| from <= day);
        let dated = visits.into_iter().filter_map(|(visit, charges)| {
            let standing = charges.iter().filter(|charge| stands(charge));
            let day = standing.map(|charge| charge.service_date).min()?;
            let is_on_it = covers(day) || self.asked_for.contains(&visit);
            is_on_it.then_some(((day, visit), charges))
        });
        dated.collect()
    }
}

impl From<&Statement> for Scope {
    fn from(statement: &Statement) -> Self {
        let period = (statement.period_start, statement.period_end);
        let generated_at = statement.generated_at;
        let scope = Self::new(
            statement.patient_id,
            period,
            generated_at,
            &statement.currency,
        );
        match statement.asked_for() {
            Some(asked) => scope.and(asked),
            None => scope,
        }
    }
}

/// Which payments count.
#[derive(Clone, Copy)]
enum Moment {
    /// Those that are posted now. One that was taken back is not, and one that is pending may still fail.
    Now,
    /// Those that were posted by then, also when they were taken back since. A payment says when somebody has changed it
    /// last, and nothing else says when it was taken back: release 0.5.0 wrote down no counterpart.
    Then(Instant),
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
    /// The ledger of a statement about this, from these charges.
    async fn of(
        caller: &mut Caller,
        scope: &Scope,
        charges: Vec<ChargeItem>,
        paid: Moment,
    ) -> Result<Self, Problem> {
        let theirs = Filter::default().is("patientId", scope.patient);
        let visits = scope.visits(charges);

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
            // Five euros are not five dollars, and the three letters may be written in capitals or not.
            let these = Filter::default()
                .is_one_of("source", sources)
                .starts_with("currency", &scope.currency);
            let towards = match paid {
                Moment::Now => {
                    let posted = these.is("status", PaymentStatus::Posted);
                    towards.clone().whose::<Payment>("paymentId", posted)
                }
                Moment::Then(then) => {
                    let still_there = Filter::default().is("status", PaymentStatus::Posted);
                    let changed_since =
                        Filter::default().within("updatedAt", Some(then), None::<Instant>);
                    let posted = these
                        .within("postedAt", None::<Instant>, Some(then))
                        .either([still_there, changed_since]);
                    let entered = towards
                        .clone()
                        .within("createdAt", None::<Instant>, Some(then));
                    entered.whose::<Payment>("paymentId", posted)
                }
            };
            for allocation in caller.all(&towards, &[]).await? {
                ledger.book(payer, allocation);
            }
        }
        Ok(ledger)
    }

    /// Puts an allocation where its visit is. It may name a claim, a line of one, a charge, or all of
    /// them, and is counted once.
    fn book(&mut self, mut payer: Payer, mut allocation: PaymentAllocation) {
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
        // An insurer pays for a claim. When that is void it gets the money back, and has paid nothing for the charge.
        if payer == Payer::Insurer && claim.is_some() {
            allocation.charge_item_id = None;
        }
        // What is taken off a price is no money of the patient, also when it came with some.
        if payer == Payer::Patient && allocation.adjustment_group_code.is_some() {
            payer = Payer::Practice;
        }
        if let Some(visit) = visit {
            let visit = self.applied.entry(visit).or_default();
            visit.push((payer, allocation));
        }
    }

    /// What was applied to this visit.
    fn applied_to(&self, visit: Uuid) -> impl Iterator<Item = &(Payer, PaymentAllocation)> {
        self.applied.get(&visit).into_iter().flatten()
    }

    /// The lines of a statement that asked for this.
    fn lines(&self, asked: &Asked) -> Vec<StatementLineAnswer> {
        let visits = self.visits.iter().map(|((day, visit), charges)| {
            let (mut line, shares) = self.line(*day, *visit, charges);
            self.open(asked, &mut line, charges, &shares);
            line
        });
        visits.collect()
    }

    /// The line of a visit without what is open on it and asked for, and what the visit is made of.
    fn line(
        &self,
        day: Day,
        visit: Uuid,
        charges: &[ChargeItem],
    ) -> (StatementLineAnswer, Vec<Share>) {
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
            asked_for_cents: 0,
            open: Vec::new(),
        };
        let mut shares = self.shares(&claims, &charges);
        for (payer, allocation) in self.applied_to(visit) {
            let amount = i64::from(allocation.amount_cents);
            // What the patient paid for something that is gone has paid for the rest of the visit.
            // Everything else is gone with it.
            if *payer == Payer::Patient {
                line.patient_paid_cents += amount;
                continue;
            }
            let named = self.place(allocation.claim_id, allocation.charge_item_id, &shares);
            let Some(share) = named.and_then(|place| shares.get_mut(place)) else {
                continue;
            };
            let pays = allocation.adjustment_group_code.is_none();
            match (payer, share.of) {
                // The claim says it already.
                (Payer::Insurer, Part::Claim(_)) => {}
                (Payer::Insurer, Part::Charge(_)) if pays => {
                    share.less += amount;
                    line.insurance_paid_cents += amount;
                }
                _ => {
                    share.less += amount;
                    line.adjusted_cents += amount;
                }
            }
        }
        for share in &mut shares {
            // More can be taken off a price than there is of it. That is no money of the patient.
            share.asked = (share.price - share.less).max(0);
            line.patient_share_cents += share.asked;
        }
        line.outstanding_cents = line.patient_share_cents - line.patient_paid_cents;
        (line, shares)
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
            .map(|charge| (Part::Charge(charge.id), Some(charge.total_price_cents)));
        let shares = decided.chain(alone).map(|(of, price)| Share {
            of,
            waits: price.is_none(),
            price: price.unwrap_or_default().into(),
            less: 0,
            asked: 0,
        });
        shares.collect()
    }

    /// Which of these a claim or a charge is now. It is none when it is gone.
    fn place(&self, claim: Option<Uuid>, charge: Option<Uuid>, shares: &[Share]) -> Option<usize> {
        let with_it = charge.and_then(|charge| self.claim_with(charge));
        let last = |claim| Part::Claim(self.last_after(claim));
        let named = [claim.map(last), with_it.map(last), charge.map(Part::Charge)];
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

/// How much of a claim is for the patient, once the insurer has decided. While it goes out once more it keeps the
/// figures of the last decision, and they do not count until there is a new one.
const fn for_patient(claim: &Claim) -> Option<i32> {
    match claim.status {
        ClaimStatus::Paid | ClaimStatus::Partial | ClaimStatus::Denied => {
            Some(claim.patient_responsibility_cents)
        }
        _ => None,
    }
}

fn stands(charge: &ChargeItem) -> bool {
    charge.status != ChargeItemStatus::Voided
}

fn sum<T>(rows: &[T], cents: impl Fn(&T) -> i32) -> i64 {
    rows.iter().map(|row| i64::from(cents(row))).sum()
}

/// What the patient is asked for one thing.
struct Share {
    of: Part,
    /// Whether an insurer still has to decide about it. Nothing is asked for it until then.
    waits: bool,
    price: i64,
    /// What was taken off that.
    less: i64,
    /// What is left of it.
    asked: i64,
}

/// What the patient owes something for.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Claim(Uuid),
    Charge(Uuid),
}

impl Part {
    const fn id(self) -> Uuid {
        match self {
            Self::Claim(id) | Self::Charge(id) => id,
        }
    }

    /// The claim or the charge that a payment for it names.
    const fn names(self) -> (Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Claim(id) => (Some(id), None),
            Self::Charge(id) => (None, Some(id)),
        }
    }
}
