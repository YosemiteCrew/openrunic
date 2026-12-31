//! One day at one site: who works there, who comes, and when.
//!
//! The schedule, the search for a free time and the flow board read it alike, so they cannot disagree about which visits
//! there are. It comes as a whole or not at all. A day that is missing some of its visits would show times as free that
//! are not.

use std::collections::HashMap;
use std::ops::Range;

use jiff::civil::Time;
use jiff::{SignedDuration, Timestamp};
use maud::{Html, html};
use openrunic_api_core::Flag;
use openrunic_api_patients::appointments::{AppointmentAnswer, AppointmentQuery};
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_platform::facilities::{FacilityAnswer, FacilityQuery};
use openrunic_api_platform::path::{FACILITIES, ME, USERS};
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{Answer, Visit};
use openrunic_database::tables::practice::UserStatus;
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::clock::{self, later};
use crate::request::LENGTHS;
use crate::states;

/// How far away from a visit somebody can be checked in for it.
const HALF_A_DAY: SignedDuration = SignedDuration::from_hours(12);

/// A clinic opens at eight and closes at five. The day begins earlier and ends later when somebody comes then.
const OPENS: Time = Time::constant(8, 0, 0, 0);
const CLOSES: Time = Time::constant(17, 0, 0, 0);

const HOUR: SignedDuration = SignedDuration::from_hours(1);

/// What the address says about the day that is shown.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// Without one it is today, whichever day that is.
    pub day: Option<Day>,
    pub facility: Option<Uuid>,
    /// The only clinician whose visits are shown.
    pub provider: Option<Uuid>,
    /// The visit that somebody looks at.
    pub visit: Option<Uuid>,
}

impl Shown {
    /// The same in a form that leads to an address, because a browser leaves out what its action says behind the
    /// question mark.
    pub fn hidden(&self) -> Html {
        let texts = [
            ("day", self.day.map(|day| day.to_string())),
            ("facility", self.facility.map(|id| id.to_string())),
            ("provider", self.provider.map(|id| id.to_string())),
            ("visit", self.visit.map(|id| id.to_string())),
        ];
        html! {
            @for (name, value) in texts {
                @if let Some(value) = value { input type="hidden" name=(name) value=(value); }
            }
        }
    }
}

/// A day.
#[derive(Debug)]
pub(crate) struct ClinicDay {
    pub now: Timestamp,
    pub today: Day,
    pub day: Day,
    /// Every site that is open and that whoever looks may see, by name.
    pub sites: Vec<FacilityAnswer>,
    /// The one that is shown. A practice that has just begun may have none.
    pub site: Option<FacilityAnswer>,
    /// Everybody who sees patients, by family name, and also those who do not work here any more.
    clinicians: Vec<UserAnswer>,
    pub provider: Option<Uuid>,
    /// Every visit that begins on this day, the first one first.
    pub visits: Vec<AppointmentAnswer>,
    /// Those that take the time of a clinician as well, when somebody looks for a time: at the other sites, and those
    /// that began before this day or begin right after it. No page of this day shows them.
    others: Option<Vec<AppointmentAnswer>>,
    patients: HashMap<Uuid, PatientAnswer>,
}

/// The visits of a clinician.
pub(crate) struct Column<'a> {
    /// Nobody, for the visits with somebody whom the practice does not know any more.
    pub clinician: Option<&'a UserAnswer>,
    pub visits: Vec<&'a AppointmentAnswer>,
}

impl ClinicDay {
    /// The day for whoever looks at it. No time is free on it, because it says nothing about the other sites and about
    /// the days beside it.
    pub async fn read(visit: &Visit, shown: &Shown) -> Answer<Self> {
        Self::of(visit, shown, false).await
    }

    /// The day for whoever looks for a time. A clinician can only be at one place at a time, so it has the visits at the
    /// other sites, too, and those of the days beside it that go on at the same time as one of this day can.
    pub async fn read_to_book(visit: &Visit, shown: &Shown) -> Answer<Self> {
        Self::of(visit, shown, true).await
    }

