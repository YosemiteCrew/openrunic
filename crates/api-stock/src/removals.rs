//! What leaves the shelf: handed to a patient, given to one here, or thrown away.

use openrunic_api_core::{About, Body, Caller, Created, Method, Permission, Problem, Route, needs};
use openrunic_database::tables::{
    clinical::{Encounter, Immunization, MedicationRequest},
    practice::{User, UserStatus},
    stock::{StockItem, StockPostingKind},
};
use openrunic_inventory::{
    Allocation, Course as WholeCourse, Dispensed, Movement, MovementKind, Quantity, Removal,
    RemovalKind, Request,
};
use openrunic_schema::{Broken, Day, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    fields::{MOST, figure, kept_exactly, maybe_trimmed, not_blank, quantity, refused, trimmed},
    path,
    postings::{Act, StockPostingAnswer, post},
    shelf::Stock,
};

/// How much leaves the shelf, and what for. It is said in one of two ways, and never in both: one tablet
/// twice a day for ten days and twenty tablets are the same, and whoever sends both does not know which
/// of them they mean.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(untagged, expecting = "expected either a course or a quantity")]
pub enum Leaving<T> {
    /// A course, which is multiplied out here. Taking the dose for the whole of it is the mistake that
    /// this is there to prevent.
    Course {
        /// What for.
        #[serde(flatten)]
        what: T,
        /// The course.
        course: Course,
    },
    /// So many units altogether.
    Quantity {
        /// What for.
        #[serde(flatten)]
        what: T,
        /// How many units.
        #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
        quantity: f64,
    },
}

/// Something to hand to a patient.
pub type NewDispense = Leaving<Dispense>;

/// A dose to give from stock.
pub type NewAdministration = Leaving<Administration>;

/// How a medicine is taken.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    /// How many units each time: the one in "one tablet".
    #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
    pub per_dose: f64,
    /// How often a day: the "twice".
    #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
    pub doses_per_day: f64,
    /// For how many days: the "ten".
    #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
    pub days: f64,
}

/// To whom something is handed, and why.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dispense {
    /// Where.
    pub facility_id: Uuid,
    /// On which day.
    pub occurred_on: Day,
    /// Whatever else there is to say.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub note: Option<String>,
    /// Whether it may come out of more than one carton. It has to be said, because it does not follow from
    /// the unit: millilitres may when a bottle is filled, and may not within one injection.
    pub divisible: bool,
    /// What.
    pub item_id: Uuid,
    /// To whom. Stock that left with nobody's name on it is what a theft looks like.
    pub patient_id: Uuid,
    /// Against this prescription, which then has one more fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prescription_id: Option<Uuid>,
    /// At this visit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
}

/// To whom a dose is given, and why.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Administration {
    /// Where.
    pub facility_id: Uuid,
    /// On which day.
    pub occurred_on: Day,
    /// Whatever else there is to say.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub note: Option<String>,
    /// Whether it may come out of more than one carton.
    pub divisible: bool,
    /// What.
    pub item_id: Uuid,
    /// To whom.
    pub patient_id: Uuid,
    /// At this visit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// The immunisation it was for, when that is recorded already. This does not record one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub immunization_id: Option<Uuid>,
}

impl<T: Rules> Rules for Leaving<T> {
    fn check(&self, broken: &mut Broken<'_>) {
        match self {
            Self::Course { what, course } => {
                what.check(broken);
                kept_exactly(broken, "course.perDose", course.per_dose);
                kept_exactly(broken, "course.dosesPerDay", course.doses_per_day);
                kept_exactly(broken, "course.days", course.days);
            }
            Self::Quantity { what, quantity } => {
                what.check(broken);
                kept_exactly(broken, "quantity", *quantity);
            }
        }
    }
}

impl Rules for Dispense {
    fn check(&self, broken: &mut Broken<'_>) {
        not_blank(broken, [("note", self.note.as_ref())]);
    }
}

impl Rules for Administration {
    fn check(&self, broken: &mut Broken<'_>) {
        not_blank(broken, [("note", self.note.as_ref())]);
    }
}

/// A dose that was given, and the cartons it came out of.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdministrationAnswer {
    /// What was written down.
    pub posting: StockPostingAnswer,
    /// The cartons. Whoever records the immunisation takes the number from here instead of typing it off
    /// the box: one that is typed wrong is the one a recall does not find.
    pub lots: Vec<LotDrawn>,
}

