//! What was billed, to whom, and for what.

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Order,
    tables::{
        clinical::Encounter,
        financial::{Claim, ClaimLine, ClaimStatus},
    },
};
use openrunic_fhir::claim;
use serde_json::Value;

use crate::{
    parameter::Parameter,
    resource::{Parts, Records, Resource},
};

impl Resource for Claim {
    const KIND: &'static str = "Claim";
    const PROFILE: Option<&'static str> = None;
    const NEEDS: Permission = Permission::ClaimRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::status::<ClaimStatus>("Claim status."),
        Parameter::date("created", "When the claim was created.", "createdAt"),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("createdAt")];
    type Parts = Billed;

    fn write(&self, billed: &Billed) -> Result<Value, String> {
        let lines = billed.lines.iter().filter(|line| line.claim_id == self.id);
        let lines: Vec<ClaimLine> = lines.cloned().collect();
        let mut visits = billed.visits.iter();
        let visit = visits
            .find(|visit| visit.id == self.encounter_id && visit.patient_id == self.patient_id);
        Ok(claim(self, &lines, visit))
    }
}

/// What the claims on a page are about.
pub struct Billed {
    /// Every line of each of them.
    lines: Vec<ClaimLine>,
    /// The visits they are for, as far as they are within reach. For the others the practice bills in its
    /// own name.
    visits: Vec<Encounter>,
}

impl Parts<Claim> for Billed {
    async fn of(claims: &[Claim], records: &mut Records<'_>) -> Result<Self, Problem> {
        let visits = claims
            .iter()
            .map(|claim| (claim.encounter_id, claim.patient_id));
        Ok(Self {
            visits: records.about_the_same("id", visits, &[]).await?,
            lines: records.parts(claims, &[Order::Rising("sequence")]).await?,
        })
    }
}