    async fn of(visit: &Visit, shown: &Shown, everywhere: bool) -> Answer<Self> {
        let open = FacilityQuery {
            active: Some(Flag::True),
            ..FacilityQuery::default()
        };
        let mut sites = visit.all::<FacilityAnswer>(FACILITIES, &open).await?;
        let site = site(visit, shown, &mut sites).await?;
        let today = clock::day(visit.now);
        let day = shown.day.filter(is_in_reach).unwrap_or(today);
        let sees_patients = UserQuery {
            is_provider: Some(Flag::True),
            ..UserQuery::default()
        };
        let clinicians = visit.all::<UserAnswer>(USERS, &sees_patients).await?;
        let is_known = |id: &Uuid| clinicians.iter().any(|clinician| clinician.id == *id);
        let provider = shown.provider.filter(is_known);
        let hours = clock::hours_of(day);
        let here = site.as_ref().map(|site| site.id);
        let asked = if everywhere {
            // A visit that begins on this day can end on the next one.
            let longest = SignedDuration::from_mins(i64::from(*LENGTHS.end()));
            AppointmentQuery {
                ends_after: Some(hours.start.into()),
                to: Some(later(hours.end, longest).into()),
                ..AppointmentQuery::default()
            }
        } else {
            AppointmentQuery {
                facility_id: here,
                from: Some(hours.start.into()),
                to: Some(hours.end.into()),
                ..AppointmentQuery::default()
            }
        };
        let asked = AppointmentQuery {
            provider_id: provider,
            ..asked
        };
        let found = visit.all::<AppointmentAnswer>(APPOINTMENTS, &asked).await?;
        let is_shown = |visit: &AppointmentAnswer| {
            hours.contains(&*visit.start) && here.is_none_or(|here| visit.facility_id == here)
        };
        let (visits, others): (Vec<_>, Vec<_>) = found.into_iter().partition(is_shown);
        if everywhere && visits.is_empty() {
            // The API leaves out the visits at a site that somebody may not see, and refuses only a question that names
            // the site. So this one does: either nobody comes there on this day, or the day does not come.
            let here = AppointmentQuery {
                facility_id: here,
                ..asked
            };
            visit.all::<AppointmentAnswer>(APPOINTMENTS, &here).await?;
        }
        let patients = patients(visit, &visits).await;
        Ok(Self {
            now: visit.now,
            today,
            day,
            sites,
            site,
            clinicians,
            provider,
            visits,
            others: everywhere.then_some(others),
            patients,
        })
    }

    /// Whether it is this day now.
    pub fn is_today(&self) -> bool {
        self.day == self.today
    }

    /// The visits that take place, or took place. One that was cancelled takes no time from anybody.
    pub fn live(&self) -> impl Iterator<Item = &AppointmentAnswer> {
        self.visits.iter().filter(is_live)
    }

    /// The same with every other visit that takes the time of a clinician, or nothing when nobody has asked for those.
    pub fn taken(&self) -> Option<impl Iterator<Item = &AppointmentAnswer>> {
        let others = self.others.as_ref()?;
        Some(self.visits.iter().chain(others).filter(is_live))
    }

    /// Whether somebody can be checked in for this visit: as long as they are still expected, and less than half a day
    /// before or after it begins.
    ///
    /// The date does not decide it. All times here are universal, so in the west of America the next day begins in the
    /// afternoon, and whoever came a little late would find nobody who could check them in.
    pub fn awaits_check_in(&self, visit: &AppointmentAnswer) -> bool {
        self.is_near(visit) && states::awaits_check_in(visit.status)
    }

    /// Whether the visit begins less than half a day from now, or has begun less than half a day ago.
    pub fn is_near(&self, visit: &AppointmentAnswer) -> bool {
        visit.start.duration_since(self.now).abs() < HALF_A_DAY
    }

    /// The visit that somebody looks at.
    pub fn visit(&self, id: Option<Uuid>) -> Option<&AppointmentAnswer> {
        self.visits.iter().find(|visit| Some(visit.id) == id)
    }

    /// From when to when somebody is there: the usual hours, and longer when a visit is outside of them.
    pub fn open(&self) -> Range<Timestamp> {
        let day = clock::hours_of(self.day);
        let mut opens = clock::moment(self.day, OPENS);
        let mut closes = clock::moment(self.day, CLOSES);
        for visit in self.live() {
            opens = opens.min(clock::hour_of(*visit.start));
            // A visit over midnight goes on in the grid of the next day for nobody, so it ends with this one.
            let ends = (*visit.end).min(day.end);
            let hour = clock::hour_of(ends);
            closes = closes.max(if hour == ends {
                ends
            } else {
                later(hour, HOUR)
            });
        }
        opens.max(day.start)..closes.min(day.end)
    }

    /// Everybody who can be booked, limited to the one that is shown.
    pub fn bookable(&self) -> impl Iterator<Item = &UserAnswer> {
        self.staff()
            .filter(|clinician| self.provider.is_none_or(|shown| clinician.id == shown))
    }

    /// Everybody who sees patients and works here.
    pub fn staff(&self) -> impl Iterator<Item = &UserAnswer> {
        let works_here = |clinician: &&UserAnswer| clinician.status == UserStatus::Active;
        self.clinicians.iter().filter(works_here)
    }

    /// Everybody whose visits can be shown alone, which is also somebody who has left while they are shown.
    pub fn shown_and_staff(&self) -> impl Iterator<Item = &UserAnswer> {
        let is_offered = |clinician: &&UserAnswer| {
            clinician.status == UserStatus::Active || Some(clinician.id) == self.provider
        };
        self.clinicians.iter().filter(is_offered)
    }