/// A carton something was taken from.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotDrawn {
    /// The carton.
    pub lot_id: Uuid,
    /// The number printed on it.
    pub lot_number: String,
    /// The last day it may be used, as printed on it.
    pub expires_on: Option<Day>,
    /// How much was taken from it.
    pub quantity: f64,
}

/// Something to throw away.
///
/// It names the carton, unlike everything else that leaves. Whoever throws away the rest of a vial has it
/// in their hand, and a carton that is chosen here would be a sealed one, with the open one still full in
/// the books.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewWastage {
    /// Where.
    pub facility_id: Uuid,
    /// On which day.
    pub occurred_on: Day,
    /// Whatever else there is to say.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub note: Option<String>,
    /// From this carton.
    pub lot_id: Uuid,
    /// How many units.
    #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
    pub quantity: f64,
    /// Why.
    #[serde(deserialize_with = "trimmed")]
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
    /// The patient it was drawn up for, when it was for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// Who watched, which has to be somebody else. A controlled substance is not destroyed without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub witnessed_by_id: Option<Uuid>,
}

impl Rules for NewWastage {
    fn check(&self, broken: &mut Broken<'_>) {
        kept_exactly(broken, "quantity", self.quantity);
        let texts = [("note", self.note.as_ref()), ("reason", Some(&self.reason))];
        not_blank(broken, texts);
    }
}

pub(crate) fn routes() -> Vec<Route> {
    let posting = "The posting, with every ledger line it wrote.";
    let nothing_written = "The shelf cannot supply that, and nothing was written.";
    let dispense = Route::new(
        Method::POST,
        path::DISPENSES,
        needs(Permission::InventoryWrite, dispense),
        About {
            operation: "dispenseStock",
            tag: "inventory",
            summary: "Dispense against a prescription.",
            description: "Give `course` or `quantity`, never both: \"one tablet twice daily for ten \
                days\" removes twenty, and deducting the dose instead is the quiet, cumulative error this \
                aggregate is shaped around. `divisible` has no default, because millilitres are divisible \
                when filling a bottle and indivisible within one injection. A shortfall writes nothing \
                and answers 409.",
            answers: &[],
        },
    );
    let administer = Route::new(
        Method::POST,
        path::ADMINISTRATIONS,
        needs(Permission::InventoryWrite, administer),
        About {
            operation: "administerStock",
            tag: "inventory",
            summary: "Record a dose given from stock.",
            description: "Does not create the `Immunization` record: that aggregate owns it, and writing \
                two aggregates in one request is how half of each ends up written. It answers with the \
                lots drawn from, because `Immunization.lotNumber` and `expirationDate` are free strings a \
                nurse would otherwise retype off the carton.",
            answers: &[(201, "The posting, and the cartons the dose came out of.")],
        },
    );
    let waste = Route::new(
        Method::POST,
        path::WASTAGES,
        needs(Permission::InventoryWrite, waste),
        About {
            operation: "wasteStock",
            tag: "inventory",
            summary: "Discard what was drawn and not used.",
            description: "Names a lot rather than an item and does no allocation: you discard the vial you \
                drew from, and letting the system choose one would file the waste against a sealed box. \
                `reason` is required by the package for a WASTE and is named here so the client hears it \
                first. A controlled substance needs a witness who resolves to somebody in this \
                organisation, and who is not the person posting it.",
            answers: &[],
        },
    );
    let no_such = "No such row in this organisation.";
    vec![
        dispense
            .says(201, posting)
            .says(400, "The encounter does not belong to that patient.")
            .says(404, no_such)
            .says(409, nothing_written),
        administer
            .says(400, "The encounter does not belong to that patient.")
            .says(404, no_such)
            .says(409, nothing_written),
        waste
            .says(201, posting)
            .says(404, no_such)
            .says(409, "The lot did not hold that much on the day named."),
    ]
}

/// How much is wanted, before anybody looks at the shelf.
#[derive(Clone, Copy)]
enum Wanted {
    Course(Course),
    Units(f64),
}

impl<T> Leaving<T> {
    fn parts(self) -> (T, Wanted) {
        match self {
            Self::Course { what, course } => (what, Wanted::Course(course)),
            Self::Quantity { what, quantity } => (what, Wanted::Units(quantity)),
        }
    }
}

