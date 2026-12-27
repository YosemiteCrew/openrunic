//! What every page about the staff has to know first: what whoever looks may do, which facilities there are, and who has
//! which role and works where.

use openrunic_api_core::Permission;
use openrunic_api_platform::facilities::{FacilityAnswer, FacilityQuery, FacilitySort};
use openrunic_api_platform::path;
use openrunic_api_platform::roles::{
    RoleAnswer, RoleAssignmentAnswer, RoleAssignmentQuery, RoleQuery, RoleSort,
};
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::{UserFacilityAnswer, UserFacilityQuery};
use openrunic_app_core::{Answer, Visit};
use openrunic_i18n::{Language, say};
use uuid::Uuid;

pub(crate) struct Directory {
    me: MeAnswer,
    /// The facilities, in the order of their names.
    pub(crate) facilities: Vec<FacilityAnswer>,
    /// The roles, or nothing for whoever may not see them.
    pub(crate) roles: Option<Roles>,
    places: Vec<UserFacilityAnswer>,
}

/// The roles of the practice, and who has them.
pub(crate) struct Roles {
    /// In the order of their names.
    pub(crate) all: Vec<RoleAnswer>,
    given: Vec<RoleAssignmentAnswer>,
}

impl Directory {
    pub(crate) async fn of(visit: &Visit) -> Answer<Self> {
        let me: MeAnswer = visit.get(path::ME).await?;
        // Whoever may not see roles is not asked about them. The API writes down every refusal, and one with each look at
        // this list would hide the few that matter.
        let sees_roles = me.permissions.contains(&Permission::RoleRead);
        let facilities = FacilityQuery {
            sort: FacilitySort::Name,
            ..FacilityQuery::default()
        };
        let places = UserFacilityQuery::default();
        let (facilities, places, roles) = tokio::join!(
            visit.all(path::FACILITIES, &facilities),
            visit.all(path::USER_FACILITIES, &places),
            async {
                if sees_roles {
                    Roles::of(visit).await.map(Some)
                } else {
                    Ok(None)
                }
            },
        );
        Ok(Self {
            me,
            facilities: facilities?,
            roles: roles?,
            places: places?,
        })
    }

    /// Where somebody new works most likely.
    pub(crate) fn main(&self) -> Option<&FacilityAnswer> {
        main_place(&self.me, &self.facilities)
    }

    /// Whether whoever looks may do this.
    pub(crate) fn may(&self, permission: Permission) -> bool {
        self.me.permissions.contains(&permission)
    }

    /// Whether whoever looks may add somebody: the account, and the role that belongs to it.
    pub(crate) fn may_add(&self) -> bool {
        self.may(Permission::UserWrite) && self.may(Permission::RoleWrite)
    }

    /// The roles that somebody has, or nothing when whoever looks may not know.
    pub(crate) fn roles_of(&self, user: Uuid) -> Option<Vec<&RoleAnswer>> {
        let roles = self.roles.as_ref()?;
        let has = |role: &&RoleAnswer| roles.of_user(user).any(|given| given.role_id == role.id);
        Some(roles.all.iter().filter(has).collect())
    }

    /// The facilities where somebody works, the main one first. Those that one of their roles is narrowed to count as
    /// well.
    fn places_of(&self, user: Uuid) -> Vec<Uuid> {
        let theirs = |place: &&UserFacilityAnswer| place.user_id == user;
        let mut places: Vec<_> = self.places.iter().filter(theirs).collect();
        places.sort_by_key(|place| !place.is_primary);
        let mut places: Vec<_> = places.iter().map(|place| place.facility_id).collect();
        let roles = self.roles.iter().flat_map(|roles| roles.of_user(user));
        for place in roles.filter_map(|given| given.facility_id) {
            if !places.contains(&place) {
                places.push(place);
            }
        }
        places
    }

    /// Whether somebody is at home nowhere, and has a role that holds in the whole practice.
    fn works_everywhere(&self, user: Uuid) -> bool {
        let mut roles = self.roles.iter().flat_map(|roles| roles.of_user(user));
        self.places_of(user).is_empty() && roles.any(|given| given.facility_id.is_none())
    }

    /// Whether somebody works at this facility.
    pub(crate) fn works_at(&self, user: Uuid, facility: Uuid) -> bool {
        self.places_of(user).contains(&facility) || self.works_everywhere(user)
    }

    /// Where somebody works, in words.
    pub(crate) fn workplaces(&self, t: Language, user: Uuid) -> String {
        if self.works_everywhere(user) {
            return say!(t, "admin.users.filter.allFacilities").to_owned();
        }
        let name = |place: &Uuid| {
            let mut facilities = self.facilities.iter();
            let facility = facilities.find(|facility| facility.id == *place)?;
            Some(facility.name.as_str())
        };
        let places = self.places_of(user);
        let names: Vec<_> = places.iter().filter_map(name).collect();
        if names.is_empty() {
            return say!(t, "common.notRecorded").to_owned();
        }
        names.join(", ")
    }
}

/// The facility where whoever looks works, or else the first one that is open.
pub(crate) fn main_place<'a>(
    me: &MeAnswer,
    all: &'a [FacilityAnswer],
) -> Option<&'a FacilityAnswer> {
    let mut open = all.iter().filter(|facility| facility.active);
    let theirs = open
        .clone()
        .find(|facility| Some(facility.id) == me.primary_facility_id);
    theirs.or_else(|| open.next())
}

impl Roles {
    async fn of(visit: &Visit) -> Answer<Self> {
        let by_name = RoleQuery {
            sort: RoleSort::Name,
            ..RoleQuery::default()
        };
        let given = RoleAssignmentQuery::default();
        let (all, given) = tokio::join!(
            visit.all(path::ROLES, &by_name),
            visit.all(path::ROLE_ASSIGNMENTS, &given),
        );
        Ok(Self {
            all: all?,
            given: given?,
        })
    }

    fn of_user(&self, user: Uuid) -> impl Iterator<Item = &RoleAssignmentAnswer> {
        self.given.iter().filter(move |given| given.user_id == user)
    }
}
