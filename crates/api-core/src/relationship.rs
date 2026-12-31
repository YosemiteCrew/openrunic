//! Whether somebody looks after a patient.
//!
//! A role says which kind of thing somebody may do, and a site where. Neither says whose chart they
//! have a reason to open. That follows from what is in the records already: a place in the care team,
//! a visit, a booking, a task somebody else gave them, or that the patient has been to a site they work
//! at. Where there is no reason, an emergency can be declared, which is loud and ends by itself.

use std::collections::HashMap;

use jiff::SignedDuration;
use openrunic_database::{
    Error, Filter, Order, Practice,
    tables::{
        care::{CareTeam, CareTeamParticipant, CareTeamStatus},
        clinical::{Encounter, EncounterStatus},
        inbox::Task,
        records::BreakGlassGrant,
        scheduling::{Appointment, AppointmentStatus},
    },
};
use openrunic_schema::Instant;
use uuid::Uuid;

/// Why somebody may open a chart. The first that applies counts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reason {
    /// It is their own.
    OwnRecord,
    /// They declared an emergency, and it has not ended.
    BreakGlass,
    /// They are in the care team.
    CareTeam,
    /// They saw the patient, however long ago, at one of their sites.
    Encounter,
    /// They were booked for the patient at one of their sites.
    Appointment,
    /// Somebody else gave them something to do about the patient. A task of their own making is none:
    /// they could open any chart that way.
    AssignedTask,
    /// The patient has been to one of their sites within a year, or is booked there.
    FacilityActivity,
    /// The patient has been to one of their sites, however long ago. It is a reason to open what is owed and paid, and
    /// nothing else of the chart.
    Account,
}

impl Reason {
    /// The word for it in the audit trail.
    pub const fn name(self) -> &'static str {
        match self {
            Self::OwnRecord => "own-record",
            Self::BreakGlass => "break-glass",
            Self::CareTeam => "care-team",
            Self::Encounter => "encounter",
            Self::Appointment => "appointment",
            Self::AssignedTask => "assigned-task",
            Self::FacilityActivity => "facility-activity",
            Self::Account => "account",
        }
    }
}

/// For how long a visit to a site is a reason for the people who work there.
const ACTIVITY: SignedDuration = SignedDuration::from_hours(24 * 365);

/// Who wants to open charts, and when.
pub(crate) struct Reader<'a> {
    /// Which member of staff. A program that is none has no reasons of its own.
    pub user: Option<Uuid>,
    /// The one chart they are confined to.
    pub own_chart: Option<Uuid>,
    /// Their sites, or none when every site is theirs.
    pub sites: Option<&'a [Uuid]>,
    /// When.
    pub now: Instant,
}