impl Wanted {
    /// All of it. A course is multiplied out, once and nowhere else.
    fn total(self) -> Result<Dispensed, Problem> {
        match self {
            Self::Units(units) => {
                let units = quantity("quantity", units)?;
                Ok(Dispensed::exactly_this_many_stock_units(units))
            }
            Self::Course(course) => {
                let course = WholeCourse {
                    per_dose: quantity("course.perDose", course.per_dose)?,
                    doses_per_day: quantity("course.dosesPerDay", course.doses_per_day)?,
                    days: quantity("course.days", course.days)?,
                };
                course.total().map_err(|error| {
                    let detail = "The dispensed quantity is not usable.";
                    refused(detail, "course", error.to_string())
                })
            }
        }
    }
}

async fn dispense(
    caller: &mut Caller,
    Body(new): Body<NewDispense>,
) -> Result<Created<StockPostingAnswer>, Problem> {
    let (new, wanted) = new.parts();
    let actor = caller.user().await?;
    let mut stock = Stock::held_at(caller, new.facility_id, new.item_id).await?;
    belongs_to(caller, new.encounter_id, new.patient_id).await?;
    if let Some(id) = new.prescription_id {
        let prescription = caller.read::<MedicationRequest>(id).await?;
        if prescription.patient_id != new.patient_id {
            return Err(refused(
                "That prescription belongs to a different patient.",
                "prescriptionId",
                "the prescription names another patient",
            ));
        }
    }

    let act = Act {
        patient_id: Some(new.patient_id),
        encounter_id: new.encounter_id,
        prescription_id: new.prescription_id,
        note: new.note,
        ..Act::new(
            StockPostingKind::Dispense,
            new.facility_id,
            new.occurred_on,
            actor,
        )
    };
    // It is undone when there is too little. Whoever named a patient the practice does not have is told
    // so here, before they are told how much there is.
    let posting = caller.insert(&act).await?;

    let request = Request {
        item_id: new.item_id,
        quantity: wanted.total()?,
        as_of: *new.occurred_on,
        divisible: new.divisible,
    };
    let taken = take(&stock, &request)?;
    let taken = taken.movements(&by(RemovalKind::Dispense, &request, actor), Uuid::now_v7);
    let posting = post(caller, posting, taken, &mut stock.ends, &[]).await?;
    Ok(Created::without_address(posting))
}

async fn administer(
    caller: &mut Caller,
    Body(new): Body<NewAdministration>,
) -> Result<Created<AdministrationAnswer>, Problem> {
    let (new, wanted) = new.parts();
    let actor = caller.user().await?;
    let mut stock = Stock::held_at(caller, new.facility_id, new.item_id).await?;
    belongs_to(caller, new.encounter_id, new.patient_id).await?;
    if let Some(id) = new.immunization_id {
        let immunisation = caller.read::<Immunization>(id).await?;
        if immunisation.patient_id != new.patient_id {
            return Err(refused(
                "That immunisation belongs to a different patient.",
                "immunizationId",
                "the immunisation names another patient",
            ));
        }
    }

    let act = Act {
        patient_id: Some(new.patient_id),
        encounter_id: new.encounter_id,
        immunization_id: new.immunization_id,
        note: new.note,
        ..Act::new(
            StockPostingKind::Administration,
            new.facility_id,
            new.occurred_on,
            actor,
        )
    };
    let posting = caller.insert(&act).await?;

    let request = Request {
        item_id: new.item_id,
        quantity: wanted.total()?,
        as_of: *new.occurred_on,
        divisible: new.divisible,
    };
    let allocation = take(&stock, &request)?;
    let mut lots = Vec::new();
    for lot in stock.shelf.lots() {
        if let Some(line) = allocation.lines().iter().find(|line| line.lot_id == lot.id) {
            lots.push(LotDrawn {
                lot_id: lot.id,
                lot_number: lot.lot_number.clone(),
                expires_on: lot.expires_on.map(Day::from),
                quantity: figure(line.quantity)?,
            });
        }
    }
    let taken = allocation.movements(&by(RemovalKind::Administer, &request, actor), Uuid::now_v7);
    let posting = post(caller, posting, taken, &mut stock.ends, &[]).await?;
    Ok(Created::without_address(AdministrationAnswer {
        posting,
        lots,
    }))
}

/// Refuses a visit of somebody else. What left the shelf would then be in two charts that disagree, and
/// nobody could tell later which of them is right.
async fn belongs_to(
    caller: &mut Caller,
    encounter: Option<Uuid>,
    patient: Uuid,
) -> Result<(), Problem> {
    let Some(encounter) = encounter else {
        return Ok(());
    };
    if caller.read::<Encounter>(encounter).await?.patient_id == patient {
        return Ok(());
    }
    let problem = Problem::malformed("The encounter does not belong to that patient.");
    Err(problem.at("encounterId", "belongs to another patient"))
}

