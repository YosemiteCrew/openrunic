//! Who looks after a patient together.

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Filter, Order,
    tables::care::{CareTeam, CareTeamParticipant, CareTeamStatus},
};
use openrunic_fhir::care_team;
use serde_json::Value;

use crate::{
    parameter::Parameter,
    resource::{Parts, Records, Resource},
};

impl Resource for CareTeam {
    const KIND: &'static str = "CareTeam";
    const PROFILE: Option<&'static str> = Some("us-core-careteam");
    const NEEDS: Permission = Permission::PatientRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::status::<CareTeamStatus>("The state of the team."),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("createdAt")];
    type Parts = Members;

    fn write(&self, Members(members): &Members) -> Result<Value, String> {
        let own = members.iter().filter(|one| one.care_team_id == self.id);
        let own: Vec<CareTeamParticipant> = own.cloned().collect();
        Ok(care_team(self, &own))
    }
}

/// Everybody in the teams on a page. Whoever has left is among them, with the day they did.
pub struct Members(Vec<CareTeamParticipant>);

impl Parts<CareTeam> for Members {
    async fn of(teams: &[CareTeam], records: &mut Records<'_>) -> Result<Self, Problem> {
        let teams = teams.iter().map(|team| team.id);
        let theirs = Filter::default().is_one_of("careTeamId", teams);
        let members = records.all(&theirs, &[Order::Rising("createdAt")]);
        members.await.map(Self)
    }
}
