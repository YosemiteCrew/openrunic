//! Cartons are recalled, set aside, retired, or released again.
//!
//! It is the one thing that happens in a stockroom without anything being moved. The cartons stay where
//! they are, and nothing is taken from them any more.

use std::collections::HashSet;

use openrunic_api_core::{About, Body, Caller, Created, Method, Permission, Problem, Route, needs};
use openrunic_database::{
    Filter,
    tables::stock::{StockLot, StockLotStatus, StockLotStatusChange, StockPostingKind},
};
use openrunic_schema::{Broken, Day, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    fields::{maybe_trimmed, not_blank, refused, trimmed},
    path,
    postings::{Act, StockPostingAnswer, post},
    shelf::{AS_IT_HAPPENED, Ends, day},
};

/// What becomes of some cartons.
///
/// All of them come into one state, because that is what a notice says. To recall two and release a third
/// are different decisions, each with a reason of its own.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewStatusChange {
    /// Where they are.
    pub facility_id: Uuid,
    /// From which day on. It cannot be one that has not come yet.
    pub occurred_on: Day,
    /// Whatever else there is to say.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub note: Option<String>,
    /// The number of the notice, where there is one.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 120))]
    pub reference: Option<String>,
    /// What state they come into.
    pub status: StockLotStatus,
    /// Why. It is what somebody reads in half a year.
    #[serde(deserialize_with = "trimmed")]
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
    /// The cartons, each once.
    #[schemars(length(min = 1, max = 200))]
    pub lot_ids: Vec<Uuid>,
}

impl Rules for NewStatusChange {
    fn check(&self, broken: &mut Broken<'_>) {
        let texts = [
            ("note", self.note.as_ref()),
            ("reference", self.reference.as_ref()),
            ("reason", Some(&self.reason)),
        ];
        not_blank(broken, texts);
        let mut named = HashSet::new();
        let once = self.lot_ids.iter().all(|lot| named.insert(lot));
        broken.unless(once, "lotIds", "each lot may be named once");
    }
}

/// What became of the cartons.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusChangeAnswer {
    /// What was written down.
    pub posting: StockPostingAnswer,
    /// The cartons, in the order they were named.
    pub lots: Vec<LotChanged>,
}

/// A carton that came into another state, or into the same one once more: a second notice about it is
/// kept as well.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotChanged {
    /// The carton.
    pub lot_id: Uuid,
    /// The number printed on it.
    pub lot_number: String,
    /// What state it was in on that day.
    pub from: StockLotStatus,
    /// What state it came into.
    pub to: StockLotStatus,
    /// From which day on.
    pub effective_on: Day,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::POST,
        path::STATUS_CHANGES,
        needs(Permission::InventoryWrite, change),
        About {
            operation: "changeLotStatus",
            tag: "inventory",
            summary: "Recall, quarantine, retire, or release lots.",
            description: "The one posting that writes no movement: the cartons stay on the shelf and stop \
                being drawable, so the ledger is untouched and each lot gains a status-history entry. \
                `inventory.write` covers putting a hold on stock, because the person who notices the \
                problem should not have to fetch an administrator; releasing back to `AVAILABLE` \
                additionally requires `inventory.adjust`, because only that direction can reach a patient. \
                A change cannot be dated in the future, nor before a change already recorded against the \
                same lot.",
            answers: &[(201, "The posting, and what each lot moved from and to.")],
        },
    )
    .says(404, "No such facility, or no such stock lot.")
}

async fn change(
    caller: &mut Caller,
    Body(new): Body<NewStatusChange>,
) -> Result<Created<StatusChangeAnswer>, Problem> {
    // To set something aside keeps back what nobody has shown to be bad. To release it hands out what
    // somebody thought was. Only the second can reach a patient, so only that needs more.
    if new.status == StockLotStatus::Available {
        caller.needs(Permission::InventoryAdjust)?;
    }
    let actor = caller.user().await?;
    let these = Filter::default()
        .is("facilityId", new.facility_id)
        .is_one_of("id", &new.lot_ids);
    let mut held = caller.hold_all::<StockLot>(&these).await?;

    // The row of a carton says what state it is in now, and the list of cartons is narrowed by that. A
    // change for next week would be in the row from today on, and nobody comes back on the day.
    let today = day(caller, new.facility_id, None).await?;
    if new.occurred_on > today {
        return Err(refused(
            "A status change cannot be dated in the future.",
            "occurredOn",
            format!("later than {today} at that site"),
        ));
    }
    let mut named = Vec::new();
    for (place, id) in new.lot_ids.iter().enumerate() {
        let Some(at) = held.iter().position(|lot| lot.id == *id) else {
            return Err(missing(caller, &new, place).await?);
        };
        named.push(held.swap_remove(at));
    }

    let rows: Vec<&StockLot> = named.iter().map(|lot| &**lot).collect();
    let histories: Vec<StockLotStatusChange> = caller.parts(rows, &AS_IT_HAPPENED).await?;
    let mut states = Vec::new();
    let mut lots = Vec::new();
    for (place, lot) in named.into_iter().enumerate() {
        let last = histories.iter().rfind(|change| change.lot_id == lot.id);
        // The row takes the state of the last entry. One that is put in before it would leave the row
        // with a state the history does not have, and nothing can be taken out of the history again.
        if let Some(last) = last.filter(|last| last.effective_on > new.occurred_on) {
            return Err(refused(
                "That lot has a later status change already recorded.",
                format!("lotIds.{place}"),
                format!("not before {}", last.effective_on),
            ));
        }
        let entry = json!({
            "status": new.status, "effectiveOn": new.occurred_on, "reason": new.reason, "actorId": actor,
            "lotSeq": last.map_or(0, |last| last.lot_seq) + 1,
        });
        // No entry is later than that day, so the last one says what state it was in then.
        let from = last.map_or(lot.status, |last| last.status);
        let lot = caller.update(lot, &json!({ "status": new.status })).await?;
        states.extend(
            caller
                .insert_parts::<_, StockLotStatusChange>(&lot, [entry])
                .await?,
        );
        lots.push(LotChanged {
            lot_id: lot.id,
            lot_number: lot.lot_number,
            from,
            to: new.status,
            effective_on: new.occurred_on,
        });
    }

    let act = Act {
        reference: new.reference,
        note: new.note,
        ..Act::new(
            StockPostingKind::StatusChange,
            new.facility_id,
            new.occurred_on,
            actor,
        )
    };
    let posting = caller.insert(&act).await?;
    let posting = post(caller, posting, Vec::new(), &mut Ends::default(), &states).await?;
    Ok(Created::without_address(StatusChangeAnswer {
        posting,
        lots,
    }))
}

/// Why a carton is not among those of the site: there is none, or it is at another one. Whoever goes
/// through a notice with eleven numbers is told which of them it is.
async fn missing(
    caller: &mut Caller,
    new: &NewStatusChange,
    place: usize,
) -> Result<Problem, Problem> {
    let id = new.lot_ids.get(place).copied().unwrap_or_default();
    let elsewhere = Filter::default().is("id", id);
    let elsewhere = caller.first::<StockLot>(&elsewhere, &[]).await?;
    Ok(if elsewhere.is_some() {
        refused(
            "That lot is held at another site.",
            format!("lotIds.{place}"),
            "not at this facility",
        )
    } else {
        Problem::not_found("No such stock lot.")
    })
}