impl Reader<'_> {
    /// The reason for each of these charts, or for the account of each of these patients. One that is missing has none.
    ///
    /// Every question is asked once for all charts that nothing before it has answered for, so a page of
    /// a hundred charts takes no more questions than one.
    pub async fn reasons(
        &self,
        practice: &Practice,
        charts: &[Uuid],
        is_account: bool,
    ) -> Result<HashMap<Uuid, Reason>, Error> {
        let mut reasons = HashMap::new();
        if let Some(own) = self.own_chart {
            reasons.extend(charts.contains(&own).then_some((own, Reason::OwnRecord)));
            return Ok(reasons);
        }
        let mut open = charts.to_vec();
        let for_a_chart = [
            Reason::BreakGlass,
            Reason::CareTeam,
            Reason::Encounter,
            Reason::Appointment,
            Reason::AssignedTask,
            Reason::FacilityActivity,
        ];
        for reason in for_a_chart
            .into_iter()
            .chain(is_account.then_some(Reason::Account))
        {
            if open.is_empty() {
                break;
            }
            let found = self.having(practice, reason, &open).await?;
            open.retain(|chart| !found.contains(chart));
            reasons.extend(found.into_iter().map(|chart| (chart, reason)));
        }
        Ok(reasons)
    }

    /// Those of the charts for which there is this reason.
    async fn having(
        &self,
        practice: &Practice,
        reason: Reason,
        charts: &[Uuid],
    ) -> Result<Vec<Uuid>, Error> {
        let of_these = Filter::default().is_one_of("patientId", charts);
        if reason == Reason::FacilityActivity {
            let since = Instant::from(*self.now - ACTIVITY);
            return self.at_their_sites(practice, of_these, Some(since)).await;
        }
        if reason == Reason::Account {
            return self.at_their_sites(practice, of_these, None).await;
        }
        let Some(user) = self.user else {
            return Ok(Vec::new());
        };
        match reason {
            Reason::BreakGlass => {
                let grants = self.emergencies(user, of_these);
                practice
                    .values::<BreakGlassGrant, _>("patientId", &grants)
                    .await
            }
            Reason::CareTeam => {
                let member = Filter::default().is("memberUserId", user);
                let member = self.in_force(member);
                let teams: Vec<Uuid> = practice
                    .values::<CareTeamParticipant, _>("careTeamId", &member)
                    .await?;
                let teams = of_these
                    .is_one_of("id", teams)
                    .is("status", CareTeamStatus::Active);
                practice
                    .values::<CareTeam, _>("patientId", &self.in_force(teams))
                    .await
            }
            Reason::Encounter => {
                let seen = visits(self.here(of_these)).is("providerId", user);
                practice.values::<Encounter, _>("patientId", &seen).await
            }
            Reason::Appointment => {
                let booked = bookings(self.here(of_these)).is("providerId", user);
                practice
                    .values::<Appointment, _>("patientId", &booked)
                    .await
            }
            Reason::AssignedTask => {
                let given = of_these
                    .is("assigneeUserId", user)
                    .is_none_of("assignedById", [user]);
                practice.values::<Task, _>("patientId", &given).await
            }
            Reason::OwnRecord | Reason::FacilityActivity | Reason::Account => Ok(Vec::new()),
        }
    }

    /// What they wrote when they declared the emergency that opens this chart.
    pub async fn said(&self, practice: &Practice, chart: Uuid) -> Result<Option<String>, Error> {
        let Some(user) = self.user else {
            return Ok(None);
        };
        let grants = self.emergencies(user, Filter::default().is("patientId", chart));
        let newest = [Order::Falling("grantedAt")];
        let grants: Vec<BreakGlassGrant> = practice.list(&grants, &newest, 0..1).await?;
        Ok(grants.into_iter().next().map(|grant| grant.reason))
    }

    /// The emergencies among these that this person has declared and that have not ended.
    fn emergencies(&self, user: Uuid, of_these: Filter) -> Filter {
        of_these.is("userId", user).after("expiresAt", self.now)
    }

    /// Those who have been to one of the reader's sites since then, or are booked there.
    async fn at_their_sites(
        &self,
        practice: &Practice,
        of_these: Filter,
        since: Option<Instant>,
    ) -> Result<Vec<Uuid>, Error> {
        let here = self.here(of_these);
        let seen = visits(here.clone()).within("startedAt", since, None::<Instant>);
        let mut found: Vec<Uuid> = practice.values::<Encounter, _>("patientId", &seen).await?;
        let booked = bookings(here).within("start", since, None::<Instant>);
        found.extend(
            practice
                .values::<Appointment, Uuid>("patientId", &booked)
                .await?,
        );
        Ok(found)
    }

    /// Only what happened at one of the reader's sites. Somebody who has left a site has no business
    /// there any more, and no reason that comes from it either.
    fn here(&self, rows: Filter) -> Filter {
        match self.sites {
            Some(sites) => rows.is_one_of("facilityId", sites),
            None => rows,
        }
    }

    /// Rows with a period that has begun and is not over.
    fn in_force(&self, rows: Filter) -> Filter {
        let unlimited = |column| Filter::default().is_set(column, false);
        // Moments are kept to the millisecond, so before the next one is up to and including now.
        let next = Instant::from(*self.now + SignedDuration::from_millis(1));
        let begun = Filter::default().within("periodStart", None::<Instant>, Some(next));
        let lasts = Filter::default().after("periodEnd", self.now);
        rows.either([unlimited("periodStart"), begun])
            .either([unlimited("periodEnd"), lasts])
    }
}

/// Without those that were written down by mistake.
fn visits(filter: Filter) -> Filter {
    filter.is_none_of("status", [EncounterStatus::EnteredInError])
}

/// Without those that were called off or written down by mistake.
fn bookings(filter: Filter) -> Filter {
    let none = [
        AppointmentStatus::Cancelled,
        AppointmentStatus::EnteredInError,
    ];
    filter.is_none_of("status", none)
}