/// Finds the cartons to take it from, or refuses.
///
/// Part of it is never taken. At a counter that is an ordinary thing to do, with somebody there who is
/// told that ten more are owed. Here it would be a delivery that is short without anybody's knowing. So
/// whoever asked gets the numbers and decides.
fn take(stock: &Stock, request: &Request) -> Result<Allocation, Problem> {
    let allocation = stock.shelf.allocate(&stock.ledger, request);
    let (requested, allocated) = (allocation.requested(), allocation.allocated());
    if allocation.blocked_by_indivisibility() {
        // It has a sentence of its own because of whoever stands in front of a full fridge and is told
        // that there is nothing.
        return Err(Problem::conflict(format!(
            "There is enough stock in total, but no single lot holds {requested} and the request was \
             marked indivisible."
        )));
    }
    if allocation.shortfall() > Quantity::ZERO {
        return Err(Problem::conflict(format!(
            "Only {allocated} of {requested} could be allocated from the lots on the shelf."
        )));
    }
    // Three small factors can come to nothing. An entry in a chart that took nothing off the shelf would
    // read to everybody as something that was handed out.
    if allocated == Quantity::ZERO {
        return Err(refused(
            "The dispensed quantity rounds to nothing on the stock grid.",
            "quantity",
            "must be at least one six-decimal stock unit",
        ));
    }
    Ok(allocation)
}

/// Who took it, and when.
fn by(kind: RemovalKind, request: &Request, actor_id: Uuid) -> Removal {
    Removal {
        kind,
        occurred_on: request.as_of,
        actor_id,
        reason: None,
    }
}

async fn waste(
    caller: &mut Caller,
    Body(new): Body<NewWastage>,
) -> Result<Created<StockPostingAnswer>, Problem> {
    let actor = caller.user().await?;
    let mut stock = Stock::held(caller, new.facility_id, &[new.lot_id]).await?;
    let act = Act {
        patient_id: new.patient_id,
        witnessed_by_id: new.witnessed_by_id,
        note: new.note,
        ..Act::new(
            StockPostingKind::Wastage,
            new.facility_id,
            new.occurred_on,
            actor,
        )
    };
    let posting = caller.insert(&act).await?;

    // One at another site is not there either. Nobody here can have it in their hand.
    let lot = stock.lot(new.lot_id);
    let lot = lot.ok_or_else(|| Problem::not_found("No such stock lot."))?;
    let item = caller.read::<StockItem>(lot.item_id).await?;
    watched(caller, &item, new.witnessed_by_id, actor).await?;
    let quantity = quantity("quantity", new.quantity)?;
    let held = stock.ledger.lot_balance(lot.id, *new.occurred_on);
    if quantity > held.available() {
        let (number, day) = (&lot.lot_number, new.occurred_on);
        return Err(Problem::conflict(format!(
            "Lot {number} held {held} on {day}, so {quantity} cannot be wasted from it."
        )));
    }

    let line = Movement {
        id: Uuid::now_v7(),
        lot_id: lot.id,
        item_id: lot.item_id,
        kind: MovementKind::Waste,
        quantity,
        occurred_on: *new.occurred_on,
        actor_id: actor,
        corrects_movement_id: None,
        reason: Some(new.reason),
    };
    let posting = post(caller, posting, vec![line], &mut stock.ends, &[]).await?;
    Ok(Created::without_address(posting))
}

/// Refuses to destroy a controlled substance unless a second person watched.
///
/// A name of nobody is worse than none, because it looks as if there had been somebody. And so is one's
/// own.
async fn watched(
    caller: &mut Caller,
    item: &StockItem,
    witness: Option<Uuid>,
    actor: Uuid,
) -> Result<(), Problem> {
    let Some(witness) = witness else {
        if item.controlled {
            return Err(refused(
                "Destroying a controlled substance needs a witness.",
                "witnessedById",
                format!("{} is a controlled substance", item.sku),
            ));
        }
        return Ok(());
    };
    if witness == actor {
        return Err(refused(
            "The witness has to be a second person.",
            "witnessedById",
            "names the person who is posting this",
        ));
    }
    let known = caller.find::<User>(witness).await?;
    let known = known.ok_or_else(|| Problem::not_found("No such witness."))?;
    // Somebody who has left was not there, and somebody who was only invited has never been.
    if known.status == UserStatus::Active {
        return Ok(());
    }
    Err(refused(
        "The witness has to be somebody who works here.",
        "witnessedById",
        "names an account that is not active",
    ))
}
