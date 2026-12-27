//! The patients of the practice, and registering one.

use std::sync::LazyLock;

use openrunic_api_core::{
    AnyJson, Caller, Method, NewPatient, Permission, Problem, Purpose, Response, Route,
    axum::http::{HeaderValue, StatusCode, header::LOCATION},
    needs,
    scope::Interaction,
};
use openrunic_database::{
    Order,
    tables::registration::{AdministrativeGender, Patient},
};
use openrunic_fhir::{PatientError, patient, read_patient, system};
use openrunic_schema::Reader;
use serde_json::Value;

use crate::{
    here::Here,
    parameter::{Parameter, System},
    path,
    resource::Resource,
    search::Search,
    serve::{fhir, permits},
};

impl Resource for Patient {
    const KIND: &'static str = "Patient";
    const PROFILE: Option<&'static str> = Some("us-core-patient");
    const NEEDS: Permission = Permission::PatientRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::id(),
        Parameter::token(
            "identifier",
            "Any patient identifier, including the MRN.",
            &[("mrn", System::Always(system::MRN))],
        ),
        Parameter::contains(
            "name",
            "Any part of the patient name.",
            &["familyName", "givenName", "preferredName", "mrn"],
        ),
        Parameter::starts_with("family", "Family name.", "familyName"),
        Parameter::starts_with("given", "Given name.", "givenName"),
        Parameter::day("birthdate", "Date of birth.", "birthDate"),
        Parameter::code::<AdministrativeGender>(
            "gender",
            "Administrative gender.",
            "sexAtBirth",
            "not an administrative gender",
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Rising("familyName"), Order::Rising("givenName")];
    type Parts = ();

    /// Somebody who looks for a name, a date of birth or a gender goes through the index. Somebody who
    /// asks for one identifier or number has a patient in mind already, and that is reading a chart.
    fn purpose(search: &Search) -> Option<Purpose> {
        let is_one = search.is_by("_id") || search.is_by("identifier");
        (!is_one).then_some(Purpose::PatientIndex)
    }

    fn others() -> Vec<(&'static str, Route)> {
        let address = path::resources(Self::KIND);
        let serves = needs(Permission::PatientWrite, register);
        let register = Route::unlisted(Method::POST, address, serves);
        vec![("create", register)]
    }

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(patient(self))
    }
}

static NEW: LazyLock<Reader<NewPatient>> = LazyLock::new(Reader::default);

/// Registers somebody whom another program sent.
///
/// The limits are the same as for somebody who is registered at the desk, because both end up in the
/// same columns.
async fn register(
    caller: &mut Caller,
    here: Here,
    AnyJson(sent): AnyJson,
) -> Result<Response, Problem> {
    permits(caller, Patient::KIND, Interaction::Create, "create")?;
    let columns = read_patient(sent).map_err(|error| match error {
        PatientError::NotAPatient => {
            Problem::malformed("The request body must be a FHIR Patient resource.")
        }
        PatientError::NoRecordNumber => Problem::invalid("identifier", error.to_string()),
        PatientError::Refused(issues) => unacceptable(issues),
    })?;
    let new = NEW.read_with_rules(columns).map_err(unacceptable)?;
    let registered: Patient = caller.insert(&new).await?;
    let address = format!("{}/{}/{}", here.base, Patient::KIND, registered.id);
    let mut answer = fhir(&patient(&registered))?;
    *answer.status_mut() = StatusCode::CREATED;
    let address = HeaderValue::try_from(address).map_err(Problem::internal)?;
    answer.headers_mut().insert(LOCATION, address);
    Ok(answer)
}

fn unacceptable(issues: Vec<openrunic_schema::Issue>) -> Problem {
    Problem::validation("The patient cannot be registered like this.", issues)
}
