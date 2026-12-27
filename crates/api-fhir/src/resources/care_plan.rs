//! What is planned for a patient.

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Filter, Order,
    tables::care::{CarePlan, CarePlanStatus, Goal},
};
use openrunic_fhir::{care_plan, system};
use serde_json::Value;

use crate::{
    parameter::{Kind, Parameter},
    resource::{Parts, Records, Resource},
};

impl Resource for CarePlan {
    const KIND: &'static str = "CarePlan";
    const PROFILE: Option<&'static str> = Some("us-core-careplan");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::by(
            "category",
            Kind::Token,
            "The kind of plan. This server serves only assess-plan.",
            category,
        ),
        Parameter::status::<CarePlanStatus>("The state of the plan."),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("createdAt")];
    type Parts = Goals;

    fn write(&self, Goals(goals): &Goals) -> Result<Value, String> {
        let own =
            |goal: &&Goal| goal.care_plan_id == Some(self.id) && goal.patient_id == self.patient_id;
        let goals: Vec<Goal> = goals.iter().filter(own).cloned().collect();
        Ok(care_plan(self, &goals))
    }
}

/// Every plan here is an assessment and what follows from it. So that category finds all of them, and
/// any other one none: with all of them for an answer, whoever asks for something else would believe
/// that the practice has it.
fn category(filter: Filter, sought: &str) -> Result<Filter, String> {
    let (system, code) = sought
        .split_once('|')
        .unwrap_or((system::CARE_PLAN_CATEGORY, sought));
    let is_every_plan = system == system::CARE_PLAN_CATEGORY && ["assess-plan", ""].contains(&code);
    Ok(if is_every_plan {
        filter
    } else {
        filter.either([])
    })
}

/// The goals that the plans on a page name.
pub struct Goals(Vec<Goal>);

impl Parts<CarePlan> for Goals {
    async fn of(plans: &[CarePlan], records: &mut Records<'_>) -> Result<Self, Problem> {
        let plans = plans.iter().map(|plan| (plan.id, plan.patient_id));
        let goals = records.about_the_same("carePlanId", plans, &[Order::Rising("createdAt")]);
        goals.await.map(Self)
    }
}
