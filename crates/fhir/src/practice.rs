//! The practice, its sites, and the people who work there.

use openrunic_database::tables::practice::{
    Facility, Organisation, OrganisationStatus, Role, RoleAssignment, User, UserFacility,
    UserStatus,
};
use serde_json::{Value, json};

use crate::{
    element::{
        address, concept, contact, identifier, newest, reference, resource, typed_identifier,
    },
    system,
};

/// The practice itself.
///
/// How it is hosted and which features are on is left out.
#[must_use]
pub fn organization(row: &Organisation) -> Value {
    resource(
        "Organization",
        row.id,
        row.updated_at,
        json!({
            "active": row.status == OrganisationStatus::Active,
            "type": [concept(system::ORGANIZATION_TYPE, "prov")],
            "name": row.name,
        }),
    )
}

/// A site of the practice.
///
/// Its time zone is left out: every moment that goes out says its own.
#[must_use]
pub fn location(row: &Facility) -> Value {
    resource(
        "Location",
        row.id,
        row.updated_at,
        json!({
            "identifier": [
                identifier(system::FACILITY_CODE, &row.code),
                typed_identifier("NPI", system::NPI, &row.npi),
            ],
            "status": if row.active { "active" } else { "inactive" },
            "name": row.name,
            "type": [concept(system::PLACE_OF_SERVICE, &row.pos_code)],
            "telecom": [contact("phone", &row.phone, Some("work"))],
            "address": address(
                "work",
                &[&row.address_line1, &row.address_line2],
                &row.city,
                &row.state,
                &row.postal_code,
                &row.country,
            ),
            "managingOrganization": reference("Organization", row.tenant_id),
        }),
    )
}

/// Somebody who works at the practice.
///
/// Their specialty goes with each role they have, in [`practitioner_role`]. Left out are how they sign
/// in and what they prefer to see. FHIR asks only whether somebody still works here, so an account that
/// was never used and one that was closed look the same.
#[must_use]
pub fn practitioner(row: &User) -> Value {
    resource(
        "Practitioner",
        row.id,
        row.updated_at,
        json!({
            "identifier": [
                typed_identifier("NPI", system::NPI, &row.npi),
                typed_identifier("DEA", system::DEA, &row.dea),
            ],
            "active": row.status == UserStatus::Active,
            "name": [{
                "family": row.family_name,
                "given": [row.given_name],
                "suffix": [row.credential],
            }],
            "telecom": [contact("email", &row.email, Some("work"))],
        }),
    )
}

/// What somebody does at the practice, and where.
///
/// A role is given for one site or for all of them. Somebody who has one for all of them has it at the
/// sites they work at, and nobody has one at a site they do not. `sites` are the ones `user` works at.
#[must_use]
pub fn practitioner_role(
    row: &RoleAssignment,
    role: &Role,
    user: &User,
    sites: &[UserFacility],
) -> Value {
    let holds_at =
        |site: &&UserFacility| row.facility_id.is_none_or(|only| only == site.facility_id);
    let site_of = |site: &UserFacility| reference("Location", site.facility_id);

    resource(
        "PractitionerRole",
        row.id,
        newest(
            row.updated_at,
            [role.updated_at, user.updated_at]
                .into_iter()
                .chain(sites.iter().map(|site| site.updated_at)),
        ),
        json!({
            "active": user.status == UserStatus::Active,
            "practitioner": reference("Practitioner", row.user_id),
            "organization": reference("Organization", row.tenant_id),
            "code": [concept(system::PRACTITIONER_ROLE, &role.key)],
            "specialty": [concept(system::NUCC, &user.taxonomy_code)],
            "location": sites.iter().filter(holds_at).map(site_of).collect::<Vec<_>>(),
            "telecom": [contact("email", &user.email, Some("work"))],
        }),
    )
}
