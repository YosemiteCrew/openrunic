//! What somebody does at the practice, and where.
//!
//! Each time a role was given to somebody is a resource of its own. Somebody with one role at one site and
//! another role at another has two of them, because one that had both would say that they do both at both.

use std::collections::HashMap;

use openrunic_api_core::{Permission, Problem, permission::ROLES_ARE_NOT_ENFORCED};
use openrunic_database::{
    Filter, Order,
    tables::practice::{Role, RoleAssignment, User, UserFacility},
};
use openrunic_fhir::{practitioner_role, system};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    parameter::{Kind, Parameter},
    resource::{Parts, Records, Resource},
};

impl Resource for RoleAssignment {
    const KIND: &'static str = "PractitionerRole";
    const PROFILE: Option<&'static str> = Some("us-core-practitionerrole");
    const DOCUMENTATION: Option<&'static str> = Some(ROLES_ARE_NOT_ENFORCED);
    // Not the permission for the people who work here: this says who holds which role, and most who may
    // look up a colleague may not see that.
    const NEEDS: Permission = Permission::RoleRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::reference(
            "practitioner",
            "The clinician holding the role.",
            "userId",
            "Practitioner",
        ),
        Parameter::by(
            "specialty",
            Kind::Token,
            "NUCC provider taxonomy code.",
            has_specialty,
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Rising("createdAt")];
    type Parts = Staff;

    fn write(&self, staff: &Staff) -> Result<Value, String> {
        let known = staff.roles.get(&self.role_id);
        let (Some(role), Some((user, sites))) = (known, staff.people.get(&self.user_id)) else {
            return Err(format!(
                "PractitionerRole/{} names a role or somebody that this practice does not have.",
                self.id
            ));
        };
        Ok(practitioner_role(self, role, user, sites))
    }
}

/// A specialty stands with whoever has the role, and not with the role.
fn has_specialty(filter: Filter, sought: &str) -> Result<Filter, String> {
    let anybody = Filter::default();
    let with_it = match sought.split_once('|') {
        None => anybody.is("taxonomyCode", sought),
        Some((system::NUCC, "")) => anybody.is_set("taxonomyCode", true),
        Some((system::NUCC, code)) => anybody.is("taxonomyCode", code),
        // Every specialty here is from the one list, so with any other there is nobody.
        Some(_) => return Ok(filter.either([])),
    };
    Ok(filter.whose::<User>("userId", with_it))
}

/// What the roles on a page are, and who has them.
pub struct Staff {
    roles: HashMap<Uuid, Role>,
    people: HashMap<Uuid, (User, Vec<UserFacility>)>,
}

impl Parts<RoleAssignment> for Staff {
    async fn of(rows: &[RoleAssignment], records: &mut Records<'_>) -> Result<Self, Problem> {
        let those = |column, ids: Vec<Uuid>| Filter::default().is_one_of(column, ids);
        let people = || rows.iter().map(|row| row.user_id).collect::<Vec<_>>();
        let roles = rows.iter().map(|row| row.role_id).collect();
        let roles: Vec<Role> = records.all(&those("id", roles), &[]).await?;
        let users: Vec<User> = records.all(&those("id", people()), &[]).await?;
        let sites: Vec<UserFacility> = records
            .all(&those("userId", people()), &[Order::Rising("createdAt")])
            .await?;
        let mut people: HashMap<_, _> = users
            .into_iter()
            .map(|user| (user.id, (user, Vec::new())))
            .collect();
        for site in sites {
            if let Some((_, sites)) = people.get_mut(&site.user_id) {
                sites.push(site);
            }
        }
        Ok(Self {
            roles: roles.into_iter().map(|role| (role.id, role)).collect(),
            people,
        })
    }
}