    /// One column for everybody who can be booked, and one for everybody else who has a visit on this day. Somebody who
    /// has left the practice still sees the patients of today, and their visits must not vanish. Whoever is shown alone
    /// has a column in any case, and when nobody comes to them it is empty.
    pub fn columns(&self) -> Vec<Column<'_>> {
        let of = |id: Option<Uuid>| {
            let is_theirs = |visit: &&AppointmentAnswer| {
                self.clinician(visit.provider_id)
                    .map(|clinician| clinician.id)
                    == id
            };
            self.live().filter(is_theirs).collect::<Vec<_>>()
        };
        let known = self.clinicians.iter().map(|clinician| Column {
            clinician: Some(clinician),
            visits: of(Some(clinician.id)),
        });
        let is_shown = |column: &Column<'_>| {
            let id = column.clinician.map(|known| known.id);
            let mut bookable = self.bookable();
            (id.is_some() && id == self.provider) || bookable.any(|known| Some(known.id) == id)
        };
        let unknown = Column {
            clinician: None,
            visits: of(None),
        };
        known
            .chain([unknown])
            .filter(|column| !column.visits.is_empty() || is_shown(column))
            .collect()
    }

    pub fn clinician(&self, id: Uuid) -> Option<&UserAnswer> {
        self.clinicians.iter().find(|clinician| clinician.id == id)
    }

    /// What the clinician is called: "Ada Okafor".
    pub fn with(&self, t: Language, clinician: Uuid) -> String {
        name(t, self.clinician(clinician))
    }

    /// Whose visit it is, when somebody is booked and their name came.
    pub fn patient(&self, visit: &AppointmentAnswer) -> Option<&PatientAnswer> {
        self.patients.get(&visit.patient_id?)
    }

    /// What stands in the place of the name: the patient, or `nobody` when nobody is booked. A name that did not come
    /// is said to be missing, because that visit has somebody.
    pub fn who(&self, t: Language, visit: &AppointmentAnswer, nobody: &str) -> String {
        match (self.patient(visit), visit.patient_id) {
            (Some(patient), _) => patient.name.full(),
            (None, Some(_)) => say!(t, "schedule.visit.nameMissing").to_owned(),
            (None, None) => nobody.to_owned(),
        }
    }

    /// Why nobody can be booked, or nothing when somebody can.
    pub fn blocked(&self, t: Language) -> Option<String> {
        match &self.site {
            None => Some(say!(t, "schedule.day.blocked.noFacility").to_owned()),
            Some(site) if self.staff().next().is_none() => Some(say!(
                t,
                "schedule.day.blocked.noProvider",
                facility = site.name
            )),
            Some(_) => None,
        }
    }
}

/// What a clinician is called.
pub(crate) fn name(t: Language, clinician: Option<&UserAnswer>) -> String {
    clinician.map_or_else(
        || say!(t, "schedule.provider.unassigned").to_owned(),
        |clinician| format!("{} {}", clinician.given_name, clinician.family_name),
    )
}

fn is_live(visit: &&AppointmentAnswer) -> bool {
    visit.status != AppointmentStatus::Cancelled
}

/// Days further away are a slip of the hand.
fn is_in_reach(day: &Day) -> bool {
    (1900..=2200).contains(&day.year())
}

/// The site that the address names, or else the one where this person works most, or else the first one. The sites that
/// they may not see are taken out, because the API says nothing about the visits there.
async fn site(
    visit: &Visit,
    shown: &Shown,
    sites: &mut Vec<FacilityAnswer>,
) -> Answer<Option<FacilityAnswer>> {
    // With one site there is nothing to choose.
    let me = if sites.len() > 1 {
        Some(visit.get::<MeAnswer>(ME).await?)
    } else {
        None
    };
    if let Some(theirs) = me.as_ref().and_then(|me| me.facility_ids.as_ref()) {
        let is_theirs = |site: &FacilityAnswer| theirs.contains(&site.id);
        // Whoever has been given none of them is told so when the page asks about the visits.
        if sites.iter().any(is_theirs) {
            sites.retain(is_theirs);
        }
    }
    let find = |id: Option<Uuid>| sites.iter().find(|site| Some(site.id) == id);
    let main = find(shown.facility).or_else(|| find(me?.primary_facility_id));
    Ok(main.or(sites.first()).cloned())
}

/// Who comes on this day, by their identifiers.
async fn patients(visit: &Visit, visits: &[AppointmentAnswer]) -> HashMap<Uuid, PatientAnswer> {
    let ids = visits.iter().filter_map(|visit| visit.patient_id);
    let found: Vec<PatientAnswer> = visit.named(PATIENTS, ids).await;
    let found = found.into_iter();
    found.map(|patient| (patient.id, patient)).collect()
}
