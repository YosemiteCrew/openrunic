//! The shelf is counted, and the ledger is told what was found.

use std::collections::HashSet;

use openrunic_api_core::{About, Body, Caller, Created, Method, Permission, Problem, Route, needs};
use openrunic_database::tables::stock::StockPostingKind;
use openrunic_inventory::{Movement, Quantity, count_variance};
use openrunic_schema::{Broken, Day, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    fields::{figure, maybe_trimmed, not_blank, refused, trimmed},
    path,
    postings::{Act, StockPostingAnswer, post},
    shelf::Stock,
};

/// A count of the shelf.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCount {
    /// Where it was counted.
    pub facility_id: Uuid,
    /// The day it was counted.
    pub occurred_on: Day,
    /// Whatever else there is to say.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub note: Option<String>,
    /// The number of the sheet.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 120))]
    pub reference: Option<String>,
    /// Why it was counted. A ledger that moved for a reason nobody wrote down is what an auditor asks
    /// about.
    #[serde(deserialize_with = "trimmed")]
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
    /// What was found, each carton once.
    #[schemars(length(min = 1, max = 200))]
    pub lines: Vec<CountLine>,
}

/// How much was in one carton.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountLine {
    /// The carton.
    pub lot_id: Uuid,
    /// How much was in it. Nothing is an answer like any other.
    #[schemars(range(min = 0))]
    pub counted: f64,
}

impl Rules for NewCount {
    fn check(&self, broken: &mut Broken<'_>) {
        let texts = [
            ("note", self.note.as_ref()),
            ("reference", self.reference.as_ref()),
            ("reason", Some(&self.reason)),
        ];
        not_blank(broken, texts);
        // Two figures for one carton are not two counts but a disagreement about what is there, and to
        // take one of them would decide it without a word. To take both would close the same gap twice.
        let mut counted = HashSet::new();
        let once = self.lines.iter().all(|line| counted.insert(line.lot_id));
        broken.unless(once, "lines", "each lot may be counted once");
    }
}

/// What a count found.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountAnswer {
    /// What was written down. It has no lines when everything was right, and is there all the same.
    pub posting: StockPostingAnswer,
    /// The cartons that held something else than they should have.
    pub variances: Vec<Variance>,
    /// The cartons that were right. To show that is most of what a count is for.
    pub agreed: Vec<Agreement>,
}

/// A carton that held something else than it should have.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Variance {
    /// The carton.
    pub lot_id: Uuid,
    /// How much was in it.
    pub counted: f64,
    /// How much should have been in it, as the ledger has it.
    pub expected: f64,
    /// Whether that is too much or too little.
    pub kind: VarianceKind,
    /// By how much.
    pub quantity: f64,
}

/// Which way a count and the ledger differ. They are two kinds and not one with a sign: something that
/// turns up was booked wrongly, and something that is missing may have to be reported.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VarianceKind {
    /// There is more than there should be.
    CountSurplus,
    /// There is less.
    CountShortfall,
}

/// A carton that held what it should have.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agreement {
    /// The carton.
    pub lot_id: Uuid,
    /// How much was in it.
    pub counted: f64,
    /// How much should have been in it.
    pub expected: f64,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::POST,
        path::COUNTS,
        // Whoever hands things out is not the one who may explain away what is missing.
        needs(Permission::InventoryAdjust, count),
        About {
            operation: "countStock",
            tag: "inventory",
            summary: "Reconcile a physical count against the ledger.",
            description: "`inventory.adjust`, not `inventory.write`: what makes a stock ledger defensible \
                is that the person who dispenses is not the person who reconciles the difference away. A \
                line that agrees writes no movement and is still reported, because proving the shelf was \
                right is most of what a count is for.",
            answers: &[(
                201,
                "The posting, the variances it wrote, and the lines that agreed.",
            )],
        },
    )
    .says(404, "No such stock lot.")
}

async fn count(
    caller: &mut Caller,
    Body(new): Body<NewCount>,
) -> Result<Created<CountAnswer>, Problem> {
    let actor = caller.user().await?;
    let lots: Vec<Uuid> = new.lines.iter().map(|line| line.lot_id).collect();
    let mut stock = Stock::held(caller, new.facility_id, &lots).await?;

    let mut movements = Vec::new();
    let mut variances = Vec::new();
    let mut agreed = Vec::new();
    for (place, &CountLine { lot_id, counted }) in new.lines.iter().enumerate() {
        let lot = stock.lot(lot_id);
        let lot = lot.ok_or_else(|| Problem::not_found("No such stock lot."))?;
        let balance = stock.ledger.lot_balance(lot_id, *new.occurred_on);
        let expected = figure(balance)?;
        let found = Quantity::nearest(counted).map_err(|error| {
            refused(
                "That count cannot be compared with the ledger.",
                format!("lines.{place}.counted"),
                error.to_string(),
            )
        })?;
        let Some(variance) = count_variance(found, balance) else {
            agreed.push(Agreement {
                lot_id,
                counted,
                expected,
            });
            continue;
        };
        variances.push(Variance {
            lot_id,
            counted,
            expected,
            kind: if variance.kind.is_inbound() {
                VarianceKind::CountSurplus
            } else {
                VarianceKind::CountShortfall
            },
            quantity: figure(variance.quantity)?,
        });
        // Both figures go into the reason, so that the line says what was found and not only what
        // changed. No count is below zero, so all that is left out here is the sign in front of a zero.
        let (reason, counted) = (&new.reason, counted.abs());
        movements.push(Movement {
            id: Uuid::now_v7(),
            lot_id,
            item_id: lot.item_id,
            kind: variance.kind,
            quantity: variance.quantity,
            occurred_on: *new.occurred_on,
            actor_id: actor,
            corrects_movement_id: None,
            reason: Some(format!("{reason} (counted {counted}, expected {balance})")),
        });
    }

    let act = Act {
        reference: new.reference,
        note: new.note,
        ..Act::new(
            StockPostingKind::Count,
            new.facility_id,
            new.occurred_on,
            actor,
        )
    };
    let posting = caller.insert(&act).await?;
    let posting = post(caller, posting, movements, &mut stock.ends, &[]).await?;
    Ok(Created::without_address(CountAnswer {
        posting,
        variances,
        agreed,
    }))
}
