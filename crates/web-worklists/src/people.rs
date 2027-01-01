//! Who the rows are about, and who of the staff has to do with them.

use std::collections::BTreeSet;

use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_platform::path;
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::UserAnswer;
use openrunic_app_core::{Answer, Visit, format};
use openrunic_i18n::say;
use uuid::Uuid;

/// The patients whose rows are on a page.
pub(crate) struct Patients(Vec<PatientAnswer>);

impl Patients {
    /// Asks for all of them, also when there are more than the API gives at once.
    pub(crate) async fn of(visit: &Visit, ids: impl IntoIterator<Item = Uuid>) -> Self {
        let ids: BTreeSet<Uuid> = ids.into_iter().collect();
        let ids: Vec<Uuid> = ids.into_iter().collect();
        let mut patients = Vec::new();
        for some in ids.chunks(100) {
            patients.extend(visit.named(PATIENTS, some.iter().copied()).await);
        }
        Self(patients)
    }

    /// The patient with this identifier, unless the name did not come.
    pub(crate) fn find(&self, id: Uuid) -> Option<&PatientAnswer> {
        self.0.iter().find(|patient| patient.id == id)
    }
}

/// Who is asking, as a member of the staff. There is none for somebody who may sign in and does not work here.
///
/// Whoever asks for tasks has to name them. A question without a name is answered with the tasks of everybody.
pub(crate) async fn me(visit: &Visit) -> Answer<Option<Uuid>> {
    Ok(whoami(visit).await?.user_id)
}

/// Who is asking, and what they may do.
pub(crate) async fn whoami(visit: &Visit) -> Answer<MeAnswer> {
    visit.get(path::ME).await
}

/// Somebody of the staff with their credential.
///
/// That nobody is on record is one thing, and that the name did not come is another. Both are said, because
/// somebody will ask that person.
pub(crate) async fn clinician(visit: &Visit, id: Option<Uuid>) -> String {
    let t = visit.t;
    let Some(id) = id else {
        return say!(t, "results.notRecorded").to_owned();
    };
    match visit.get::<UserAnswer>(&path::user(id)).await {
        Ok(user) => {
            let name = format!("{} {}", user.given_name, user.family_name);
            format::with_credential(&name, user.credential.as_deref())
        }
        Err(_) => say!(t, "results.reading.unnamed").to_owned(),
    }
}
